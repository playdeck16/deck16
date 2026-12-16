// SPDX-License-Identifier: GPL-3.0-only

//! The few questions only Windows itself can answer.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

/// Bytes the user may still write on the disk of this directory.
pub fn free_space(directory: &Path) -> Option<u64> {
    let mut name: Vec<u16> = directory.as_os_str().encode_wide().collect();
    name.push(0);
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

/// Whether a program with this file name is running.
pub fn is_running(name: &OsStr) -> bool {
    let wanted = name.to_string_lossy().to_lowercase();
    // SAFETY: the list is closed below; `entry` has the size it says.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more && !found {
            let length = entry.szExeFile.iter().position(|c| *c == 0);
            let length = length.unwrap_or(entry.szExeFile.len());
            found = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase() == wanted;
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
        assert!(free_space(program.parent().unwrap()).unwrap() > 0);
    }
}
