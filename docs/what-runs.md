<!-- SPDX-License-Identifier: GPL-3.0-only -->

# What runs, and how well

Measured in real matches, on one MacBook Pro (M1 Pro, 16 GB), in December 2026.
Average frames per second. That screen stops at 120 Hz, so about 120 is as good as
it gets there. Your Mac will have its own opinion.

| Game | Version | Where it comes from | FPS |
| --- | --- | --- | --- |
| **Unreal Gold** | PC | one click | 75 ¹ |
| **Unreal Tournament** | PC | one click | 118 |
| | Dreamcast | your copy | 60 |
| | PlayStation 2 | your copy | full speed ² |
| **Unreal Championship** | PC port, built from your Xbox disc image | your copy | 60 |
| | Xbox | your copy | crashes while loading |
| **Unreal Tournament 2003** | PC | your copy | 120 |
| **Unreal II** | PC | your copy | 60 |
| | Xbox | your copy | 27 |
| **Unreal Tournament 2004** | PC | one click | 120 |
| **Unreal Championship 2** | PC port, built from your Xbox disc image | your copy | 59 |
| | Xbox | your copy | 36 in a duel, 11 on a big map |
| **Unreal Tournament 3** | PC | your copy | 120 |
| | PlayStation 3 | your copy | 58 |
| | Xbox 360 | your copy | 60 |
| **Unreal Tournament** (2014, "UT4") | Pre-Alpha | one click | 119 |

<sub>¹ On a 75 Hz screen, so also as good as it gets there. ² The European version draws 25 frames and shows them as 50 half frames. That is how it was on the console.</sub>

Old Windows games run through Wine, console games through emulators. Deck16 fetches
those when a game needs them and sets them up, so you never have to know what a
prefix is. Some consoles need their own system files. Those you have to bring
yourself, and Deck16 tells you which ones are missing.

**The small print, because there always is some:**

* It's early. Version 0.1, and I'm still testing.
* The Windows games only reach the speeds above on Apple Silicon with macOS 26.4 or
  newer. On older systems Deck16 uses a slower Wine, and UT2003 and UT3 are no fun there.
* The app itself starts with macOS 13. Unreal Gold's patch wants 15.7.
* Installing from a real disc in a real drive is built, but so far I've only tested it
  with disc images. If you still own a drive, you're my hero, tell me how it went.
* **Windows** is written, but nobody has used it on a real PC yet. **Linux** can't
  install games yet. Both come after the Mac.

Unreal II XMP, the free multiplayer part, comes from its community. Once it is installed,
Deck16 starts it from the page of Unreal II.
