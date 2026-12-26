<!-- SPDX-License-Identifier: GPL-3.0-only -->

# What runs, and how well

Measured while playing, on one M1 Pro / 16 GB, in December 2026.
Frames per second on its own screen, which stops at 120 Hz, so about 120 is as good as
it gets there. Your Mac will have its own opinion.

| Game | Version | How well | Where it comes from | FPS |
| --- | --- | --- | --- | --- |
| **Unreal Gold** | 🟢 PC | Perfect | one click | around 119 |
| **Unreal Tournament** | 🟢 PC | Perfect | one click | around 119 |
|  | 🟢 Dreamcast | Perfect | your copy | 60 |
|  | 🟡 PlayStation 2 | Great | your copy | 48–50 ¹ |
| **Unreal Championship** | 🟢 PC port, built from your Xbox disc image | Perfect | your copy | around 114 ² |
|  | 🔴 Xbox | Not recommended | your copy | 45–59, crashes |
| **Unreal Tournament 2003** | 🟢 PC | Perfect | your copy | around 114 |
| **Unreal II** | 🟢 PC | Perfect | your copy | around 120 |
|  | 🟢 XMP, the multiplayer part | Perfect | free from its community | around 115 |
|  | 🔴 Xbox | Not recommended | your copy | 15–31 |
| **Unreal Tournament 2004** | 🟢 PC | Perfect | one click | around 114 |
| **Unreal Championship 2** | 🟢 PC port, built from your Xbox disc image | Perfect | your copy | around 114 ² |
|  | 🟠 Xbox | Playable | your copy | 11–49 |
| **Unreal Tournament 3** | 🟢 PC | Perfect | your copy | around 116 |
|  | 🟢 Xbox 360 | Perfect | your copy | 60 |
|  | 🟡 PlayStation 3 | Great | your copy | 56–58 |
| **Unreal Tournament** (2014, "UT4") | 🟢 Pre-Alpha | Perfect | one click | around 100 ² |

<sub>¹ Measured with the European disc. The console itself drew 25; Deck16 turns on a patch for twice as many, at the same game speed. The American disc is not measured yet. ² Measured on an M1 Pro / 16 GB, 1080p, in a match with bots.</sub>

Old Windows games run through Wine, console games through emulators. Deck16 fetches
those when a game needs them and sets them up, so you never have to know what a
prefix is. Some consoles need their own system files. Those you have to bring
yourself, and Deck16 tells you which ones are missing.

**The small print, because there always is some:**

* The Windows games only reach the speeds above with macOS 26.4 or newer.
  Before that, Deck16 uses a slower Wine, and UT2003 and UT3 are no fun there.
* UT2003 can hitch for a moment when an effect shows up for the first time after a start.
* Deck16 is made for Apple Silicon and starts with macOS 13. Unreal Gold's patch wants 15.7.

Unreal II XMP, the free multiplayer part, comes from its community. Once it is installed,
Deck16 starts it from the page of Unreal II.
