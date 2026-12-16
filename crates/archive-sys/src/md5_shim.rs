// SPDX-License-Identifier: GPL-3.0-only

//! MD5 for unshield, written in Rust.
//!
//! unshield checks every unpacked file against the MD5 stored in the cabinet.
//! It is compiled against `shim/openssl/evp.h`, which maps the OpenSSL calls
//! it makes to the functions below. That keeps both OpenSSL and the RSA
//! reference implementation (with its advertising clause) out of the build.
//!
//! MD5 is used here only because the InstallShield format prescribes it, as
//! a check against damaged data. It protects nothing; trust comes from the
//! SHA-256 of the cabinet files, which is checked before unshield runs.

use md5::{Digest, Md5};
use std::os::raw::{c_int, c_uchar, c_uint, c_void};

/// Allocates a context. Freed with [`deck16_md5_ctx_free`].
#[no_mangle]
pub extern "C" fn deck16_md5_ctx_new() -> *mut Md5 {
    Box::into_raw(Box::new(Md5::new()))
}

/// # Safety
/// `ctx` must be NULL or a pointer from [`deck16_md5_ctx_new`] that has not
/// been freed yet.
#[no_mangle]
pub unsafe extern "C" fn deck16_md5_ctx_free(ctx: *mut Md5) {
    if !ctx.is_null() {
        // SAFETY: per the contract the pointer came from Box::into_raw.
        drop(unsafe { Box::from_raw(ctx) });
    }
}

/// Starts a new digest. Returns 1 on success and 0 on failure, like OpenSSL.
///
/// # Safety
/// `ctx` must be NULL or a live pointer from [`deck16_md5_ctx_new`].
#[no_mangle]
pub unsafe extern "C" fn deck16_md5_digest_init(
    ctx: *mut Md5,
    _algorithm: *const c_void,
    _engine: *mut c_void,
) -> c_int {
    // SAFETY: per the contract the pointer is NULL or valid and not aliased.
    match unsafe { ctx.as_mut() } {
        Some(state) => {
            *state = Md5::new();
            1
        }
        None => 0,
    }
}

/// # Safety
/// `ctx` as above; `data` must point to `count` readable bytes (it may be
/// NULL if `count` is 0).
#[no_mangle]
pub unsafe extern "C" fn deck16_md5_digest_update(
    ctx: *mut Md5,
    data: *const c_void,
    count: usize,
) -> c_int {
    // SAFETY: per the contract.
    let Some(state) = (unsafe { ctx.as_mut() }) else {
        return 0;
    };
    if count == 0 {
        return 1;
    }
    if data.is_null() {
        return 0;
    }
    // SAFETY: per the contract `data` points to `count` readable bytes.
    state.update(unsafe { std::slice::from_raw_parts(data as *const u8, count) });
    1
}

/// Writes the 16 digest bytes to `digest` and, if `size` is not NULL, 16 to
/// `size`. The context is ready for a new digest afterwards.
///
/// # Safety
/// `ctx` as above; `digest` must point to 16 writable bytes; `size` must be
/// NULL or point to a writable `unsigned int`.
#[no_mangle]
pub unsafe extern "C" fn deck16_md5_digest_final(
    ctx: *mut Md5,
    digest: *mut c_uchar,
    size: *mut c_uint,
) -> c_int {
    // SAFETY: per the contract.
    let Some(state) = (unsafe { ctx.as_mut() }) else {
        return 0;
    };
    if digest.is_null() {
        return 0;
    }
    let result = state.finalize_reset();
    // SAFETY: per the contract `digest` has room for the 16 bytes of an MD5.
    unsafe { std::ptr::copy_nonoverlapping(result.as_ptr(), digest, result.len()) };
    // SAFETY: per the contract `size` is NULL or writable.
    if let Some(size) = unsafe { size.as_mut() } {
        *size = result.len() as c_uint;
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md5_hex(parts: &[&[u8]]) -> String {
        let mut digest = [0u8; 16];
        let mut size: c_uint = 0;
        // SAFETY: the context is created and freed here, the buffers are valid.
        unsafe {
            let ctx = deck16_md5_ctx_new();
            assert_eq!(
                deck16_md5_digest_init(ctx, std::ptr::null(), std::ptr::null_mut()),
                1
            );
            for part in parts {
                assert_eq!(
                    deck16_md5_digest_update(ctx, part.as_ptr() as *const c_void, part.len()),
                    1
                );
            }
            assert_eq!(
                deck16_md5_digest_final(ctx, digest.as_mut_ptr(), &mut size),
                1
            );
            deck16_md5_ctx_free(ctx);
        }
        assert_eq!(size, 16);
        digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn known_digests_come_out() {
        // Test vectors from RFC 1321.
        assert_eq!(md5_hex(&[]), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(&[b"abc"]), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(&[b"message ", b"", b"digest"]),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
    }

    #[test]
    fn null_pointers_are_reported_not_dereferenced() {
        // SAFETY: NULL is allowed by every function's contract.
        unsafe {
            let null = std::ptr::null_mut();
            assert_eq!(
                deck16_md5_digest_init(null, std::ptr::null(), std::ptr::null_mut()),
                0
            );
            assert_eq!(
                deck16_md5_digest_update(null, b"x".as_ptr() as *const c_void, 1),
                0
            );
            assert_eq!(
                deck16_md5_digest_final(null, [0u8; 16].as_mut_ptr(), null as *mut c_uint),
                0
            );
            deck16_md5_ctx_free(null);

            let ctx = deck16_md5_ctx_new();
            assert_eq!(deck16_md5_digest_update(ctx, std::ptr::null(), 4), 0);
            assert_eq!(deck16_md5_digest_update(ctx, std::ptr::null(), 0), 1);
            assert_eq!(
                deck16_md5_digest_final(ctx, std::ptr::null_mut(), null as *mut c_uint),
                0
            );
            deck16_md5_ctx_free(ctx);
        }
    }
}
