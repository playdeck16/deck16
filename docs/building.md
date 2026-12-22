<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Building it yourself

You need a Mac, [Rust](https://rustup.rs) through rustup, CMake, a C compiler (Xcode's
command line tools have one) and Node.js 22 or newer. `brew install mingw-w64` is
optional and brings the small helpers for the Windows games.

```bash
git clone --recurse-submodules https://github.com/playdeck16/deck16.git
cd deck16
(cd ui && npm ci)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
scripts/build-dmg.sh
```

The finished disk image is in `target/dmg`.

The box art, logos, manuals and game pictures belong to their owners and are not
covered by the GPL.

Want to change something? [CONTRIBUTING.md](../CONTRIBUTING.md) has the tour, and
[architecture.md](architecture.md) the whole story.
