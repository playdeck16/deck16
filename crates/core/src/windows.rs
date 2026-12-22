// SPDX-License-Identifier: GPL-3.0-only

//! The few questions only Windows itself can answer.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows_sys::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    RegDeleteTreeW, RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    REG_SZ, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY,
};
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Text as Windows wants it, with a zero at the end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Where the setup of a game from Epic's discs noted that it put the game.
pub fn noted_folder(game: &str) -> Option<PathBuf> {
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

/// The graphics cards Windows has a driver for: name, version of the driver
/// and its date. One that was taken out may still be among them.
pub fn graphics_drivers() -> Vec<[String; 3]> {
    (0..8)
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

/// The memory of the largest graphics card, in bytes.
pub fn graphics_memory() -> Option<u64> {
    let name = wide("HardwareInformation.qwMemorySize");
    (0..8)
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
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};
    let mut found: *mut u16 = std::ptr::null_mut();
    // SAFETY: the identifier is a constant, there is no flag and no other
    // user, and `found` is ours.
    let result =
        unsafe { SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut found) };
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

/// Whether a program with this file name is running.
pub fn is_running(name: &OsStr) -> bool {
    process_of(name).is_some()
}

/// Ends a program without asking it.
pub fn end(process: u32) {
    // SAFETY: the handle is checked, and closed right after.
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, process);
        if !handle.is_null() {
            TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
}

/// A running program with this file name.
pub fn process_of(name: &OsStr) -> Option<u32> {
    let wanted = name.to_string_lossy().to_lowercase();
    // SAFETY: the list is closed below; `entry` has the size it says.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more && found.is_none() {
            let length = entry.szExeFile.iter().position(|c| *c == 0);
            let length = length.unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase();
            found = (name == wanted).then_some(entry.th32ProcessID);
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
        assert!(free_space(program.parent().unwrap()).unwrap() > 0);
    }
}
