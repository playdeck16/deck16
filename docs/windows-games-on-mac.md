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
- Not tried yet: a real Unreal II or UT2003 disc with its copy protection.
  The last patches of both games removed the check of the disc.
