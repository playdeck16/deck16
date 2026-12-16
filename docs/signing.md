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
| Production key **A** | Signs every catalog | The maintainer's Mac, in the login Keychain, behind a macOS dialog on every single use. One encrypted backup on a stick. | every build |
| Production key **B** | Reserve, for the day A is lost or must be replaced | Only encrypted and never on the Mac: a file on a stick and a printed page. It has never been in a Keychain or unencrypted on a disk. | every build |
| Test key | Signs test data | In this repository (`testdata/keys/`), public on purpose | debug builds only |

A catalog normally carries one signature, by key A. The app accepts a catalog
signed by A or by B.

The production keys in use:

| Name | Key id | Created |
| --- | --- | --- |
| `catalog-2026-a` (A) | `4d51001c050b0491` | 2026-12-16 |
| `catalog-2026-b` (B) | `027a8c2e5be1da39` | 2026-12-16 |

The two keys were created by the maintainer in person, following "Creating
the keys" below, with one stick and a printed page for key B. A build whose
`PRODUCTION_CATALOG_KEYS` is empty trusts no key and refuses every catalog.
(Keys from two earlier attempts on the same day were discarded and never
used: one pair had been generated without the maintainer present, and one
key A had been put on its own trusted list by a click on "Always Allow".)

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
* In that macOS dialog choose **Allow**, never **Always Allow**. (Typing the
  password and pressing the Return key chooses Allow.) "Always Allow" puts
  the program on the key's trusted list. `deck16-sign` does not use a key in
  that state: `sign`, `backup` and `public` check the list before the dialog
  and again after it, and stop with an error without signing or writing
  anything. What to do then is under "If Always Allow was chosen" below.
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

Needed: about fifteen minutes, one USB stick, a printer you control (not a
cloud print service), and a passphrase. The passphrase goes on paper or into
a password manager, never onto the stick. Below, the stick is mounted as
`/Volumes/STICK`; the files go into a folder of their own.

How good the passphrase has to be depends on the stick. A stick that is used
for nothing else and stays in a drawer is hard to get at. A stick that also
carries other files, travels and gets plugged into other computers can be
lost or copied at any time, and then the passphrase is the only thing between
the finder and both keys. For the second kind: six words drawn at random (dice and a word list, or a generator),
not words someone thought of, and never a passphrase that has been on a
screen, in a chat or in a screenshot. The tool only enforces 12 characters;
it cannot tell a good passphrase from a bad one.

Key B exists in two places afterwards, both encrypted: on the stick and on a
printed page (step 10). The page is not optional: without it a single failed
stick would take key B along. A second stick kept elsewhere does the same job
as the page and may be used instead or in addition.

One passphrase protects both files. That is a deliberate simplification: the
two files lie on the same stick anyway, and what keeps key B apart from key A
is that B is never on the Mac, not a second passphrase. Whoever has the stick
(or the page) *and* the passphrase has the keys, so the three are kept in
three places. The simplification has a price:

* If the passphrase is lost, both backups are lost with it. Key A lives on
  in the Keychain; key B is gone and has to be replaced.
* Whoever restores key A on a new Mac types, on that Mac, the passphrase
  that also opens key B.

To give a file a passphrase of its own, or a better one, see "Changing the
passphrase" below.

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

4. Create key B directly on the stick. It asks for the passphrase (twice).
   The private key goes from memory straight into the encrypted file; it is
   never in the Keychain and never unencrypted on a disk. That, and nothing
   more, is what "offline" means in the tool's command names
   (`keygen-offline`, `--offline-key`): the key is not on the Mac. It says
   nothing about where the stick is or who can reach it.

   ```bash
   mkdir -p /Volumes/STICK/Deck16-Keys
   ```

   ```bash
   $S keygen-offline --name catalog-2026-b --out /Volumes/STICK/Deck16-Keys/deck16-key-b.backup
   ```

5. Back up key A onto the same stick. macOS shows its dialog: enter the login
   password and press Return, which chooses **Allow** (not "Always Allow").
   Then the passphrase, twice. If "Always Allow" was chosen after all, the
   tool says so and writes no backup: this key has not been used for
   anything yet, so delete it (step 2) and start again at step 3.

   ```bash
   $S backup --name catalog-2026-a --out /Volumes/STICK/Deck16-Keys/deck16-key-a.backup
   ```

6. Prove that both files can be read and hold the right keys. Each command
   asks for the passphrase and changes nothing.

   ```bash
   $S check-backup --in /Volumes/STICK/Deck16-Keys/deck16-key-a.backup
   ```

   ```bash
   $S check-backup --in /Volumes/STICK/Deck16-Keys/deck16-key-b.backup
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
   command shows the macOS dialog (Allow), the second asks for the
   passphrase.

   ```bash
   $S sign --first --key catalog-2026-a --in catalog/catalog.json --out catalog/signed/catalog-0001.signed.json
   ```

   ```bash
   $S sign --first --offline-key /Volumes/STICK/Deck16-Keys/deck16-key-b.backup --in catalog/catalog.json --out local/catalog.signed-b.json
   ```

   ```bash
   target/release/deck16-cli catalog verify catalog/signed/catalog-0001.signed.json
   ```

   ```bash
   target/release/deck16-cli catalog verify local/catalog.signed-b.json
   ```

   Both must print "Catalog accepted." and name the key. The file signed by
   key A is kept and committed: it is catalog number 1 from now on (see
   "Every catalog release"), and `scripts/acceptance.sh` checks that a
   release build accepts it. The file signed by key B was only the proof
   that B works; delete it (`local/` is ignored by git).

10. Make the paper copy of key B. The script turns the encrypted file into
    one page with a QR code and, as a last resort, the same content as text
    to type in. It reads the code back from its picture to make sure it
    matches the file, and writes the page onto the stick, not onto the Mac.
    Open the page in a browser, print it on a printer you control (no cloud
    print service: the page would pass through somebody else's server),
    close it.

    ```bash
    scripts/paper-backup.sh /Volumes/STICK/Deck16-Keys/deck16-key-b.backup /Volumes/STICK/Deck16-Keys/Papier-Sicherung-Schluessel-B.html "Key B (catalog-2026-b)"
    ```

    Then prove that the *paper* can be read, which the script cannot know:
    take a photo of the printed page, bring it to the Mac, and let
    `paper-restore.sh` turn it back into a file and compare it with the one
    on the stick. This needs no passphrase.

    ```bash
    scripts/paper-restore.sh --photo <the photo> /Volumes/STICK/Deck16-Keys/from-paper.backup /Volumes/STICK/Deck16-Keys/deck16-key-b.backup
    ```

    It must end with a line starting with `SAME`. Afterwards delete
    `from-paper.backup` and the photo. The photo is a copy of the encrypted
    key: a phone that uploads its photos puts it into that cloud, so use a
    camera that does not, or delete it there as well.

11. Eject the stick. Keep the stick, the printed page and the passphrase in
    three different places.

What remains on the Mac afterwards: key A in the Keychain, readable only
through the macOS dialog. Nothing of key B. `restore` refuses the file of key
B, so B cannot end up in a Keychain by accident either.

What survives what:

| Lost | Still there | Then |
| --- | --- | --- |
| The Mac | A and B on the stick | `restore` A on the new Mac |
| The stick | A in the Keychain, B on the page | Make a new stick: `backup` A again, turn the page back into a file |
| The page | A and B on the stick | Print it again (step 10) |
| The passphrase | A in the Keychain | B is gone. Create a new key B and ship an app version that trusts it |

The backup format (`deck16-key-backup-v1`) is scrypt (N = 2^17, r = 8, p = 1)
and XChaCha20-Poly1305, described in `crates/sign/src/backup.rs`, so it can be
decrypted without this program if necessary.

### Every catalog release

Every catalog that key A or B has signed is kept in `catalog/signed/`, named
after its sequence number, whether it was published or not. A signed catalog
is public by nature, and the next one has to build on it.

Sequence number 1 is taken: `catalog/signed/catalog-0001.signed.json` was
signed with key A during the dress rehearsal on 2026-12-16. It was never
published, but it is valid, so **the first published catalog is number 2**.
Signing another number 1 would create two different valid catalogs with the
same number. A test (`signed_catalogs_form_one_history`) holds this together:
it fails when `catalog/catalog.json` is changed without raising `sequence`.

1. Edit `catalog/catalog.json`. Raise `sequence` by one and set `published`.
2. Sign with key A. macOS asks; choose **Allow**. `NNNN` is the new sequence
   number with leading zeros.

   ```bash
   $S sign --key catalog-2026-a --previous <the newest file in catalog/signed/> --in catalog/catalog.json --out catalog/signed/catalog-NNNN.signed.json
   ```

   `--previous` is required: the tool refuses to sign a catalog whose
   sequence number is not higher than the one before, because apps would
   reject it. (`--first` exists for a sequence number 1 and is of no use any
   more.) The tool also refuses a catalog that breaks a consistency rule.
3. Check with a release build, exactly as users' apps will:

   ```bash
   target/release/deck16-cli catalog verify catalog/signed/catalog-NNNN.signed.json
   ```

4. Commit the signed file together with the catalog, then publish it.

### If Always Allow was chosen

The tool then refuses to use the key (see the rules above). Nothing was
signed or written. Take the program off the key's list again:

1. Open the app "Keychain Access" (German: "Schlüsselbundverwaltung"),
   keychain "login", and find the item
   `Deck16 catalog signing key catalog-2026-a`.
2. Open it, go to "Access Control", remove every program from the list and
   save. macOS asks for the login password.
3. Check, without a dialog:

   ```bash
   $S access --name catalog-2026-a
   ```

While a program was on the list, anything running under the maintainer's
account could have started that exact program to export the key. If that
cannot be ruled out, treat key A as stolen.

### Changing the passphrase

`change-passphrase` writes the keys of a backup into a new file under a new
passphrase. The private keys exist only in memory while it runs; the old file
is not touched.

```bash
$S change-passphrase --in /Volumes/STICK/Deck16-Keys/deck16-key-b.backup --out /Volumes/STICK/Deck16-Keys/deck16-key-b.new.backup
```

```bash
$S check-backup --in /Volumes/STICK/Deck16-Keys/deck16-key-b.new.backup
```

Then delete the old file, give the new one the old name, and for key B print
a new page (step 10 above) and destroy the old page.

What this does not do: every copy of the old file still opens with the old
passphrase. That includes the old printed page, and the old file on the
stick even after it was deleted, because deleting does not wipe. If the old
passphrase may be known to someone who could also have got a copy of the old
file, changing the passphrase is not enough: replace the key.

### If key A is lost or stolen

1. Fetch the stick (if it is gone, turn the printed page back into a file,
   as the page describes). Sign the next catalog with key B:

   ```bash
   $S sign --offline-key /Volumes/STICK/Deck16-Keys/deck16-key-b.backup --previous <the newest file in catalog/signed/> --in catalog/catalog.json --out catalog/signed/catalog-NNNN.signed.json
   ```

2. If A was only lost and its backup exists, put it back with
   `$S restore --in /Volumes/STICK/Deck16-Keys/deck16-key-a.backup` and carry on.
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
