<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Deck16

A launcher for the classic Unreal games that the [OldUnreal](https://www.oldunreal.com)
community keeps alive: it installs the game, applies the community patch and
starts it, on macOS, Windows and Linux.

**Status: early development.** What works today:

* The server browser for Unreal, Unreal Tournament and UT2004: who plays where,
  ping, favourites, joining and watching (list by [333networks](https://333networks.com/)).
* Finding and starting games that are installed already.
* Installing Unreal Tournament on macOS, from the original disc and the patch.

> On Windows and Linux not yet tested on real machines.

Deck16 is not affiliated with Epic Games or OldUnreal. Unreal and Unreal
Tournament are trademarks of Epic Games, Inc.

## What is here

| Path | What it is |
| --- | --- |
| `crates/core` | The core library: signed catalog, games per machine, settings, log, data directories, unpacking. No user interface. |
| `crates/cli` | `deck16-cli`, the core on the command line. Used for testing on every system. |
| `crates/app` | The app window (Tauri): a thin layer between the core and the interface. |
| `ui/` | The interface inside the window: TypeScript, styles and the texts in six languages. |
| `crates/sign` | `deck16-sign`, the maintainer's tool that signs catalogs. Not shipped. |
| `crates/archive-sys` | Builds libarchive and unshield from source and links them statically. |
| `catalog/` | The game catalog (`catalog.json`), its JSON schema and every signed release (`signed/`). |
| `testdata/` | Artificial test archives and the script that makes them. No game data. |
| `third_party/` | libarchive and unshield as git submodules, pinned to release tags. |
| `licenses/` | Generated list of all bundled software with license texts. |
| `docs/` | Architecture and the signing procedure. |

## Building

You need Rust (the version in `rust-toolchain.toml` is picked up
automatically by rustup), CMake and a C compiler.

```bash
git clone --recurse-submodules <repository url>
cd deck16
cargo test --workspace
cargo run -p deck16-cli -- version
```

If you cloned without `--recurse-submodules`:

```bash
git submodule update --init --recursive
```

The app window also needs Node.js 22 or newer:

```bash
(cd ui && npm ci)

# The interface alone in a browser, with recorded data
(cd ui && npm run preview-browser)

# The app, rebuilt while you edit
(cd crates/app && ../../ui/node_modules/.bin/tauri dev)

# A disk image for macOS (Apple and Intel processors)
scripts/build-dmg.sh
```

Deck16 comes without box art, logos or backgrounds, because they belong to
others. The interface is complete without them. See "Artwork" in
`docs/architecture.md`.

## Trying it

```bash
# Check the example catalog (signed with the public test key; debug builds only)
cargo run -p deck16-cli -- catalog verify testdata/catalog/catalog.test-signed.json

# A release build refuses the test key
cargo run --release -p deck16-cli -- catalog verify testdata/catalog/catalog.test-signed.json

# The games as they stand for this machine, from the catalog built into the tool
cargo run -p deck16-cli -- games

# The same for a test catalog with three games, judged for another machine
cargo run -p deck16-cli -- --built-in-catalog testdata/catalog/catalog.multi.test-signed.json games --os linux --arch arm64

# The games found on this computer, and who is playing Unreal Tournament online
cargo run -p deck16-cli -- installed
cargo run -p deck16-cli -- servers list ut99

# What installing Unreal Tournament would fetch (leave out --plan to do it)
cargo run -p deck16-cli -- install ut99 --plan

# A report of the app's state (changes nothing)
cargo run -p deck16-cli -- diagnostics

# Unpack the artificial test disc image
cargo run -p deck16-cli -- extract testdata/archives/deck16-test.iso /tmp/deck16-iso-test

# All acceptance checks of this build step, with the real binaries
scripts/acceptance.sh
```

## Principles

* **No telemetry.** Deck16 contacts only the servers it downloads from, and,
  while the server browser is open, the master servers it names there and the game servers shown.
* **Nothing is trusted unsigned.** The catalog that tells Deck16 what to
  download is signed; a tampered, outdated or too-new catalog is refused.
  See `docs/signing.md`.
* **Nothing is overwritten.** Deck16 installs a game only where there is none,
  and leaves existing installations as they are.
* **The core knows nothing about the interface.** See `docs/architecture.md`.
* **No game data in this repository.** Games are downloaded from their
  official sources after the user has accepted the rights holder's terms.

## License

Deck16 is free software under the GNU General Public License, version 3
(`LICENSE`). The software it bundles is listed with its licenses in
`licenses/THIRD-PARTY.txt` (command line tool) and
`licenses/THIRD-PARTY-APP.txt` (app), which `cargo xtask licenses` regenerates.
Every source file names the license in its first lines
(`SPDX-License-Identifier: GPL-3.0-only`); `cargo xtask headers --check`
makes sure of it.
