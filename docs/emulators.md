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
| Unreal Tournament 3 | Xbox 360 | Xenia | playable, parts of the picture missing; on macOS only the young XeniOS, untested |

## Rules

These have proved themselves in practice.

1. **Nothing is bundled.** An emulator is fetched from its own project the
   first time it is needed, checked against its SHA-256 and set up without a
   question. For the user it is simply part of Deck16.
2. **A program of its own.** Deck16 starts it as a separate process and links
   none of its code, so each keeps its licence. Name, licence and home page
   are shown in the app.
3. **System files are never supplied or linked.** Deck16 finds them among what
   the user points to, checks them and says what is missing. The exceptions
   are the ones their makers give away: the empty hard disk of the xemu
   project and the PlayStation 3 system software on Sony's own server.
4. **What is in a file counts, not its name.** Only the Xbox BIOS needs its
   name as well, because many files have the same size.
5. **Data instead of code.** Versions, addresses, arguments and settings of an
   emulator belong into `emulators.json`. A new one should need no new code.
6. **Fullscreen and leaving are a module of their own,** with a profile for
   each emulator: how it goes to fullscreen, which questions it asks before
   the game, how it is closed, and how long it may take to write its saves.
   It is never killed while it still writes.
7. **Apart from the user's own emulators.** Settings, saves and memory cards
   of Deck16 are in its own folder.

Known: Flycast 2.7 sometimes falls over when it gets the game
on its command line. If Deck16 sees that too, it starts the program first and
hands over the game once the window is there. The rules of ES-DE for Windows and Linux are the model
for the rest. They are read, not copied, until their licence is noted here.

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
| RPCS3 (later) | to be tried | `--no-gui <game>` | `--installfw PS3UPDAT.PUP`, from Sony |
| Flycast | to be tried | `-config window:fullscreen=yes <game>` | none, it has a replacement |

An image of a complete Xbox disc has a film part in front that xemu cannot
read; `recognise.rs` says where the game begins. PCSX2 for macOS is an Intel
program and needs Rosetta.

## Order

1. xemu: three titles that exist nowhere else in this form, on all systems
2. PCSX2 and Flycast
3. RPCS3 and Xenia (XeniOS on macOS)

Each step is done when the game has been started from Deck16 and played on
every system that the interface then shows as working.
