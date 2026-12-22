<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Games for Windows on a Mac

Unreal II, its multiplayer part XMP and Unreal Tournament 2003 exist only
for Windows. On a Mac Deck16 runs them with Wine. This is experimental and
the interface says so.

## Rules

- Wine is never part of the app. It is fetched when a game needs it, from the
  project's own release page, with a fixed size and SHA-256 in
  `crates/core/src/wine.rs`. A new version is a change to that file.
- Everything lies in the folder of Deck16: `windows/wine-<version>` for the
  program, `windows/<game>` for the Windows folder of one game. Games do not
  share a Windows folder, so one cannot break another.
- The user's home folder is not shown to the games: Wine gets a home of its
  own inside the Windows folder.
- Nothing of the user's is touched: other Wine folders, CrossOver bottles and
  Steam stay as they are and are not read.
- The games come from the user's own discs or copy, see
  `crates/core/src/install/own.rs`. Deck16 offers no download for them.

## How a game gets there

1. The user drops their copy, as discs, as a setup or complete, in whatever
   archive. `crates/core/src/dropped.rs` says what it is.
2. Wine is fetched and checked, and the Windows folder is made (once, about
   a minute).
3. A complete game is put into `drive_c/Games/<game>`. Discs are unpacked
   into one folder and their setup is started in Wine; the user clicks
   through it, and Deck16 finds the game afterwards wherever the setup put
   it on drive C.
4. The game starts like every other one: same question for fullscreen or
   window, same way back with Shift+Escape.

## What is known

- Tried with the Windows version of UT2004 (same engine generation): the
  picture is right, fullscreen has no border, and the speed is far above
  what the games need.
- Sharpness: Wine's "RetinaMode" is on for games and off for setups, whose
  windows would be tiny otherwise. It only exists as one value for a whole
  Windows folder, which is one more reason for one folder per game.
- Not tried yet: a real Unreal II disc with its copy protection. Its last
  patch removed the check of the disc.

## Unreal Tournament 2003: the patch, and what Deck16 never uses

The discs of UT2003 install the game of 2002, whose program looks for its
disc. Epic's own last patch, 2225 of April 2003, does not ("No CD check!" in
its list of changes). `crates/core/src/patch.rs` fetches it from the Unreal
Archive (size and SHA-256 are fixed), unpacks it without running anything
and lays it over the game before the first start: its files, the lines its
`Manifest.ini` sets in the settings, and the program last. The program from
the disc stays beside it as `UT2003_backup.exe`. A patch the user already
has is recognised in a dropped folder like every file Deck16 fetches.

Discs and archives that went from hand to hand often carry a folder `Crack`
along. Deck16 never unpacks, installs or starts anything from a folder
called `Crack`, `NoCD` or the like (`install::own::is_crack`), and a program
lying beside the images is not put into the game either. In the list of what
was dropped such files are shown with a note saying so.

Images rebuilt by a program to add such a folder often have a faulty
description of their volume, and libarchive does not take them for images
at all. `crates/core/src/extract/iso.rs` reads those itself.
