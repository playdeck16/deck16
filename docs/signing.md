<!-- SPDX-License-Identifier: GPL-3.0-only -->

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
   An attacker cannot replay an old, correctly signed catalog. Reading that
   record, checking and updating it is one function of the core
   (`catalog::accept_catalog`); no front end does the three steps itself.
5. Full parse and consistency rules (hashes well-formed, only https, no path
   tricks, every supported system complete).

Each rejection has a stable code: `bad-signature`, `untrusted-signature`,
`test-key-rejected`, `rollback`, `schema-too-new`, `schema-too-old`,
`app-too-old`, `invalid-content`, `malformed-envelope`, `malformed-catalog`,
`wrong-content-type`, `unsupported-envelope`, `too-large`.

## Keys

There are two production keys, and they have different jobs.

| | Job | Where the private half lives | Trusted by |
| --- | --- | --- | --- |
| Production key **A** | Signs every catalog | The maintainer's Mac, in the login Keychain, behind a macOS dialog on every single use. One encrypted backup on an offline medium. | every build |
| Production key **B** | Reserve, for the day A is lost or must be replaced | Only in an encrypted file on an offline medium. It has never been in a Keychain or unencrypted on a disk. | every build |
| Test key | Signs test data | In this repository (`testdata/keys/`), public on purpose | debug builds only |

A catalog normally carries one signature, by key A. The app accepts a catalog
signed by A or by B.

The production keys in use:

| Name | Key id | Created |
| --- | --- | --- |
| (none yet) | | |

The two keys are created by the maintainer in person, following "Creating the
keys" below. Until that has happened `PRODUCTION_CATALOG_KEYS` is empty, a
release build trusts no key and refuses every catalog, and no release is
published. (Two keys that were generated on 2026-12-16 without the maintainer
present were discarded for that reason; their public halves are no longer in
the code.)

Rules that are not negotiable:

* Production private keys are **never** in the repository, in CI, in an
  environment variable, in a chat or in a log. CI cannot sign a catalog and
  does not need to.
* Production keys are created, backed up and used only with the maintainer in
  front of the Mac. No script and no assistant does it alone.
* **No program reads key A silently, including `deck16-sign` itself.** The
  Keychain item is created with an access list that trusts no application, so
  macOS shows its password dialog on every use. `keygen` proves this before it
  reports success: it reads the access list back and it tries to read the new
  key with dialogs switched off, which macOS must refuse. If either check
  fails the key is deleted again.
* In that macOS dialog choose **Allow**, never **Always Allow**. "Always
  Allow" would put the program on the trusted list. `deck16-sign` notices
  this the next time it uses the key and says how to undo it;
  `deck16-sign access --name <key>` checks at any time, without a dialog.
* **Debug builds are never given to anyone.** A debug build trusts the test
  key, whose private half is public; whoever runs one accepts catalogs that
  anybody can sign. Only release builds are distributed.
* The test key is worthless by design. Release builds are compiled without it
  (`debug-assertions = false` in `Cargo.toml` is part of this) and answer a
  test-signed catalog with `test-key-rejected`. `scripts/acceptance.sh`
  checks both that answer and that the release binary does not contain the
  test key's bytes.

### What two keys do and do not give

* **Key A is lost** (Mac gone, Keychain damaged): restore A from its backup,
  or, if that is gone too, sign with B and ship an app version that trusts B
  and a new key. Existing apps keep working throughout, because they trust B.
* **Key A is stolen**: ship an app version without A as fast as possible and
  sign with B from then on. Apps that have updated are safe.
* **Not solved:** an app that has *not* updated still trusts the stolen key.
  Whoever holds it, and can also put a file where the app fetches its
  catalog, can sign a catalog with a higher sequence number, and that app
  will accept it. There is no way yet to revoke a key for apps already
  installed.

  **Open, to be decided before the first public release.** The proposal on
  the table: key B signs a *revocation statement* that names the revoked key
  and its successor; the app remembers it for good, the way it remembers the
  sequence number. Because an attacker in the delivery path could simply
  withhold that statement, the catalog additionally gets an *expiry date*
  after which an app no longer accepts it without a fresh one.

## Procedure

All commands run on the maintainer's Mac, in the repository, with the
maintainer present. `S` stands for the tool:

```bash
cargo build --release -p deck16-sign && S=target/release/deck16-sign
```

### Creating the keys

Needed: about fifteen minutes, **two** USB sticks that will afterwards stay
offline in two different places, and two different passphrases of at least
12 characters (five or six random words are a good choice). The second stick
is not optional: key B exists nowhere else, and a single stick that fails
would take it along. The passphrases go into a password manager or on paper,
never onto a stick. Below, the sticks are mounted as `/Volumes/STICK` and
`/Volumes/STICK2`.

1. Start from a clean checkout and build the tool (command above).

2. Remove keys from earlier attempts, if there are any. macOS may ask.

   ```bash
   $S delete --name catalog-2026-a --confirm catalog-2026-a
   ```

   ```bash
   $S delete --name catalog-2026-b --confirm catalog-2026-b
   ```

3. Create key A in the Keychain. No dialog appears; the tool prints the
   public half and confirms that no program can read the key silently.

   ```bash
   $S keygen --name catalog-2026-a
   ```

4. Create key B directly on the first stick. It asks for the first passphrase
   (twice). The private key goes from memory straight into the encrypted
   file; it is never in the Keychain and never unencrypted on a disk.

   ```bash
   $S keygen-offline --name catalog-2026-b --out /Volumes/STICK/deck16-key-b.backup
   ```

5. Back up key A onto the same stick, with the second passphrase. macOS shows its
   dialog: enter the login password and choose **Allow** (not "Always Allow").

   ```bash
   $S backup --name catalog-2026-a --out /Volumes/STICK/deck16-key-a.backup
   ```

6. Prove that both files can be read and hold the right keys. Each command
   asks for its passphrase and changes nothing.

   ```bash
   $S check-backup --in /Volumes/STICK/deck16-key-a.backup
   ```

   ```bash
   $S check-backup --in /Volumes/STICK/deck16-key-b.backup
   ```

7. Check that key A still asks every time (this shows no dialog):

   ```bash
   $S access --name catalog-2026-a
   ```

8. Paste the two `TrustedKey { ... }` blocks that steps 3 and 4 printed into
   `PRODUCTION_CATALOG_KEYS` in `crates/core/src/catalog/keys.rs`. In the
   same file, write the two key ids (also printed in steps 3 and 4) into
   `PINNED_PRODUCTION_KEY_IDS`, in the same order. The test
   `production_keys_are_the_pinned_ones` compares the two lists from then
   on, so that a later accidental change to a key fails a test. Add the key
   ids to the table above as well, run the test, and commit. Public keys are
   not secret.

   ```bash
   cargo test -p deck16-core production_keys
   ```

   Then rebuild the tools so that they know the keys:

   ```bash
   cargo build --release -p deck16-sign -p deck16-cli
   ```

9. Dress rehearsal. Sign the catalog once with each key and check both
   results with a release build, exactly as users' apps will. The first
   command shows the macOS dialog (Allow), the second asks for B's
   passphrase.

   ```bash
   $S sign --first --key catalog-2026-a --in catalog/catalog.json --out local/catalog.signed.json
   ```

   ```bash
   $S sign --first --offline-key /Volumes/STICK/deck16-key-b.backup --in catalog/catalog.json --out local/catalog.signed-b.json
   ```

   ```bash
   target/release/deck16-cli catalog verify local/catalog.signed.json
   ```

   ```bash
   target/release/deck16-cli catalog verify local/catalog.signed-b.json
   ```

   Both must print "Catalog accepted." and name the key. `local/` is ignored
   by git. Afterwards `scripts/acceptance.sh` includes the check "release
   build accepts the production-signed catalog".

10. Copy both files to the second stick and check the copies there. Each
    command asks for its passphrase.

    ```bash
    cp /Volumes/STICK/deck16-key-a.backup /Volumes/STICK/deck16-key-b.backup /Volumes/STICK2/
    ```

    ```bash
    $S check-backup --in /Volumes/STICK2/deck16-key-a.backup
    ```

    ```bash
    $S check-backup --in /Volumes/STICK2/deck16-key-b.backup
    ```

11. Eject both sticks and keep them in two different places.

What remains on the Mac afterwards: key A in the Keychain, readable only
through the macOS dialog. Nothing of key B. `restore` refuses the file of key
B, so B cannot end up in a Keychain by accident either.

The backup format (`deck16-key-backup-v1`) is scrypt (N = 2^17, r = 8, p = 1)
and XChaCha20-Poly1305, described in `crates/sign/src/backup.rs`, so it can be
decrypted without this program if necessary.

### Every catalog release

1. Edit `catalog/catalog.json`. Raise `sequence` by one and set `published`.
2. Sign with key A. macOS asks; choose **Allow**.

   ```bash
   $S sign --key catalog-2026-a --previous <the last published envelope> --in catalog/catalog.json --out local/catalog.signed.json
   ```

   `--previous` is required: the tool refuses to sign a catalog whose
   sequence number is not higher than the one published before, because apps
   would reject it. Only the very first catalog is signed with `--first`
   instead. The tool also refuses a catalog that breaks a consistency rule.
3. Check with a release build, exactly as users' apps will:

   ```bash
   target/release/deck16-cli catalog verify local/catalog.signed.json
   ```

4. Publish the signed file.

### If key A is lost or stolen

1. Fetch one of the sticks. Sign the next catalog with key B:

   ```bash
   $S sign --offline-key /Volumes/STICK/deck16-key-b.backup --previous <the last published envelope> --in catalog/catalog.json --out local/catalog.signed.json
   ```

2. If A was only lost and its backup exists, put it back with
   `$S restore --in /Volumes/STICK/deck16-key-a.backup` and carry on.
3. If A was stolen, or lost for good: delete it (`$S delete ...`), create a
   new key in the Keychain (`keygen`, then `backup`), and ship an app version
   whose key list is B and the new key. From the next key rotation on, the
   new key signs and B goes back to being the reserve.

See "What two keys do and do not give" for what this cannot fix.

## Test data

`testdata/catalog/catalog.test-signed.json` is the example catalog signed with
the test key:

```bash
cargo run -p deck16-sign -- sign --test-key testdata/keys/TEST-ONLY-catalog-signing.key --first --in catalog/catalog.json --out testdata/catalog/catalog.test-signed.json
```

A test fails if this file no longer matches `catalog/catalog.json`.
