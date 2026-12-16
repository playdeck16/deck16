// SPDX-License-Identifier: GPL-3.0-only

//! The system's own window for choosing the images of original discs.

use std::io;
use std::path::PathBuf;
use tauri::WebviewWindow;

/// Nothing was chosen if the answer is empty.
#[cfg(target_os = "macos")]
pub fn discs(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    mac::choose(window, prompt, &[c"iso"], false)
}

/// Any files or folders, several at once.
#[cfg(target_os = "macos")]
pub fn any(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    mac::choose(window, prompt, &[], true)
}

/// The panel of macOS, in the app itself. It used to be asked for through a
/// script in a process of its own: that took seconds to appear, and the
/// window stayed free meanwhile, so a second click brought a second panel.
#[cfg(target_os = "macos")]
mod mac {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, sel};
    use std::ffi::{c_char, CStr, CString};
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use tauri::WebviewWindow;

    /// One panel at a time, whatever asks.
    static OPEN: AtomicBool = AtomicBool::new(false);

    /// Waits for the choice. `kinds` are endings of file names; none means
    /// every file. Never call this on the main thread: the panel runs there.
    pub fn choose(
        window: &WebviewWindow,
        prompt: &str,
        kinds: &'static [&'static CStr],
        many: bool,
    ) -> io::Result<Vec<PathBuf>> {
        if OPEN.swap(true, Ordering::SeqCst) {
            return Ok(Vec::new());
        }
        let prompt = CString::new(prompt.replace('\0', " ")).unwrap_or_default();
        let (answer, chosen) = mpsc::channel();
        let asked = window.run_on_main_thread(move || {
            // SAFETY: this is the main thread, where panels belong.
            let _ = answer.send(unsafe { ask(&prompt, kinds, many) });
        });
        let chosen = match asked {
            Ok(()) => chosen.recv().map_err(io::Error::other),
            Err(error) => Err(io::Error::other(error)),
        };
        OPEN.store(false, Ordering::SeqCst);
        chosen
    }

    /// # Safety
    /// This must be the main thread.
    unsafe fn ask(prompt: &CStr, kinds: &[&CStr], many: bool) -> Vec<PathBuf> {
        // SAFETY: as promised by the caller; the messages are public ones
        // of AppKit, with the arguments and results they are documented with.
        unsafe {
            let panel = panel(prompt, kinds, many);
            if panel.is_null() {
                return Vec::new();
            }
            // 1 is the answer of the button that opens.
            let answer: isize = msg_send![panel, runModal];
            if answer == 1 {
                chosen(panel)
            } else {
                Vec::new()
            }
        }
    }

    /// The panel, set up and not yet shown. What it hands out belongs to the
    /// pool of the main thread's turn.
    ///
    /// # Safety
    /// This must be the main thread.
    unsafe fn panel(prompt: &CStr, kinds: &[&CStr], many: bool) -> *mut AnyObject {
        let (Some(panels), Some(texts), Some(lists)) = (
            AnyClass::get(c"NSOpenPanel"),
            AnyClass::get(c"NSString"),
            AnyClass::get(c"NSMutableArray"),
        ) else {
            return std::ptr::null_mut();
        };
        // SAFETY: all messages are public ones of AppKit and Foundation, with
        // the arguments and results they are documented with.
        unsafe {
            let text = |of: &CStr| -> *mut AnyObject {
                msg_send![texts, stringWithUTF8String: of.as_ptr()]
            };
            let panel: *mut AnyObject = msg_send![panels, openPanel];
            if panel.is_null() {
                return panel;
            }
            let _: () = msg_send![panel, setCanChooseFiles: true];
            let _: () = msg_send![panel, setCanChooseDirectories: many];
            let _: () = msg_send![panel, setAllowsMultipleSelection: many];
            let _: () = msg_send![panel, setResolvesAliases: true];
            let message = text(prompt);
            if !message.is_null() {
                let _: () = msg_send![panel, setMessage: message];
            }
            if !kinds.is_empty() && panels.instance_method(sel!(setAllowedFileTypes:)).is_some() {
                let endings: *mut AnyObject = msg_send![lists, array];
                for kind in kinds {
                    let ending = text(kind);
                    if !endings.is_null() && !ending.is_null() {
                        let _: () = msg_send![endings, addObject: ending];
                    }
                }
                if !endings.is_null() {
                    let _: () = msg_send![panel, setAllowedFileTypes: endings];
                }
            }
            panel
        }
    }

    /// What was chosen in a panel.
    ///
    /// # Safety
    /// `panel` must be a living `NSOpenPanel`, and this the main thread.
    unsafe fn chosen(panel: *mut AnyObject) -> Vec<PathBuf> {
        // SAFETY: as above.
        unsafe {
            let places: *mut AnyObject = msg_send![panel, URLs];
            if places.is_null() {
                return Vec::new();
            }
            let count: usize = msg_send![places, count];
            let mut chosen = Vec::with_capacity(count);
            for at in 0..count {
                let place: *mut AnyObject = msg_send![places, objectAtIndex: at];
                let path: *mut AnyObject = msg_send![place, path];
                if path.is_null() {
                    continue;
                }
                let name: *const c_char = msg_send![path, UTF8String];
                if !name.is_null() {
                    use std::os::unix::ffi::OsStrExt;
                    let bytes = CStr::from_ptr(name).to_bytes();
                    chosen.push(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)));
                }
            }
            chosen
        }
    }
}

#[cfg(target_os = "linux")]
pub fn any(_: &WebviewWindow, _: &str) -> io::Result<Vec<PathBuf>> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
pub fn any(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(window, prompt, "*.*")
}

#[cfg(target_os = "linux")]
pub fn discs(_: &WebviewWindow, _: &str) -> io::Result<Vec<PathBuf>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The same for a game nobody may offer: discs, a setup or an archive.
#[cfg(not(windows))]
pub fn own(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    any(window, prompt)
}

#[cfg(windows)]
pub fn own(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(
        window,
        prompt,
        "*.iso;*.img;*.bin;*.mdf;*.cue;*.rar;*.zip;*.7z;*.tar;*.gz;*.tgz;*.xz;*.bz2;*.r00;*.001;*.exe",
    )
}

#[cfg(windows)]
pub fn discs(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(window, prompt, "*.iso;*.img")
}

/// Nothing was chosen if the answer is empty. Several files can be chosen,
/// because some games came on several discs.
#[cfg(windows)]
fn choose(window: &WebviewWindow, prompt: &str, kinds: &str) -> io::Result<Vec<PathBuf>> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    let title: Vec<u16> = prompt.encode_utf16().chain([0]).collect();
    let kinds: Vec<u16> = format!("{kinds}\0{kinds}\0\0").encode_utf16().collect();
    let mut names = vec![0u16; 32 * 1024];
    // SAFETY: all texts end with a zero and outlive the call, and `names` has
    // the length that is given.
    let chosen = unsafe {
        let mut ask: OPENFILENAMEW = std::mem::zeroed();
        ask.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ask.hwndOwner = window
            .hwnd()
            .map_or(std::ptr::null_mut(), |owner| owner.0.cast());
        ask.lpstrFilter = kinds.as_ptr();
        ask.lpstrFile = names.as_mut_ptr();
        ask.nMaxFile = names.len() as u32;
        ask.lpstrTitle = title.as_ptr();
        ask.Flags = OFN_EXPLORER
            | OFN_ALLOWMULTISELECT
            | OFN_FILEMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ask) == 0 {
            return match CommDlgExtendedError() {
                0 => Ok(Vec::new()),
                code => Err(io::Error::other(format!("the file dialog failed: {code}"))),
            };
        }
        names
    };
    Ok(paths(&chosen))
}

/// The answer of the Windows dialog: one path, or a folder and then the names
/// of the files in it. Each ends with a zero, the whole with another one.
#[cfg(any(windows, test))]
fn paths(answer: &[u16]) -> Vec<PathBuf> {
    let parts: Vec<String> = answer
        .split(|c| *c == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    match parts.as_slice() {
        [folder, names @ ..] if !names.is_empty() => names
            .iter()
            .map(|name| PathBuf::from(folder).join(name))
            .collect(),
        one => one.iter().map(PathBuf::from).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_or_several_in_a_folder() {
        let read = |text: &str| paths(&text.encode_utf16().collect::<Vec<_>>());
        assert!(read("\0\0").is_empty());
        assert_eq!(read("/d/a.iso\0\0\0"), [PathBuf::from("/d/a.iso")]);
        let folder = PathBuf::from("/d");
        assert_eq!(
            read("/d\0a b.iso\0c.iso\0\0"),
            [folder.join("a b.iso"), folder.join("c.iso")]
        );
    }
}
