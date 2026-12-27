// SPDX-License-Identifier: GPL-3.0-only

//! The few questions only Windows itself can answer.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows_sys::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectCpuRateControlInformation,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_CPU_RATE_CONTROL_ENABLE, JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteTreeW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RRF_RT_REG_QWORD, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Text as Windows wants it, with a zero at the end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Where the setup of a game from Epic's discs noted that it put the game.
pub fn noted_folder(game: &str) -> Option<PathBuf> {
    let ours = noted(
        &format!("Unreal Technology\\Installed Apps\\{game}"),
        "Folder",
    );
    if let Some(folder) = ours {
        return Some(folder.into());
    }
    let key = wide(format!(
        "SOFTWARE\\Unreal Technology\\Installed Apps\\{game}"
    ));
    let name = wide("Folder");
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .find_map(|root| {
            let mut folder = [0u16; 1024];
            let mut size = std::mem::size_of_val(&folder) as u32;
            // SAFETY: both names end with a zero, and `size` is the size of
            // `folder` in bytes. The old setups are 32-bit programs.
            let result = unsafe {
                RegGetValueW(
                    root,
                    key.as_ptr(),
                    name.as_ptr(),
                    RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY,
                    std::ptr::null_mut(),
                    folder.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            let length = folder.iter().position(|c| *c == 0)?;
            (result == 0 && length > 0)
                .then(|| PathBuf::from(String::from_utf16_lossy(&folder[..length])))
        })
}

/// What the old setups wrote down for their games lies here, for 32-bit
/// programs: below everybody's software, or in the copy of it Windows keeps
/// for a user without the rights to write there.
const FOR_ALL: &str = "SOFTWARE\\Wow6432Node\\";
const FOR_ONE: &str = "Software\\Classes\\VirtualStore\\MACHINE\\SOFTWARE\\Wow6432Node\\";

/// Writes values where the setup of an old game would, below the software of
/// 32-bit programs. That takes the rights of an administrator, which Deck16
/// does not ask for. Without them the values go where Windows itself puts
/// what an old program writes there: in a copy for this user, which old
/// programs read before the real place. They find there only what one of
/// their kind has written, so `key.exe` does it, see packaging/wine/key.c.
/// Answers whether all are written.
pub fn note(key: &str, values: &[(&str, &OsStr)]) -> bool {
    let set = |root: HKEY, above: &str| {
        let key = wide(format!("{above}{key}"));
        values.iter().all(|(name, value)| {
            let (name, value) = (wide(name), wide(value));
            // SAFETY: all texts end with a zero, and the size is in bytes.
            let result = unsafe {
                RegSetKeyValueW(
                    root,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    std::mem::size_of_val(value.as_slice()) as u32,
                )
            };
            result == 0
        })
    };
    // In one place only: an older copy would hide what is written for all.
    let for_all = set(HKEY_LOCAL_MACHINE, FOR_ALL);
    if for_all && first_text(HKEY_CURRENT_USER, FOR_ONE, key, values).is_none() {
        return true;
    }
    written_as_old(key, values) || set(HKEY_CURRENT_USER, FOR_ONE)
}

/// Has the old kind of program write these values. They go through a pipe
/// and are in no command line: one of them may be a key.
fn written_as_old(key: &str, values: &[(&str, &OsStr)]) -> bool {
    let Some(mut writer) = crate::wine::writer() else {
        return false;
    };
    let mut said = wide(key);
    for (name, value) in values {
        said.extend(wide(name));
        said.extend(wide(value));
    }
    let bytes: Vec<u8> = said.into_iter().flat_map(u16::to_le_bytes).collect();
    let Ok(mut child) = writer
        .arg("note")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let given = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(&bytes).is_ok());
    child.wait().is_ok_and(|status| status.success()) && given
}

/// Has the games find what an earlier Deck16 has written there with its own
/// hand. Nothing if there is nothing.
pub fn mend_noted() {
    let place = wide(format!("{FOR_ONE}{MAKER}"));
    let mut found: HKEY = std::ptr::null_mut();
    // SAFETY: the key ends with a zero, and what was opened is closed.
    let there = unsafe {
        let there = RegOpenKeyExW(HKEY_CURRENT_USER, place.as_ptr(), 0, KEY_READ, &mut found) == 0;
        if there {
            RegCloseKey(found);
        }
        there
    };
    if there {
        written_as_old(MAKER, &[]);
    }
}

/// Below this the games have their places.
const MAKER: &str = "Unreal Technology";

/// Any of these values that is written down there already.
fn first_text(root: HKEY, above: &str, key: &str, values: &[(&str, &OsStr)]) -> Option<String> {
    let key = wide(format!("{above}{key}"));
    values
        .iter()
        .find_map(|(name, _)| text_at(root, &key, name))
}

/// A value from there, as an old program finds it.
pub fn noted(key: &str, name: &str) -> Option<String> {
    [(HKEY_CURRENT_USER, FOR_ONE), (HKEY_LOCAL_MACHINE, FOR_ALL)]
        .into_iter()
        .find_map(|(root, above)| text_at(root, &wide(format!("{above}{key}")), name))
}

/// Takes the values of a game away that were written for this user.
pub fn forget_noted(key: &str) {
    let key = wide(format!("{FOR_ONE}{key}"));
    // SAFETY: the key ends with a zero. It is the one of this game alone.
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr());
    }
}

/// The graphics cards Windows has a driver for: name, version of the driver
/// and its date. One that was taken out may still be among them.
pub fn graphics_drivers() -> Vec<[String; 3]> {
    (0..32)
        .filter_map(|number| {
            let key = wide(format!(
                "SYSTEM\\CurrentControlSet\\Control\\Class\\\
                 {{4d36e968-e325-11ce-bfc1-08002be10318}}\\{number:04}"
            ));
            let text = |name: &str| text_at(HKEY_LOCAL_MACHINE, &key, name);
            Some([
                text("DriverDesc")?,
                text("DriverVersion")?,
                text("DriverDate")?,
            ])
        })
        .collect()
}

/// A text in the registry. `key` ends with a zero.
fn text_at(root: HKEY, key: &[u16], name: &str) -> Option<String> {
    let name = wide(name);
    let mut text = [0u16; 512];
    let mut size = std::mem::size_of_val(&text) as u32;
    // SAFETY: both names end with a zero, and `size` is the size of `text`
    // in bytes.
    let result = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = text.iter().position(|c| *c == 0)?;
    (result == 0 && length > 0).then(|| String::from_utf16_lossy(&text[..length]))
}

/// Which card Windows was asked to draw a running program with, for the log.
/// `None`: there is only one, or it goes by its own guess.
pub fn card_asked_for(process: u32) -> Option<String> {
    let key = wide("Software\\Microsoft\\DirectX\\UserGpuPreferences");
    text_at(
        HKEY_CURRENT_USER,
        &key,
        &program_of(process)?.to_string_lossy(),
    )
}

/// Has Windows draw a program with the stronger of two graphics cards. It
/// goes by its own guess otherwise, and for games this old that is often the
/// one built into the processor. This is what "Graphics" in the settings of
/// Windows writes; what somebody has chosen there stays.
pub fn draw_with_the_stronger_card(program: &Path) {
    let key = wide("Software\\Microsoft\\DirectX\\UserGpuPreferences");
    let program = program.to_string_lossy().replace('/', "\\");
    let absolute = program.get(1..3) == Some(":\\");
    if !absolute
        || graphics_drivers().len() < 2
        || text_at(HKEY_CURRENT_USER, &key, &program).is_some()
    {
        return;
    }
    let (name, value) = (wide(program), wide("GpuPreference=2;"));
    // SAFETY: all texts end with a zero, and the size is that of `value` in
    // bytes. Failing is fine: Windows then guesses as before.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            std::mem::size_of_val(value.as_slice()) as u32,
        );
    }
}

/// The memory of the largest graphics card, in bytes.
pub fn graphics_memory() -> Option<u64> {
    let name = wide("HardwareInformation.qwMemorySize");
    (0..32)
        .filter_map(|number| {
            let key = wide(format!(
                "SYSTEM\\CurrentControlSet\\Control\\Class\\\
                 {{4d36e968-e325-11ce-bfc1-08002be10318}}\\{number:04}"
            ));
            let mut bytes = 0u64;
            let mut size = std::mem::size_of_val(&bytes) as u32;
            // SAFETY: both names end with a zero, and `size` is the size of
            // `bytes`.
            let result = unsafe {
                RegGetValueW(
                    HKEY_LOCAL_MACHINE,
                    key.as_ptr(),
                    name.as_ptr(),
                    RRF_RT_REG_QWORD,
                    std::ptr::null_mut(),
                    (&raw mut bytes).cast(),
                    &mut size,
                )
            };
            (result == 0).then_some(bytes)
        })
        .max()
}

/// The library Windows finds a class in, under `root` and the key `classes`.
fn library_of(root: HKEY, classes: &str, class: &str) -> Option<String> {
    let key = wide(format!("{classes}CLSID\\{class}\\InprocServer32"));
    let mut text = [0u16; 1024];
    let mut size = std::mem::size_of_val(&text) as u32;
    // Text with places in it comes filled in.
    // SAFETY: the key ends with a zero, no name means its own value, and
    // `size` is the size of `text` in bytes.
    let result = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = text.iter().position(|c| *c == 0)?;
    (result == 0).then(|| String::from_utf16_lossy(&text[..length]))
}

/// Where classes are kept, those of one user and those of everybody.
const CLASSES: &str = "Software\\Classes\\";

/// Whether a program that asks Windows for this class gets one.
pub fn class_is_known(class: &str) -> bool {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .any(|root| library_of(root, CLASSES, class).is_some())
}

/// Tells Windows, for this user only, in which library a class is.
pub fn lend_class(class: &str, library: &Path) -> bool {
    let key = wide(format!("{CLASSES}CLSID\\{class}\\InprocServer32"));
    let model = wide("ThreadingModel");
    let set = |name: *const u16, value: &[u16]| {
        // SAFETY: all of them end with a zero, and the size is in bytes.
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name,
                REG_SZ,
                value.as_ptr().cast(),
                std::mem::size_of_val(value) as u32,
            )
        };
        result == 0
    };
    set(std::ptr::null(), &wide(library)) && set(model.as_ptr(), &wide("Both"))
}

/// Undoes that, if it is still this library.
pub fn take_class_back(class: &str, library: &Path) {
    let now = library_of(HKEY_CURRENT_USER, CLASSES, class);
    if now.is_none_or(|now| Path::new(&now) != library) {
        return;
    }
    let key = wide(format!("{CLASSES}CLSID\\{class}"));
    // SAFETY: the key ends with a zero. It is the one of this class alone.
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr());
    }
}

/// Puts the image of a disc into Windows and answers with its drive. An
/// image that is in already stays where it is.
pub fn insert_disc(image: &Path) -> Option<PathBuf> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // The path goes in as a variable and never becomes part of the script.
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        $image = Get-DiskImage -ImagePath $env:DECK16_DISC; \
        if (-not $image.Attached) { $image = Mount-DiskImage -ImagePath $env:DECK16_DISC -PassThru }; \
        for ($i = 0; $i -lt 40; $i++) { \
            $letter = ($image | Get-Volume -ErrorAction SilentlyContinue).DriveLetter; \
            if ($letter) { [Console]::Out.Write($letter); exit 0 }; \
            Start-Sleep -Milliseconds 250 }; \
        exit 1";
    let system = std::env::var_os("SystemRoot")?;
    let shell = Path::new(&system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let output = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("DECK16_DISC", image)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let letter = char::from(*output.stdout.first()?);
    (output.status.success() && letter.is_ascii_alphabetic())
        .then(|| PathBuf::from(format!("{letter}:\\")))
}

/// What Windows calls a drive for discs, `DRIVE_CDROM`.
const DISC_DRIVE: u32 = 5;

/// The discs in the drives: letter and name.
pub fn discs() -> Vec<(char, String)> {
    // SAFETY: only sets how this thread hears of an empty drive: quietly.
    unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut()) };
    // SAFETY: asks for nothing but a number.
    let drives = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(at, _)| drives & (1 << at) != 0)
        .filter_map(|(_, letter)| {
            let root = wide(Path::new(&format!("{letter}:\\")));
            // SAFETY: the text ends with a zero.
            if unsafe { GetDriveTypeW(root.as_ptr()) } != DISC_DRIVE {
                return None;
            }
            let mut name = [0u16; 64];
            // SAFETY: the text ends with a zero, the length is that of the
            // room for the name, and everything else may be left out.
            let there = unsafe {
                GetVolumeInformationW(
                    root.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                )
            } != 0;
            let length = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            there.then(|| (letter, String::from_utf16_lossy(&name[..length])))
        })
        .collect()
}

/// Opens a program as a double click would, so that Windows asks for the
/// rights an old setup needs.
pub fn open_program(program: &Path) -> bool {
    let Some(folder) = program.parent() else {
        return false;
    };
    let (program, folder) = (wide(program), wide(folder));
    // SAFETY: both texts end with a zero; everything else may be left out.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            program.as_ptr(),
            std::ptr::null(),
            folder.as_ptr(),
            SW_SHOWNORMAL,
        )
    };
    // Windows answers with a number above 32 if it worked.
    result as usize > 32
}

/// Bytes the user may still write on the disk of this directory.
pub fn free_space(directory: &Path) -> Option<u64> {
    let name = wide(directory);
    let mut free = 0u64;
    // SAFETY: `name` ends with a zero, `free` is ours; the other two results
    // may be left out.
    let worked = unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (worked != 0).then_some(free)
}

/// The folder with the documents of the user, wherever they keep them.
pub fn documents() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Documents)
}

/// The desktop of the user. With OneDrive it may lie in there.
pub fn desktop() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop)
}

fn known_folder(folder: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let mut found: *mut u16 = std::ptr::null_mut();
    // SAFETY: the identifier is a constant, there is no flag and no other
    // user, and `found` is ours.
    let result = unsafe { SHGetKnownFolderPath(folder, 0, std::ptr::null_mut(), &mut found) };
    let path = (result == 0 && !found.is_null()).then(|| {
        // SAFETY: Windows wrote a text that ends with a zero.
        let length = unsafe { (0..).take_while(|&i| *found.add(i) != 0).count() };
        // SAFETY: that many characters are there.
        let text = unsafe { std::slice::from_raw_parts(found, length) };
        PathBuf::from(std::ffi::OsString::from_wide(text))
    });
    // SAFETY: the text is to be given back this way, also after a failure.
    unsafe { CoTaskMemFree(found.cast()) };
    path.filter(|path| path.is_absolute())
}

/// Has a drive, "E:", give out its disc.
pub fn eject(drive: &str) {
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Ioctl::IOCTL_STORAGE_EJECT_MEDIA;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let name = wide(format!(r"\\.\{drive}"));
    // SAFETY: the name ends with a zero, the handle is checked and closed,
    // and nothing is handed over or awaited.
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let nobody = std::ptr::null_mut();
        let file = CreateFileW(
            name.as_ptr(),
            FILE_GENERIC_READ,
            share,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            nobody,
        );
        if file == INVALID_HANDLE_VALUE {
            return;
        }
        let mut length = 0;
        DeviceIoControl(
            file,
            IOCTL_STORAGE_EJECT_MEDIA,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &raw mut length,
            std::ptr::null_mut(),
        );
        CloseHandle(file);
    }
}

/// A program and everything it starts, which all end when this goes, also when
/// Deck16 itself is ended by force.
pub struct Together(windows_sys::Win32::Foundation::HANDLE);

impl Together {
    /// `None`: Windows would not, and the program runs by itself.
    pub fn with(child: &std::process::Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: every handle is checked, `limits` has the size that is
        // said, and the handle of the child lives as long as the child.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let together = Self(job);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = u32::try_from(std::mem::size_of_val(&limits)).ok()?;
            let kind = JobObjectExtendedLimitInformation;
            let told = SetInformationJobObject(job, kind, (&raw const limits).cast(), size);
            let in_it = told != 0 && AssignProcessToJobObject(job, child.as_raw_handle()) != 0;
            in_it.then_some(together)
        }
    }

    /// Leaves them next to nothing of the processor, or all they want.
    pub fn hold_back(&self, on: bool) {
        /// In hundredths of a percent of the whole computer. None at all is
        /// no choice Windows gives.
        const LITTLE: u32 = 300;
        // SAFETY: nothing but numbers, and `size` is what they take.
        unsafe {
            let mut rate: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION = std::mem::zeroed();
            if on {
                rate.ControlFlags =
                    JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;
                rate.Anonymous.CpuRate = LITTLE;
            }
            let size = std::mem::size_of_val(&rate) as u32;
            let kind = JobObjectCpuRateControlInformation;
            SetInformationJobObject(self.0, kind, (&raw const rate).cast(), size);
        }
    }
}

impl Drop for Together {
    fn drop(&mut self) {
        // SAFETY: made above, and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// Whether a program with this file name is running.
pub fn is_running(name: &OsStr) -> bool {
    process_of(name).is_some()
}

/// Ends a program without asking it, and what it has started.
pub fn end(process: u32) {
    let all: Vec<(u32, u32)> = processes()
        .into_iter()
        .map(|(process, parent, _)| (process, parent))
        .collect();
    // Not the browser a game has opened, only what belongs to it: programs
    // from its own folder. They lie up to two folders below that.
    // Windows does not mind how a path is written, large or small.
    let program_of = |process| {
        program_of(process).map(|path| PathBuf::from(path.to_string_lossy().to_lowercase()))
    };
    let home = program_of(process).and_then(|program| home_of(&program, &everybodys()));
    let belongs = |child: u32| {
        let program = program_of(child);
        let both = home.as_ref().zip(program);
        both.is_some_and(|(home, program)| program.starts_with(home))
    };
    let mut family = vec![process];
    let mut at = 0;
    while let Some(&parent) = family.get(at) {
        at += 1;
        // Of one that is gone nobody can say whose children these are.
        let Some((began, _)) = state_of(parent) else {
            continue;
        };
        for &(child, _) in all.iter().filter(|(_, of)| *of == parent) {
            // Numbers are given out again: what is older than its parent was
            // started by another one that had the number before.
            let younger = state_of(child).is_some_and(|(own, _)| own >= began);
            let is_new = child != std::process::id() && !family.contains(&child);
            if younger && is_new && belongs(child) {
                family.push(child);
            }
        }
    }
    for process in family {
        // SAFETY: the handle is checked, and closed right after.
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, process);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }
}

/// The folders that hold what belongs to other programs too, in small letters.
fn everybodys() -> Vec<PathBuf> {
    let names = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
    ];
    let set = names.iter().filter_map(std::env::var_os);
    set.map(|path| PathBuf::from(path.to_string_lossy().to_lowercase()))
        .collect()
}

/// The folder of the game a program belongs to: up to two above its own, but
/// none that is or holds one of `everybodys`, and no whole drive.
fn home_of(program: &Path, everybodys: &[PathBuf]) -> Option<PathBuf> {
    let is_shared = |folder: &Path| {
        folder.parent().is_none() || everybodys.iter().any(|one| one.starts_with(folder))
    };
    let above = program.parent()?.ancestors().take(3);
    Some(above.take_while(|one| !is_shared(one)).last()?.to_owned())
}

/// The file a running program was started from.
fn program_of(process: u32) -> Option<PathBuf> {
    let mut text = [0u16; 1024];
    let mut size = text.len() as u32;
    // SAFETY: the handle is checked and closed, and `size` is that of `text`.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let told = QueryFullProcessImageNameW(handle, 0, text.as_mut_ptr(), &mut size) != 0;
        CloseHandle(handle);
        told.then(|| PathBuf::from(OsString::from_wide(&text[..size as usize])))
    }
}

/// How long a program has kept the processor busy since it began.
pub fn worked(process: u32) -> Option<Duration> {
    // SAFETY: the handle is checked and closed, and every answer is ours.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let mut times = [std::mem::zeroed(); 4];
        let [began, ended, kernel, user] = &mut times;
        let told = GetProcessTimes(handle, began, ended, kernel, user) != 0;
        CloseHandle(handle);
        let of =
            |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        // In steps of 100 nanoseconds.
        told.then(|| Duration::from_nanos((of(times[2]) + of(times[3])) * 100))
    }
}

/// When a program began, and whether it still works. One that has ended stays
/// in the list of Windows for as long as anything holds it, such as the driver
/// of the graphics card.
fn state_of(process: u32) -> Option<(u64, bool)> {
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: the handle is checked and closed, and every answer is ours.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let mut times = [std::mem::zeroed(); 4];
        let [began, ended, kernel, user] = &mut times;
        let mut code = STILL_ACTIVE;
        let told = GetProcessTimes(handle, began, ended, kernel, user) != 0;
        GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        let began = u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime);
        told.then_some((began, code == STILL_ACTIVE))
    }
}

/// A running program with this file name.
pub fn process_of(name: &OsStr) -> Option<u32> {
    let wanted = name.to_string_lossy().to_lowercase();
    let mut all = processes().into_iter();
    let found = all.find(|(process, _, name)| {
        // Of a program of somebody else Windows says nothing.
        *name == wanted && state_of(*process).is_none_or(|(_, works)| works)
    });
    found.map(|(process, ..)| process)
}

/// All programs that run: number, who started it, and file name in small
/// letters.
fn processes() -> Vec<(u32, u32, String)> {
    // SAFETY: the list is closed below; `entry` has the size it says.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = Vec::new();
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more {
            let length = entry.szExeFile.iter().position(|c| *c == 0);
            let length = length.unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase();
            found.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_a_game_holds_nothing_of_others() {
        let shared = [r"c:\program files (x86)", r"c:\users\me"].map(PathBuf::from);
        let of = |program: &str| home_of(Path::new(program), &shared);
        let is = |folder: &str| Some(PathBuf::from(folder));
        let ut3 = r"c:\program files (x86)\unreal tournament 3\binaries\ut3.exe";
        assert_eq!(of(ut3), is(r"c:\program files (x86)\unreal tournament 3"));
        assert_eq!(
            of(r"c:\users\me\ut2004\system\ut2004.exe"),
            is(r"c:\users\me\ut2004")
        );
        assert_eq!(of(r"d:\ut\ut4\binaries\win64\ut4.exe"), is(r"d:\ut\ut4"));
        assert_eq!(of(r"c:\program files (x86)\one.exe"), None);
        assert_eq!(of(r"d:\one.exe"), None);
    }

    #[test]
    fn what_runs_together_ends_together() {
        // One that starts another and waits for it.
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 60 127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let together = Together::with(&child).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert!(child.try_wait().unwrap().is_none());
        drop(together);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(std::time::Instant::now() < until, "still runs");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn a_program_ends_with_what_it_started() {
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 61 127.0.0.1 & rem"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let of_it = || {
            let mut all = processes().into_iter();
            all.any(|(process, parent, name)| {
                parent == child.id() && name == "ping.exe" && state_of(process).unwrap().1
            })
        };
        assert!(of_it());
        end(child.id());
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!of_it());
        assert_eq!(child.wait().unwrap().code(), Some(1));
    }

    #[test]
    fn this_test_is_running_and_has_a_disk() {
        let program = std::env::current_exe().unwrap();
        assert!(is_running(program.file_name().unwrap()));
        assert!(!is_running(OsStr::new("no such program.exe")));
        // One that runs for half a minute, and is ended before.
        let mut other = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert!(process_of(OsStr::new("ping.exe")).is_some());
        end(other.id());
        assert!(!other.wait().unwrap().success());
        assert_eq!(noted_folder("no such game"), None);
        const KEY: &str = "Deck16 test\\Installed Apps\\Game";
        assert_eq!(noted(KEY, "Folder"), None);
        assert!(note(
            KEY,
            &[("Folder", "C:\\one".as_ref()), ("Version", "1".as_ref())]
        ));
        assert!(note(KEY, &[("Folder", "C:\\two".as_ref())]));
        assert_eq!(noted(KEY, "Folder").as_deref(), Some("C:\\two"));
        assert_eq!(noted(KEY, "Version").as_deref(), Some("1"));
        forget_noted("Deck16 test");
        assert!(free_space(program.parent().unwrap()).unwrap() > 0);
    }
}
