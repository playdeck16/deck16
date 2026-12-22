<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Contributing

Bug reports, translations, fixes and strange ideas are all welcome. If it's a big change,
open an issue first, so you don't build something for a week that I'm already
building.

## Reporting a bug

Tell me which game, which version (PC, PlayStation 2 and so on), your computer and its
system, and what happened instead of what should have happened. **Copy diagnostics** in
the settings gives you a report to paste. Have a quick look at it before you post it.

Please don't attach games, console system files or CD keys. I can't take them.

## What is where

| Path | What it is |
| --- | --- |
| `crates/core` | The core library: catalog, installing, starting, servers, mods, settings. Knows nothing about windows. |
| `crates/app` | The app window (Tauri), a thin layer between the core and the interface. |
| `ui/` | The interface: TypeScript, styles and the texts in six languages (`ui/src/i18n`). |
| `crates/cli` | `deck16-cli`, the core on the command line. |
| `crates/sign` | The tool that signs catalogs. Not shipped. |
| `crates/archive-sys` | Builds libarchive and unshield from source. |
| `catalog/` | The game catalog, its schema and every signed release. |
| `packaging/` | Small helpers for the Mac and for Wine, the disk image, the Windows installer. |
| `testdata/` | Artificial test archives. No game data. |
| `docs/` | What runs, installing, building, architecture, signing, emulators, Windows games on a Mac. |

One rule is worth knowing before you start: **the core decides what is true, the
interface decides how it looks.** [docs/architecture.md](docs/architecture.md) explains why.

## Working on it

[docs/building.md](docs/building.md) lists what you need. If you cloned without
the submodules, run `git submodule update --init --recursive`.

```bash
# The interface alone in a browser, with recorded data. The quickest way in.
(cd ui && npm ci && npm run preview-browser)

# The app, rebuilt while you edit
(cd crates/app && ../../ui/node_modules/.bin/tauri dev)

# The core on the command line
cargo run -p deck16-cli -- games
cargo run -p deck16-cli -- installed
cargo run -p deck16-cli -- servers list ut99

# What installing UT99 would fetch, without doing it
cargo run -p deck16-cli -- install ut99 --plan
```

## Before you send it

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
(cd ui && npm test && npm run check)
cargo xtask headers --check
```

If you changed dependencies, run `cargo xtask licenses` as well.

* A text goes into all six languages. A test complains if one is missing.
* Every source file names the license in its first lines (`SPDX-License-Identifier: GPL-3.0-only`).
* No game files, box art, logos or console system files.
* By sending a change you agree that it is published under the GPL-3.0.
