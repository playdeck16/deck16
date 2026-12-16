<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Console versions: the plan

Deck16 is meant to be the place for every Unreal title. Several exist only for
consoles. This is a work package of its own, planned now and not "some day".

The user brings their own disc images and, where a console needs it, its
system files. Deck16 sets up the emulator, checks what the user brought and
starts the game, in fullscreen or in a window like all others.

| Title | Console | Emulator | State on 16 December 2026 |
| --- | --- | --- | --- |
| Unreal Championship | Xbox | xemu | playable with faults (Windows report) |
| Unreal II | Xbox | xemu | starts, clear faults (Linux report) |
| Unreal Championship 2 | Xbox | xemu | playable with faults (Windows report) |
| Unreal Tournament | PlayStation 2 | PCSX2 | listed as playable |
| Unreal Tournament | Dreamcast | Flycast | no report found |
| Unreal Tournament 3 | PlayStation 3 | RPCS3 | listed as playable, not online |
| Unreal Tournament 3 | Xbox 360 | Xenia | playable, parts of the picture missing; no macOS |

## What it takes

1. **List.** `crates/core/src/emulator/emulators.json` has version, address,
   size and SHA-256 of each emulator for each system, from the project's own
   releases. It is built into Deck16, so it needs no signature of its own.
   *Done for xemu, PCSX2 and Flycast.*
2. **Core, `emulator` module.** Fetches and unpacks an emulator into Deck16's
   own folder, apart from a copy the user may have. Writes a settings file for
   the game. Knows the command line of each emulator.
3. **The user's files.** Chosen or dropped like the discs of UT2003. Deck16
   remembers where they are and does not copy, move or change them. It tells
   which game an image is and says plainly which system file is missing. It
   never offers games or system files itself. *Recognising is done
   (`emulator/recognise.rs`): Xbox, PlayStation 2 and Dreamcast discs, and the
   system files of these consoles, by what is in them.*
4. **Starting.** `play.rs` starts the emulator with the game. Waiting for its
   end, Shift+Escape and the question before leaving stay as they are.
5. **Interface.** A title moves from "More is coming soon" to the start
   screen as soon as it starts on the system in use.

## What each emulator needs

| Emulator | Settings of its own | Start | System files |
| --- | --- | --- | --- |
| xemu | `-config_path <file>` | `-full-screen -dvd_path <game>` | boot ROM and BIOS from the user; the empty hard disk comes from the xemu project |
| PCSX2 | `-datapath <folder>` | `-batch -nogui -fullscreen -- <game>` | BIOS from the user |
| Flycast | to be tried | `-config window:fullscreen=yes <game>` | none, it has a replacement |

An image of a complete Xbox disc has a film part in front that xemu cannot
read; `recognise.rs` says where the game begins. PCSX2 for macOS is an Intel
program and needs Rosetta.

## Order

1. xemu: three titles that exist nowhere else in this form, on all systems
2. PCSX2 and Flycast
3. RPCS3 and Xenia

Each step is done when the game has been started from Deck16 and played on
every system that the interface then shows as working.
