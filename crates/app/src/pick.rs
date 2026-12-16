// SPDX-License-Identifier: GPL-3.0-only

//! The system's own window for choosing the images of original discs.

use std::io;
use std::path::PathBuf;
use tauri::WebviewWindow;

/// Nothing was chosen if the answer is empty.
#[cfg(target_os = "macos")]
pub fn discs(_: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    // The text goes in as an argument and never becomes part of the script.
    let output = std::process::Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "activate",
            "-e",
            "POSIX path of (choose file with prompt (item 1 of argv) of type {\"iso\", \"public.iso-image\"})",
            "-e",
            "end run",
            "--",
        ])
        .arg(prompt)
        .stdin(std::process::Stdio::null())
        .output()?;
    let path = String::from_utf8_lossy(&output.stdout);
    let path = path.strip_suffix('\n').unwrap_or(&path);
    let chosen = output.status.success() && !path.is_empty();
    Ok(chosen.then(|| path.into()).into_iter().collect())
}

/// Any files, several at once.
#[cfg(target_os = "macos")]
pub fn any(_: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    let script = [
        "on run argv",
        "activate",
        "set chosen to choose file with prompt (item 1 of argv) with multiple selections allowed",
        "set answer to \"\"",
        "repeat with one in chosen",
        "set answer to answer & POSIX path of one & linefeed",
        "end repeat",
        "return answer",
        "end run",
    ];
    let mut command = std::process::Command::new("/usr/bin/osascript");
    for line in script {
        command.args(["-e", line]);
    }
    let output = command
        .arg("--")
        .arg(prompt)
        .stdin(std::process::Stdio::null())
        .output()?;
    if !output.status.success() {
        // That is how it says that nothing was chosen.
        return Ok(Vec::new());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect())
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
