# The Deck16 catalog

`catalog.json` is everything Deck16 knows about the games: which versions
exist, where to download them, how to check them, where they live on each
system, which languages and defaults they have. It is data, not code, so a new
patch release needs a new catalog and no new app.

The catalog is published as a signed envelope (see `docs/signing.md`). The
file here is the unsigned source.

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
| `games[].platforms` | Per system: available or not, with a reason key if not. |
| `games[].recommended_version` | The version installed by default. Chosen by us after testing, never "the latest". |
| `games[].versions[].tested_on` | The systems on which we started this version ourselves. |
| `games[].versions[].builds[]` | One download per system and processor, with size and SHA-256. |
| `games[].data[]` | Game data (disc images, add-ons) with size, SHA-256 and download sources. |
| `games[].install` | Per system: where the game and its settings live. |
| `games[].defaults` | Per system: renderer, language and screen mode on first start. |
| `games[].languages` | Language codes the game has. `verified` means we checked it in the game. |
| `games[].graphics_presets` | Named settings bundles, with the systems they were tested on. |
| `games[].images` | Artwork per role, with hash and origin. Empty until the rights are clear. |

Path templates may use `{home}`, `{xdg_data_home}`, `{local_app_data}`,
`{install_dir}` and `{data_dir}`.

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

Not verified yet, to be confirmed when the installer is built and tested on
real machines:

* Windows: where the game is installed and where it keeps its settings.
* Linux: the settings directory (`~/.utpg`) and the install location.
* Languages other than `int` (present as files in the macOS patch, not yet
  started in the game).
* Graphics presets: names only, no settings and no tested systems yet.
* Bonus Pack 4 has a checksum but no download source yet.
* `tested_on` is empty everywhere on purpose: within Deck16 nothing has been
  installed and started yet.
