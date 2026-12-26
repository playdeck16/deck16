<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Why trust this?

Don't just take my word for it. I'm a stranger on the internet with a launcher. Read
the code, or build it yourself.

* **No telemetry, no accounts, no ads.** There is nothing to opt out of.
* **Signed list of games.** What Deck16 downloads for the one-click classics is in a
  signed catalog. A catalog that was tampered with is refused.
  [How that works](signing.md).
* **Checked downloads.** Every game, patch and emulator it fetches has to match a fixed SHA-256.
* **It cleans up after itself.** Deck16 only uninstalls what it installed.
* **No game data in here.** Not in this repository and not in the app.

## Who Deck16 talks to

| Who | What for |
| --- | --- |
| Deck16's own website | once a day, whether there is a newer list of versions. It learns the name "Deck16", nothing about you. Like with every website, its host GitHub sees your IP address |
| GitHub | OldUnreal's patches, Wine, emulators |
| Internet Archive | Unreal Gold and UT99, whole or in parts, pictures and manuals in The Vault |
| OldUnreal | UT2004 |
| UT4ever | UT4 |
| 333networks and other community master servers | the server lists |
| The game servers in those lists | players, map, ping |
| Unreal Archive, UTCC, GameBanana | mods and their pictures |
| ModDB | the finest HD textures, through your browser |
| Sony | the PlayStation 3 system software, only if you play UT3 for the PS3 |
| Microsoft | a graphics library some games need |

Nobody on this list gets anything about you from Deck16 beyond what any download
gives away, such as your IP address. The games themselves go online on their own terms.
