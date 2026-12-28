// SPDX-License-Identifier: GPL-3.0-only

//! Raw FFI declarations for the statically linked libarchive and libunshield.
//!
//! Only the small part of each API that Deck16 uses is declared here, written
//! by hand against the headers of the pinned versions in `third_party/`.
//! The safe wrappers live in `deck16-core`.

#![allow(non_camel_case_types)]

pub mod md5_shim;

use std::os::raw::{c_char, c_int, c_uint, c_void};

// Force the linker to keep the compression libraries that libarchive and
// unshield call into.
extern crate bzip2_sys;
extern crate liblzma_sys;
extern crate libz_sys;

/// Version of the bundled unshield sources (unshield has no runtime version call).
pub const UNSHIELD_VERSION: &str = env!("DECK16_UNSHIELD_VERSION");

// ---------------------------------------------------------------------------
// libarchive
// ---------------------------------------------------------------------------

/// Opaque `struct archive`.
#[repr(C)]
pub struct archive {
    _private: [u8; 0],
}

/// Opaque `struct archive_entry`.
#[repr(C)]
pub struct archive_entry {
    _private: [u8; 0],
}

pub const ARCHIVE_EOF: c_int = 1;
pub const ARCHIVE_OK: c_int = 0;
pub const ARCHIVE_RETRY: c_int = -10;
pub const ARCHIVE_WARN: c_int = -20;
pub const ARCHIVE_FAILED: c_int = -25;
pub const ARCHIVE_FATAL: c_int = -30;

/// `__LA_MODE_T`: `unsigned short` on Windows, `mode_t` elsewhere.
#[cfg(windows)]
pub type la_mode_t = std::os::raw::c_ushort;
#[cfg(not(windows))]
pub type la_mode_t = libc::mode_t;

pub const AE_IFMT: la_mode_t = 0o170000;
pub const AE_IFREG: la_mode_t = 0o100000;
pub const AE_IFLNK: la_mode_t = 0o120000;
pub const AE_IFDIR: la_mode_t = 0o040000;

extern "C" {
    pub fn archive_version_string() -> *const c_char;

    pub fn archive_read_new() -> *mut archive;
    // Filters and formats are enabled one by one. `archive_read_support_filter_all`
    // would fall back to running external programs (bzip2, zstd, ...) for filters
    // that are not compiled in; Deck16 must never do that.
    pub fn archive_read_support_filter_gzip(a: *mut archive) -> c_int;
    pub fn archive_read_support_filter_bzip2(a: *mut archive) -> c_int;
    pub fn archive_read_support_filter_xz(a: *mut archive) -> c_int;
    pub fn archive_read_support_format_iso9660(a: *mut archive) -> c_int;
    pub fn archive_read_support_format_zip(a: *mut archive) -> c_int;
    pub fn archive_read_set_format_option(
        a: *mut archive,
        module: *const c_char,
        option: *const c_char,
        value: *const c_char,
    ) -> c_int;
    pub fn archive_read_support_format_7zip(a: *mut archive) -> c_int;
    pub fn archive_read_support_format_rar(a: *mut archive) -> c_int;
    pub fn archive_read_support_format_rar5(a: *mut archive) -> c_int;
    pub fn archive_read_support_format_tar(a: *mut archive) -> c_int;
    pub fn archive_read_support_format_cab(a: *mut archive) -> c_int;
    pub fn archive_read_support_filter_lzma(a: *mut archive) -> c_int;
    /// Several files that are one archive, in their order. The list ends
    /// with a null pointer.
    #[cfg(not(windows))]
    pub fn archive_read_open_filenames(
        a: *mut archive,
        filenames: *const *const c_char,
        block_size: usize,
    ) -> c_int;
    #[cfg(windows)]
    pub fn archive_read_open_filenames_w(
        a: *mut archive,
        filenames: *const *const u16,
        block_size: usize,
    ) -> c_int;
    pub fn archive_read_open_filename(
        a: *mut archive,
        filename: *const c_char,
        block_size: usize,
    ) -> c_int;
    #[cfg(windows)]
    pub fn archive_read_open_filename_w(
        a: *mut archive,
        filename: *const u16,
        block_size: usize,
    ) -> c_int;
    // For an archive that lies inside another file.
    pub fn archive_read_set_read_callback(
        a: *mut archive,
        read: unsafe extern "C" fn(*mut archive, *mut c_void, *mut *const c_void) -> isize,
    ) -> c_int;
    pub fn archive_read_set_seek_callback(
        a: *mut archive,
        seek: unsafe extern "C" fn(*mut archive, *mut c_void, i64, c_int) -> i64,
    ) -> c_int;
    pub fn archive_read_set_callback_data(a: *mut archive, data: *mut c_void) -> c_int;
    pub fn archive_read_open1(a: *mut archive) -> c_int;
    pub fn archive_read_next_header(a: *mut archive, entry: *mut *mut archive_entry) -> c_int;
    pub fn archive_read_data(a: *mut archive, buffer: *mut c_void, size: usize) -> isize;
    pub fn archive_read_free(a: *mut archive) -> c_int;
    pub fn archive_filter_bytes(a: *mut archive, filter: c_int) -> i64;
    pub fn archive_error_string(a: *mut archive) -> *const c_char;
    pub fn archive_format_name(a: *mut archive) -> *const c_char;

    pub fn archive_entry_pathname(entry: *mut archive_entry) -> *const c_char;
    pub fn archive_entry_pathname_utf8(entry: *mut archive_entry) -> *const c_char;
    pub fn archive_entry_size(entry: *mut archive_entry) -> i64;
    pub fn archive_entry_size_is_set(entry: *mut archive_entry) -> c_int;
    pub fn archive_entry_filetype(entry: *mut archive_entry) -> la_mode_t;
    pub fn archive_entry_hardlink(entry: *mut archive_entry) -> *const c_char;
    pub fn archive_entry_symlink(entry: *mut archive_entry) -> *const c_char;
}

// ---------------------------------------------------------------------------
// libunshield
// ---------------------------------------------------------------------------

/// Opaque `Unshield` handle.
#[repr(C)]
pub struct Unshield {
    _private: [u8; 0],
}

/// Files that belong together; the numbers of the first and the last one.
#[repr(C)]
pub struct UnshieldFileGroup {
    pub name: *const c_char,
    pub first_file: c_uint,
    pub last_file: c_uint,
}

pub const UNSHIELD_LOG_LEVEL_LOWEST: c_int = 0;
pub const UNSHIELD_LOG_LEVEL_ERROR: c_int = 1;

extern "C" {
    pub fn unshield_set_log_level(level: c_int);
    pub fn unshield_open(filename: *const c_char) -> *mut Unshield;
    pub fn unshield_close(unshield: *mut Unshield);

    /// Null if there is no such group. Belongs to the handle.
    pub fn unshield_file_group_find(
        unshield: *mut Unshield,
        name: *const c_char,
    ) -> *mut UnshieldFileGroup;

    pub fn unshield_directory_count(unshield: *mut Unshield) -> c_int;
    pub fn unshield_directory_name(unshield: *mut Unshield, index: c_int) -> *const c_char;

    pub fn unshield_file_count(unshield: *mut Unshield) -> c_int;
    pub fn unshield_file_name(unshield: *mut Unshield, index: c_int) -> *const c_char;
    pub fn unshield_file_is_valid(unshield: *mut Unshield, index: c_int) -> bool;
    pub fn unshield_file_save(
        unshield: *mut Unshield,
        index: c_int,
        filename: *const c_char,
    ) -> bool;
    pub fn unshield_file_directory(unshield: *mut Unshield, index: c_int) -> c_int;
    pub fn unshield_file_size(unshield: *mut Unshield, index: c_int) -> usize;
}

// ---------------------------------------------------------------------------
// liblzma
// ---------------------------------------------------------------------------

/// Unpacks LZMA data that comes with its five bytes of properties and no
/// size, as Inno Setup writes it. `None` if it is damaged or would be larger
/// than `most`.
pub fn unpack_lzma(properties: [u8; 5], data: &[u8], most: usize) -> Option<Vec<u8>> {
    use liblzma_sys as lzma;
    // The oldest format of liblzma is the same with the size behind the
    // properties; all ones stand for an unknown one.
    let mut input = Vec::with_capacity(13 + data.len());
    input.extend_from_slice(&properties);
    input.extend_from_slice(&[0xff; 8]);
    input.extend_from_slice(data);
    let mut out = Vec::new();
    let mut part = vec![0u8; 64 * 1024];
    // SAFETY: an empty stream is all zeros. The pointers are those of
    // `input` and `part`, with their lengths, and both outlive the stream,
    // which is ended on every way out of the loop.
    unsafe {
        let mut stream: lzma::lzma_stream = std::mem::zeroed();
        if lzma::lzma_alone_decoder(&mut stream, 512 * 1024 * 1024) != lzma::LZMA_OK {
            return None;
        }
        stream.next_in = input.as_ptr();
        stream.avail_in = input.len();
        let whole = loop {
            stream.next_out = part.as_mut_ptr();
            stream.avail_out = part.len();
            let state = lzma::lzma_code(&mut stream, lzma::LZMA_RUN);
            let written = part.len() - stream.avail_out;
            out.extend_from_slice(&part[..written]);
            if out.len() > most {
                break false;
            }
            match state {
                lzma::LZMA_STREAM_END => break true,
                lzma::LZMA_OK if stream.avail_in > 0 || stream.avail_out == 0 => {}
                // Everything is read, and there is no mark for the end.
                lzma::LZMA_OK | lzma::LZMA_BUF_ERROR => break stream.avail_in == 0,
                _ => break false,
            }
        };
        lzma::lzma_end(&mut stream);
        whole.then_some(out)
    }
}

/// Unpacks LZMA data that comes without a size, piece by piece, as a setup of
/// the Nullsoft kind holds it. `properties` are the five bytes in front of
/// it. An error of `sink` ends the work and is handed back.
pub fn unpack_lzma_stream(
    properties: [u8; 5],
    from: &mut dyn std::io::Read,
    sink: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use liblzma_sys as lzma;
    use std::io::{Error, ErrorKind};

    struct Stream(lzma::lzma_stream);
    impl Drop for Stream {
        fn drop(&mut self) {
            // SAFETY: ending a stream that was never begun is allowed.
            unsafe { lzma::lzma_end(&mut self.0) }
        }
    }
    let damaged = || Error::new(ErrorKind::InvalidData, "the packed data is damaged");

    // SAFETY: an empty stream is all zeros.
    let mut stream = Stream(unsafe { std::mem::zeroed() });
    // SAFETY: the stream is empty and lives on this stack frame.
    if unsafe { lzma::lzma_alone_decoder(&mut stream.0, 512 * 1024 * 1024) } != lzma::LZMA_OK {
        return Err(Error::from(ErrorKind::OutOfMemory));
    }
    let mut input = vec![0xff; 64 * 1024];
    input[..5].copy_from_slice(&properties);
    // The properties, and all ones for a size nobody knows.
    let (mut at, mut filled, mut ended) = (0, 13, false);
    let mut out = vec![0u8; 256 * 1024];
    loop {
        if at == filled && !ended {
            at = 0;
            filled = loop {
                match from.read(&mut input) {
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    read => break read?,
                }
            };
            ended = filled == 0;
        }
        stream.0.next_in = input[at..filled].as_ptr();
        stream.0.avail_in = filled - at;
        stream.0.next_out = out.as_mut_ptr();
        stream.0.avail_out = out.len();
        // SAFETY: the pointers are those of `input` and `out` with their
        // lengths, set just now, and both outlive the call.
        let state = unsafe { lzma::lzma_code(&mut stream.0, lzma::LZMA_RUN) };
        at = filled - stream.0.avail_in;
        let written = out.len() - stream.0.avail_out;
        sink(&out[..written])?;
        match state {
            lzma::LZMA_STREAM_END => return Ok(()),
            // Everything is read, and there was no mark for the end.
            lzma::LZMA_OK | lzma::LZMA_BUF_ERROR if ended && written == 0 => {
                return Err(damaged());
            }
            lzma::LZMA_OK | lzma::LZMA_BUF_ERROR => {}
            _ => return Err(damaged()),
        }
    }
}

/// While it lives, names in archives are read as UTF-8 on this thread. The
/// library turns names around by the language settings of the program, and a
/// program for the Mac or Linux begins with none: all but the plainest
/// letters would then be an error. Nothing outside of this thread changes.
/// Windows does without: names are wide there.
#[cfg(unix)]
pub struct Utf8Names {
    ours: libc::locale_t,
    before: libc::locale_t,
    /// It belongs to the thread it was made on.
    _here: core::marker::PhantomData<*const ()>,
}

#[cfg(unix)]
impl Utf8Names {
    /// `None` if the system has no such setting; names are then read as ever.
    pub fn begin() -> Option<Self> {
        let known = [c"UTF-8", c"C.UTF-8", c"en_US.UTF-8"];
        known.iter().find_map(|name| {
            // SAFETY: the name is NUL-terminated, and no base is given.
            let ours = unsafe {
                libc::newlocale(libc::LC_CTYPE_MASK, name.as_ptr(), core::ptr::null_mut())
            };
            if ours.is_null() {
                return None;
            }
            // SAFETY: `ours` is valid and is freed only after it is put back.
            let before = unsafe { libc::uselocale(ours) };
            Some(Utf8Names {
                ours,
                before,
                _here: core::marker::PhantomData,
            })
        })
    }
}

#[cfg(unix)]
impl Drop for Utf8Names {
    fn drop(&mut self) {
        // SAFETY: on the same thread as the start, as the type cannot leave
        // it; `ours` is in use nowhere else once the former one is back.
        unsafe {
            libc::uselocale(self.before);
            libc::freelocale(self.ours);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn libarchive_is_linked_and_reports_its_version() {
        let version = unsafe { CStr::from_ptr(archive_version_string()) }
            .to_str()
            .unwrap();
        assert!(version.starts_with("libarchive 3."), "got {version}");
    }

    #[test]
    fn libarchive_reader_can_be_created() {
        unsafe {
            let a = archive_read_new();
            assert!(!a.is_null());
            // ARCHIVE_OK (not ARCHIVE_WARN) proves the filter is compiled in and
            // libarchive will not try to run an external program instead.
            assert_eq!(archive_read_support_filter_gzip(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_filter_bzip2(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_filter_xz(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_format_iso9660(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_format_zip(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_format_7zip(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_format_rar(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_format_rar5(a), ARCHIVE_OK);
            assert_eq!(archive_read_support_format_tar(a), ARCHIVE_OK);
            assert_eq!(archive_read_free(a), ARCHIVE_OK);
        }
    }

    #[test]
    fn unshield_is_linked() {
        unsafe {
            unshield_set_log_level(UNSHIELD_LOG_LEVEL_LOWEST);
            let missing = std::ffi::CString::new("/nonexistent/deck16/data1.cab").unwrap();
            assert!(unshield_open(missing.as_ptr()).is_null());
        }
        assert!(!UNSHIELD_VERSION.is_empty());
    }

    /// Unreal Tournament 2004 stopped at a file that the maker of a port had
    /// been given, which was started while it was being unpacked.
    #[cfg(windows)]
    #[test]
    fn no_open_file_goes_to_a_program_started_meanwhile() {
        use std::os::windows::ffi::OsStrExt;
        extern "C" {
            fn deck16_fopen(name: *const c_char, modes: *const c_char) -> *mut std::ffi::c_void;
            fn fclose(file: *mut std::ffi::c_void) -> c_int;
        }
        let folder = std::env::temp_dir().join(format!("deck16-open-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let written = folder.join("Jörg Łódź 地図.ut2");
        let read = folder.join("read.tar");
        std::fs::write(&read, [0; 10240]).unwrap();
        let name = std::ffi::CString::new(written.to_str().unwrap()).unwrap();
        let wide: Vec<_> = read.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: names that end with a zero, and every handle is closed once.
        let mut program = unsafe {
            let file = deck16_fopen(name.as_ptr(), c"wb".as_ptr());
            assert!(!file.is_null());
            let archive = archive_read_new();
            archive_read_support_format_tar(archive);
            assert_eq!(
                archive_read_open_filename_w(archive, wide.as_ptr().cast(), 10240),
                ARCHIVE_OK
            );
            let program = std::process::Command::new("ping")
                .args(["-n", "20", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            fclose(file);
            archive_read_free(archive);
            program
        };
        let moved = std::fs::rename(&written, folder.join("moved.ut2"));
        let gone = std::fs::rename(&read, folder.join("moved.tar"));
        let _ = program.kill();
        let _ = program.wait();
        let _ = std::fs::remove_dir_all(&folder);
        moved.unwrap();
        gone.unwrap();
    }
}
