<!-- SPDX-License-Identifier: GPL-3.0-only -->

# The Deck16 catalog

`catalog.json` is everything Deck16 knows about the games: which versions
exist, where to download them, how to check them, where they live on each
system, which languages and defaults they have. It is data, not code, so a new
patch release needs a new catalog and no new app.

The catalog is published as a signed envelope (see `docs/signing.md`).
`catalog.json` is the unsigned source. `signed/` holds every catalog a
production key has signed, named after its sequence number; the newest one
is built into the app. A test keeps the two together: changing `catalog.json`
without raising `sequence` fails once that number is signed.

## Format

`schema/catalog.schema.json` is the formal description (JSON Schema, draft
2020-12) and is strict: a misspelled field is an error. A test checks
`catalog.json` against it, and a second set of rules that a schema cannot
express is in `crates/core/src/catalog/validate.rs` (ids that must exist,
only https, no path tricks, every supported system complete).

| Field | Meaning |
| --- | --- |
| `schema_version` | Layout version. An app refuses a higher one than it knows. |
| `sequence` | Counts up with every release. An app never goes back to a lower one. |
| `published` | Date of the release, for display. |
| `min_app_version` | The oldest app that may use this catalog ("needs at least version X"). |
| `games[].platforms` | Per system: available or not, with a reason key if not. The app knows `windows-only`; any other key is shown as "not offered for this system". |
| `games[].recommended_version` | The version installed by default. Chosen by us after testing, never "the latest". |
| `games[].versions[].tested_on` | The systems on which we started this version ourselves. |
| `games[].versions[].builds[]` | One download per system and processor, with size and SHA-256. |
| `games[].data[]` | Game data (disc images, add-ons) with size, SHA-256 and download sources. |
| `games[].install` | Per system: where the game and its settings live. |
| `games[].defaults` | Per system: renderer, language and screen mode on first start. |
| `games[].versions[].builds[].launch_args` | Arguments the game is started with. Passed one by one, never through a shell; no control characters, at most 32 of at most 256 characters. |
| `games[].data[].sources` | Where the file may be fetched from. Empty if there is no place we are allowed to use: the user then brings an own copy, which Deck16 recognizes by its checksum. |
| `games[].data[].installer` | `installshield` if the game is inside cabinets on the disc. Missing if the files lie openly on it. |
| `games[].data[].folders` | Which folders of the package are installed, and under which name in the data directory. Missing: `Maps`, `Music`, `Sounds`, `Textures`. |
| `games[].data[].exclude` | Files of a data package that are not installed. Relative patterns with forward slashes and no `..`; `*` and `?` stand for parts of one name. |
| `games[].languages` | The game's own code for each language (`det`) and the standard tag (`de`). `verified` means we checked it in the game. |
| `games[].graphics_presets` | Settings bundles by id, with the systems they were tested on. |
| `games[].images` | Artwork per role, with hash and origin. Empty until the rights are clear. |

Path templates may use `{home}`, `{xdg_data_home}`, `{local_app_data}`,
`{install_dir}` and `{data_dir}`.

### Names

The catalog carries no wording for the interface. Languages are identified by
a standard tag and graphics presets by an id; the interface names and
translates them itself. The `name` fields that remain (game, edition,
maintainer, version, data package, terms) are proper names of products and
documents, the same in every language, and are shown as they are.

### Compatibility

* An app ignores fields it does not know, so fields can be added freely.
* An app skips builds for a system it does not know.
* Anything an older app would misunderstand (for example a new archive
  format) needs a higher `min_app_version`, so that older apps refuse the
  catalog cleanly instead of doing something wrong.

## What is verified in the current catalog, and what is not

Checked against the real files in December 2026:

* **Patch downloads (469e and 469f-rc7, all systems):** names, sizes and
  SHA-256 are the ones GitHub publishes for the OldUnreal releases. The macOS
  disk images and the Linux archives were additionally downloaded and hashed.
* **macOS:** both disk images were opened; app name, executable paths, the
  signing team (`PXDZ44MGX8`) and the bundle identifier were read from the
  real app, and its signature verifies.
* **Windows and Linux executable paths:** read from the file listings of the
  real archives. Not started.
* **Game disc image:** size and SHA-256 are the ones OldUnreal's own installer
  script checks; the archive.org address answers with exactly that size. The
  image itself was not downloaded yet.
* **Defaults** (renderer, language, fullscreen): read from the `Default.ini`
  of each system's patch.

* **Unreal Gold and UT2004, patches (227k_15 and 3374-rc3, all systems):**
  downloaded and hashed; names, sizes and SHA-256 are the ones GitHub
  publishes. The macOS apps' paths, bundle identifiers, signatures and oldest
  system versions were read from the real apps, the executable paths of the
  other systems from the real archives. Neither patch has a final release, so
  both games are marked `testing`.
* **Unreal Gold, disc image:** from archive.org, which Epic Games allowed in
  2024. Size and SHA-256 are the ones OldUnreal's own installers check, and
  so are the files left out because the patch brings newer ones.
* **UT2004, disc image:** from OldUnreal's own servers, the same two that
  OldUnreal's installers use. Never from archive.org: the permission of Epic
  Games went to OldUnreal alone. **Before a catalog with these addresses is
  published, OldUnreal has to agree** that Deck16 loads from there. Without
  sources, the app asks for the user's own copy instead. Size and SHA-256 are
  the ones of OldUnreal's installers; the image was unpacked and its folders
  read from it.

Not verified yet, to be confirmed when the installer is built and tested on
real machines:

* Windows: where the game is installed and where it keeps its settings.
* Linux: the settings directory (`~/.utpg`) and the install location. For
  Unreal it is not even known whether the game uses a directory of its own.
* Languages other than `int` (present as files in the macOS patch, not yet
  started in the game).
* Graphics presets: ids only, no settings and no tested systems yet.
* Bonus Pack 4 has a checksum but no download source yet.
* `tested_on` names macOS only: there Deck16 installed UT99 469e, Unreal
  227k_15 and UT2004 3374-rc3 into an empty home directory and each game
  started. Windows and Linux are still to come.
