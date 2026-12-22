<!-- SPDX-License-Identifier: GPL-3.0-only -->

<p align="center">
  <img src="docs/images/banner.jpg" alt="Deck16: the Unreal classics, one click away" width="100%">
</p>

<p align="center">
  <b>Every Unreal game, in one launcher, on a Mac. You just drag and drop.</b><br>
  Free · GPL-3.0 · No account · No tracking · Not affiliated with Epic Games or OldUnreal
</p>

<p align="center">
  <a href="#what-it-does">What it does</a> ·
  <a href="#what-runs-and-how-well">What runs</a> ·
  <a href="#getting-it">Getting it</a> ·
  <a href="#why-trust-this">Why trust this?</a> ·
  <a href="#building-it-yourself">Build it</a> ·
  <a href="#thanks">Thanks</a>
</p>

I always wanted to play every Unreal game on my Mac. That turned out to be a
slightly unreasonable wish, so I built Deck16.

It installs the games, applies the community patches, sets up whatever a game
needs to run on a machine it was never made for, and then gets out of the way.
From Unreal Gold to the unfinished Unreal Tournament of 2014, console versions
included.

![The start screen: every game as a 3D box on its own platform](docs/images/games.jpg)

## What it does

### Drop it like it's hot

A CD image, a folder, a ZIP, or a ZIP with an ISO in it that somebody zipped
again in 2003, stuffed into a RAR and filed under "New Folder (7)". Throw the
whole mess in. Deck16 digs through it and doesn't judge.

It goes by what is in a file, not only by what somebody called it. Games, maps,
mods, mutators and skins get matched to the right Unreal and put where they
belong. You see the list first and untick what you don't want. Your own files
are only read, never moved or changed.

![What Deck16 found in a pile of dropped files, with a tick for each](docs/images/drop.jpg)

### One click where that's allowed

Unreal Gold, UT99, UT2004 and the UT4 Pre-Alpha install with one click, straight
from the people who keep them online. For everything else, like UT3, you bring
your own copy. Deck16 won't find you one, and it never uses cracks.

![The page of UT2004, ready to play](docs/images/game.jpg)

### Servers with people on them

Yes, there are still people on them. See who plays what and where, join, or just
watch. For UT99 and UT2004, Deck16 can fetch the files a server needs before you
join, so you don't spend the first round looking at a download bar.

![The server browser](docs/images/servers.jpg)
<sub>Made-up servers and players in this picture, so nobody ends up in a README without being asked.</sub>

### Mods, without the archaeology

Search decades of maps, game modes, mutators and characters. One click puts a
mod in, another takes it out again. If two mods fight over the same file, Deck16
notices before the game does.

![The mod library with Deck16's picks](docs/images/mods.jpg)

### Things nobody asked for

<img src="docs/images/drunk-box.webp" alt="A game box that was spun too fast, falls over and hops back up" width="300" align="right" hspace="16">

Every game comes in a 3D box you can spin. Spin it too fast and it gets drunk and
falls over. You're welcome.

There is also **The Vault**, a small museum of rare boxes, old manuals and the
stories behind the games. And a **music player** for the soundtracks of the games
you have installed, because of course you want *Foregone Destruction* while you
do your taxes.

And for the people who have opinions about netcode: four graphics levels, HD
textures, field of view, one mouse travel for several games, controller
profiles, an editor for the settings files, and codes to share your setup.

The app speaks English, German, French, Spanish, Italian and Polish.

<br clear="right">

| The Vault | Music |
| --- | --- |
| ![The Vault: a hand-labelled disc from the publisher](docs/images/vault.jpg) | ![The music player](docs/images/music.jpg) |

## What runs, and how well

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

## Getting it

There is no download yet. When there is one, it will be under
[Releases](https://github.com/playdeck16/deck16/releases). Until then you can
[build it yourself](#building-it-yourself).

### Why does macOS warn me?

Because Deck16 isn't notarized by Apple. The first time you open it:

1. Open Deck16. macOS says it can't check it. Click **Done**.
2. Go to **System Settings › Privacy & Security** and click **Open Anyway**. The
   button is there for about an hour after step 1.
3. Enter your password. From then on it opens like any other app.

Please don't remove the quarantine flag in the Terminal, whatever a forum tells you.
With the steps above, macOS keeps checking the app.

## Why trust this?

Don't just take my word for it. I'm a stranger on the internet with a launcher. Read
the code, or build it yourself.

* **No telemetry, no accounts, no ads.** There is nothing to opt out of.
* **Signed list of games.** What Deck16 downloads for the one-click classics is in a
  signed catalog. A catalog that was tampered with is refused.
  [How that works](docs/signing.md).
* **Checked downloads.** Every game, patch and emulator it fetches has to match a fixed SHA-256.
* **It cleans up after itself.** Deck16 only uninstalls what it installed.
* **No game data in here.** Not in this repository and not in the app.

<details>
<summary><b>Who Deck16 talks to</b></summary>

<br>

| Who | What for |
| --- | --- |
| GitHub | OldUnreal's patches, Wine, emulators |
| Internet Archive | Unreal Gold and UT99, pictures and manuals in The Vault, the title music of the start screen |
| OldUnreal | UT2004 |
| UT4ever | UT4 |
| 333networks and other community master servers | the server lists |
| The game servers in those lists | players, map, ping |
| Unreal Archive, UTCC, GameBanana | mods and their pictures |
| ModDB | the finest HD textures, through your browser |
| Sony | the PlayStation 3 system software, only if you play UT3 for the PS3 |
| Microsoft | libraries some games need, only on Windows |

Nobody on this list gets anything about you from Deck16 beyond what any download
gives away, such as your IP address. The games themselves go online on their own terms.

</details>

## Building it yourself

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

**One thing will look different:** the box art, logos and backdrops you see in the
pictures up there belong to other people, so they are not part of the source. A build
from this repository works the same, with plain boxes and a smaller Vault.

Want to change something? [CONTRIBUTING.md](CONTRIBUTING.md) has the tour, and
[docs/architecture.md](docs/architecture.md) the whole story.

## Do what you want with it

Fork it, change it, translate it, break it, make it better. It's all under the
[GPL-3.0](LICENSE), which asks one thing: if you pass on your own version, keep it open
too. The software Deck16 bundles is listed with its licenses in
[licenses/THIRD-PARTY-APP.txt](licenses/THIRD-PARTY-APP.txt).

Found a bug? [Open an issue](https://github.com/playdeck16/deck16/issues). Found a
security hole? Please read [SECURITY.md](SECURITY.md) first.

## Thanks

Deck16 mostly connects what other people built, and they did the hard part:

* [OldUnreal](https://www.oldunreal.com), who have kept these games alive for years
* [333networks](https://333networks.com), [UT3.sk](https://ut3.sk) and [UT4ever](https://www.ut4ever.org), who keep them online
* [Unreal Archive](https://unrealarchive.org) and the [Internet Archive](https://archive.org), who throw nothing away
* [Wine](https://www.winehq.org), [Mach9](https://github.com/athei/mach9) and [DXMT](https://github.com/3Shain/dxmt), who make Windows games feel at home on a Mac
* [xemu](https://xemu.app), [PCSX2](https://pcsx2.net), [Flycast](https://github.com/flyinghead/flycast), [RPCS3](https://rpcs3.net), [Xenia](https://xenia.jp) and [XeniOS](https://github.com/xenios-jp/XeniOS), who do the same for consoles
* [LaunchBox Games Database](https://gamesdb.launchbox-app.com) and its collectors, for the box scans
* Epic Games, who made all this in the first place

If Deck16 saves you an evening, give them some of it. Many take donations. I don't.

Built with a lot of help from AI, tested by a very stubborn human.

Have fun, and see you on Deck 16.

---

<sub>Deck16 is an unofficial fan project and not affiliated with or endorsed by Epic Games or OldUnreal. Unreal, Unreal Tournament and their logos are trademarks of Epic Games, Inc. The box art and game pictures shown here belong to their owners.</sub>
