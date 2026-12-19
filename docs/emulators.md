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
| Unreal Tournament 3 | PlayStation 3 | RPCS3 | listed as playable, not online; started from Deck16 on an Apple Silicon Mac up to its title screen |
| Unreal Tournament 3 | Xbox 360 | Xenia | started from Deck16 on an Apple Silicon Mac with XeniOS: title screen after a minute, a match at 30 pictures a second; Xenia Canary on Windows and Linux written but not started yet |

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

Seen here: on macOS, Flycast 2.7 sometimes falls
over when it gets the game on its command line (`Verify Failed` in its log).
So there it is started first and gets the game with `open -a` a moment later.
The rules of ES-DE for Windows and Linux are the model
for the rest. They are read, not copied, until their licence is noted here.

## What it takes

1. **List.** `crates/core/src/emulator/emulators.json` has version, address,
   size and SHA-256 of each emulator for each system, from the project's own
   releases. It is built into Deck16, so it needs no signature of its own.
   *Done for xemu, PCSX2, Flycast, RPCS3 and Xenia.*
2. **Core, `emulator/set_up.rs`.** Fetches and unpacks an emulator into
   `emulators/` in Deck16's own folder, apart from a copy the user may have.
   Writes the few settings Deck16 decides and leaves the others alone. The
   places of the user's files are in `consoles.json`. *Done.*
3. **The user's files.** Chosen or dropped like the discs of UT2003. Deck16
   remembers where they are and does not copy, move or change them. It tells
   which game an image is and says plainly which system file is missing. It
   never offers games or system files itself. *Recognising is done
   (`emulator/recognise.rs`): Xbox, PlayStation 2 and Dreamcast discs, the
   folder of a PlayStation 3 game by its `PARAM.SFO`, and the system files of
   these consoles, by what is in them.*
4. **Starting.** `Shell::play` starts the emulator with the game. Waiting for
   its end, Shift+Escape and the question before leaving stay as they are, only
   that an emulator gets 20 seconds to write its saves. *Done.*
5. **Interface.** The page "More is coming soon" lists what a title still
   needs. As soon as everything is there, the title is on the start screen and
   its emulator is fetched. *Done for xemu, PCSX2, Flycast, RPCS3 and Xenia.*

## What each emulator needs

| Emulator | Settings of its own | Start | System files |
| --- | --- | --- | --- |
| xemu | `-config_path <file>` | `-full-screen -dvd_path <game>` | boot ROM and BIOS from the user; the empty hard disk comes from the xemu project |
| PCSX2 | `-datapath <folder>` | `-batch -nogui -fullscreen -- <game>` | BIOS from the user |
| RPCS3 | `HOME` on macOS, `XDG_*` on Linux, its own folder on Windows; `GuiConfigs/CurrentSettings.ini` | `--no-gui [--fullscreen] <EBOOT.BIN>` | system software 4.93 from Sony, put in place with `--headless --installfw` |
| Xenia | `HOME` on macOS (it keeps `.local/share/Xenia` there), `XDG_*` on Linux, `portable.txt` beside the program on Windows; `discord = false` in its settings | `--fullscreen=true\|false <game>` | none |
| Flycast | `HOME` on macOS, `XDG_*` on Linux, its own folder on Windows | `-config window:fullscreen=yes <game>` | none, it has a replacement |

xemu draws a bar of menus over the game whenever the mouse moves. Deck16
turns it off (`show_menubar = false` under `[display.ui]`), because F1 opens
xemu's menu with all settings anyway. The other emulators have no such bar
when started like this. Where one key opens the emulator's own menu during
the game, `menu_key` in `emulators.json` names it and the page of the game
says so: F1 for xemu, Esc for PCSX2, Tab for Flycast.

An image of a complete Xbox disc has a film part in front that xemu does not
know about. It need not be converted: xemu hands the name of the disc on to
QEMU, which accepts `json:{"driver":"raw","offset":…}` and then reads the
original from where the game begins, without writing to it. PCSX2 writes files
beside the BIOS, so it gets a link to it in Deck16's folder. xemu and PCSX2
also get a home folder of their own on macOS and Linux, because caches would
land among the files of the user's own copy otherwise.

Packed images (CHD, CDI) cannot be looked into, so there the name of the file
has to say which game it is.

Games and system files in archives (RAR, ZIP, 7Z, TAR, also in several parts
and archives in archives) are found by looking at the beginning of every file
in them, see `crates/core/src/dropped.rs`. No emulator reads from an archive,
so what the user chooses is unpacked into `emulators/games` in the folder of
Deck16. The user's archive stays as it is.

A game of the PlayStation 3 is a folder (`PS3_GAME` with `PARAM.SFO` and
`USRDIR/EBOOT.BIN`, usually with `PS3_DISC.SFB` beside it), so the whole folder
is one find, and from an archive the whole folder is unpacked. RPCS3 starts
the `EBOOT.BIN`.

Only RPCS3 can unpack the system software. With its window it asks first
whether it should; with `--headless --installfw` it asks nothing, writes
`dev_flash` in a few seconds and ends. Build 0.0.44-20772 falls over while
leaving, after everything is written, so Deck16 goes by what is there
(`dev_flash/vsh/etc/version.txt`) and not by how it ended. Sony offers the file only without
encryption. `web.rs` therefore knows this one host by name (`PLAIN_HOSTS`),
follows no redirect from it, and the file counts only with the size and the
SHA-256 in `emulators.json`. The first start of a game takes minutes, because
RPCS3 translates the game's program for the machine; it shows that itself.

On a Mac with a processor from Apple the builds from 0.0.44-20687 on may stop
a game within minutes with "Illegal instruction", as long as their cache for
the PlayStation's second processors is new
([RPCS3 20216](https://github.com/RPCS3/rpcs3/issues/20216), open on
2026-12-19). That build therefore stays at 20686 until this is settled there.

Xenia has no build of its own for macOS. There Deck16 takes XeniOS, a
project of its own for Apple Silicon, which comes as a disk image: it is
attached, the program copied out with `ditto`, and detached again. A build
can therefore name its own release (`version` in `emulators.json`). A disc
of the Xbox 360 has the same file system as one of the Xbox, behind a
different film part; which console it is for is told by the program on it
(`default.xex` or `default.xbe`), and which title by the number in that
program. Xenia finds the game on a complete image itself.

PCSX2 for macOS is an Intel
program and needs Rosetta.

## Order

1. xemu: three titles that exist nowhere else in this form, on all systems
2. PCSX2 and Flycast
3. RPCS3 (done on macOS; Windows and Linux are written but not started yet)
4. Xenia (done on macOS with XeniOS; Windows and Linux are written but not started yet)

Each step is done when the game has been started from Deck16 and played on
every system that the interface then shows as working.
