# Catalog signing

The catalog tells Deck16 what to download and where to put it. Whoever can
change the catalog can make Deck16 install anything. It is therefore signed,
and an app accepts only catalogs signed with a key compiled into it.

## The signed file

A published catalog is a small JSON envelope (`deck16-signed-v1`):

```json
{
  "format": "deck16-signed-v1",
  "content_type": "catalog",
  "payload": "<the catalog JSON, base64>",
  "signatures": [
    { "key_id": "…", "algorithm": "ed25519", "signature": "<base64>" }
  ]
}
```

* The signature covers `format`, `content_type` and the exact payload bytes
  (joined with NUL bytes), so a signature for one kind of document cannot be
  reused for another and nothing is re-encoded before checking.
* `key_id` is the first 8 bytes of the SHA-256 of the public key, in hex. It
  only selects the key; trust comes from the key being compiled into the app.
* One valid signature from a trusted key is enough. A signature from a trusted
  key that does **not** match is always fatal. Signatures from unknown keys
  are ignored, which is what makes key rotation possible.

## What the app checks, in this order

1. Size limit and envelope layout.
2. Signature by a trusted key. Nothing in the catalog is believed before this.
3. `schema_version` and `min_app_version`: a catalog that is too new for this
   app is refused with "update Deck16".
4. `sequence`: the app remembers the highest sequence number it has accepted
   (`catalog-state.json` in the data directory) and refuses anything lower.
   An attacker cannot replay an old, correctly signed catalog.
5. Full parse and consistency rules (hashes well-formed, only https, no path
   tricks, every supported system complete).

Each rejection has a stable code: `bad-signature`, `untrusted-signature`,
`test-key-rejected`, `rollback`, `schema-too-new`, `schema-too-old`,
`app-too-old`, `invalid-content`, `malformed-envelope`, `malformed-catalog`,
`wrong-content-type`, `unsupported-envelope`, `too-large`.

## Keys

There are two production keys. Every catalog is signed with both; the app
accepts either. If one key is lost or stolen, a new app version can drop it
while catalogs keep verifying with the other one.

| | Where the private half lives | Trusted by |
| --- | --- | --- |
| Production key A and B | Only on the maintainer's Mac in the login Keychain, plus one encrypted offline backup | every build |
| Test key | In this repository (`testdata/keys/`), public on purpose | debug builds only |

The production keys in use:

| Name | Key id | Created |
| --- | --- | --- |
| `catalog-2026-a` | `3f147e1cea147c63` | 2026-12-16 |
| `catalog-2026-b` | `9f6a63714fe81e03` | 2026-12-16 |

Rules that are not negotiable:

* Production private keys are **never** in the repository, in CI, in an
  environment variable, in a chat or in a log. CI cannot sign a catalog and
  does not need to.
* The test key is worthless by design. Release builds are compiled without it
  (`debug-assertions = false` in `Cargo.toml` is part of this) and answer a
  test-signed catalog with `test-key-rejected`. CI checks that on every run.
* Signing is a manual step by the maintainer. macOS asks for permission
  whenever `deck16-sign` reads a key.

## Procedure

All commands run on the maintainer's Mac, in the repository.

### Once: create the two keys

(Done for the two keys listed above. The steps are kept here for the day a
key has to be replaced.)

```bash
cargo run --release -p deck16-sign -- keygen --name catalog-2026-a
```

```bash
cargo run --release -p deck16-sign -- keygen --name catalog-2026-b
```

Each command stores the private key in the Keychain (service
"Deck16 catalog signing key") and prints only the public half as a Rust
snippet. Paste both snippets into `PRODUCTION_CATALOG_KEYS` in
`crates/core/src/catalog/keys.rs` and commit that. Public keys are not secret.

### Once: offline backup

```bash
cargo run --release -p deck16-sign -- backup --name catalog-2026-a --name catalog-2026-b --out ~/deck16-keys.backup
```

The tool asks for a passphrase (at least 12 characters, typed twice, not
shown). Copy the file to a medium that stays offline (for example a USB stick
kept somewhere safe), then delete it from the Mac. Keep the passphrase
somewhere other than the stick. Check that the backup can be read:

```bash
cargo run --release -p deck16-sign -- check-backup --in /Volumes/STICK/deck16-keys.backup
```

The backup format (`deck16-key-backup-v1`) is scrypt (N = 2^17, r = 8, p = 1)
and XChaCha20-Poly1305, described in `crates/sign/src/backup.rs`, so it can be
decrypted without this program if necessary.

### Every catalog release

1. Edit `catalog/catalog.json`. Raise `sequence` by one and set `published`.
2. Sign:

   ```bash
   cargo run --release -p deck16-sign -- sign --in catalog/catalog.json --out catalog.signed.json --key catalog-2026-a --key catalog-2026-b --previous <the last published envelope>
   ```

   The tool refuses to sign a catalog that breaks a consistency rule or whose
   sequence number is not higher than the previous one.
3. Check with a release build, exactly as users' apps will:

   ```bash
   cargo run --release -p deck16-cli -- catalog verify catalog.signed.json
   ```

4. Publish `catalog.signed.json`.

### If a key is lost or stolen

Create a replacement key, ship an app version that trusts the remaining key
and the new one, and sign from then on with those two. Old apps keep working
because catalogs still carry a signature of the key that was not affected.

## Test data

`testdata/catalog/catalog.test-signed.json` is the example catalog signed with
the test key:

```bash
cargo run -p deck16-sign -- sign --test-key testdata/keys/TEST-ONLY-catalog-signing.key --in catalog/catalog.json --out testdata/catalog/catalog.test-signed.json
```

A test fails if this file no longer matches `catalog/catalog.json`.
