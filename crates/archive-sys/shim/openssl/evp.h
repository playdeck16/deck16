/* SPDX-License-Identifier: GPL-3.0-only */

/*
 * This is NOT OpenSSL.
 *
 * unshield verifies every unpacked file with MD5 and can take the MD5 code
 * either from a copy of RSA's 1991 reference implementation (whose license
 * carries an advertising clause) or from OpenSSL's EVP interface. Deck16
 * wants neither: this header gives unshield the six EVP calls it uses and
 * maps them to functions written in Rust (crates/archive-sys/src/md5_shim.rs,
 * using the md-5 crate).
 *
 * The functions have their own names, so a program that also links the real
 * OpenSSL does not end up with two definitions of EVP_DigestUpdate.
 */

#ifndef DECK16_OPENSSL_EVP_SHIM_H
#define DECK16_OPENSSL_EVP_SHIM_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct deck16_md5_ctx EVP_MD_CTX;
typedef struct deck16_md5_algorithm EVP_MD;

EVP_MD_CTX *deck16_md5_ctx_new(void);
void deck16_md5_ctx_free(EVP_MD_CTX *ctx);
int deck16_md5_digest_init(EVP_MD_CTX *ctx, const EVP_MD *algorithm, void *engine);
int deck16_md5_digest_update(EVP_MD_CTX *ctx, const void *data, size_t count);
int deck16_md5_digest_final(EVP_MD_CTX *ctx, unsigned char *digest, unsigned int *size);

#define EVP_MD_CTX_new deck16_md5_ctx_new
#define EVP_MD_CTX_init(ctx) ((void)(ctx))
#define EVP_MD_CTX_free deck16_md5_ctx_free
#define EVP_md5() ((const EVP_MD *)0)
#define EVP_DigestInit_ex deck16_md5_digest_init
#define EVP_DigestUpdate deck16_md5_digest_update
#define EVP_DigestFinal_ex deck16_md5_digest_final

#ifdef __cplusplus
}
#endif

#endif
