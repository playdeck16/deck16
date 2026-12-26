<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Getting Deck16

[Download the DMG](https://github.com/playdeck16/deck16/releases/latest/download/Deck16-macOS.dmg),
open it and drag Deck16 into your Applications folder. All versions are under
[Releases](https://github.com/playdeck16/deck16/releases), each with its checksum. If you'd
rather [build it yourself](building.md), you can do that too.

## Why does macOS warn me?

Because Deck16 isn't notarized by Apple. The first time you open it:

1. Open Deck16. macOS says it can't check it. Click **Done**.
2. Go to **System Settings › Privacy & Security** and click **Open Anyway**. The
   button is there for about an hour after step 1.
3. Enter your password. From then on it opens like any other app.

Please don't remove the quarantine flag in the Terminal, whatever a forum tells you.
With the steps above, macOS keeps checking the app.
