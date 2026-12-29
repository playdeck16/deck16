<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Architecture

## The rule

**The core decides what is true. The interface decides how it looks.**
Neither does the other's job.

Deck16 is split so that the whole user interface can be replaced (a sidebar
today, a full-screen slider tomorrow, something unusual after that) without
changing or re-testing the part that downloads, verifies, unpacks and starts
games.

```
┌────────────────────────────────────────────────────────────┐
│ Interface (replaceable)                                    │
│   deck16-cli   (text or JSON on a terminal)                │
│   the app window (crates/app and ui/, Tauri)               │
│   knows:  layout, navigation, wording, translations, art   │
└───────────────▲────────────────────────────┬───────────────┘
                │ plain data (JSON)          │ commands
                │ results, events, errors    │ "verify this", "install that"
┌───────────────┴────────────────────────────▼───────────────┐
│ Core (crates/core)                                         │
│   catalog, signatures, data directories, unpacking,        │
│   which game fits this machine, settings, log, diagnostics │
│   downloads, installation, launching, game servers         │
│   later: game settings, mods                               │
│   knows:  nothing about windows, pages or looks            │
└────────────────────────────────────────────────────────────┘
```

## What this means in the code

1. **One direction.** Interfaces depend on the core. The core never depends
   on, calls into or imports anything from an interface. `crates/core` has no
   dependency on any UI or windowing library, and must never get one.

2. **Plain data across the border.** Everything the core hands out is a
   struct that can be written as JSON (`serde::Serialize`). An interface may
   show all of it, part of it or none of it, in any arrangement. The types
   live next to the code that produces them; `deck16_core::api` holds the
   ones that are about the border itself (`ErrorInfo`, `BuildInfo`,
   `CodeLists`).

3. **Errors are codes, not sentences.** Every error has a stable code such as
   `rollback` or `unsafe-path` (`ErrorInfo::code`). The interface chooses the
   words and the language for each code. The English `message` is for logs and
   the command line. Codes are not renamed once released.

   The same holds for everything else the core reports with a key: why a game
   cannot be used on a machine (`windows-only`), notes about the catalog at
   start (`older-than-accepted`), why an entry was skipped while unpacking.
   `deck16_core::api::code_lists()` (`deck16-cli codes`) lists every such
   code. The lists are generated from the same tables as the codes, so they
   are complete by construction, and an interface checks its translations
   against them: a code without a text in every language is a failing test.
   The command line tool does this for its own wording
   (`every_code_has_a_wording` in `crates/cli/src/main.rs`).

4. **No presentation in the core, no rules in the interface.**
   * The core never returns text meant to be shown as is, colours, icons,
     positions or anything like "show this on page X".
   * The interface never decides whether a catalog is valid, which build fits
     a machine, where a game is installed or whether a path is safe. It asks.
   * The catalog follows the same rule: it names things with keys
     (`windows-only`, preset ids, language tags); labels and translations
     belong to the interface. The only names in it are proper names of
     products and documents, which are the same in every language.
   * What the core reports about its work comes as codes too: an entry that
     was skipped while unpacking carries `symbolic-link` or `marked-invalid`,
     not a sentence.
   * Steps that only make sense together are one function of the core. The
     example is `CatalogStore::accept`: read what was accepted before, check
     the new catalog against it, keep a copy, remember the result. An
     interface that did these steps itself could get the order wrong.
   * What the app knows when it starts comes from the core in one call each:
     `CatalogStore::load_at_start` picks the catalog (the one built into the
     app or a newer kept copy; see `crates/core/src/catalog/store.rs` for the
     rules and why the app can never lock itself out), `catalog::overview`
     says for every game whether this machine can use it, with which build,
     and if not, why.
   * What the app remembers and writes down belongs to the core as well:
     `settings` (with a drawer in which an interface keeps its own values,
     so they survive a change of interface), `log` (one file in the data
     directory, never sent anywhere, home directory written as `~`) and
     `diagnostics` (a report of the app's state that changes nothing). An
     interface never reads or writes a file in the data directory itself.
   * Where a rule protects against a crash or an attack, the types enforce
     it. unshield only accepts a `VerifiedCabinetSet`, and the only way to
     get one is to have every file's SHA-256 checked.

5. **Long work reports its progress.** Downloads and installations run in
   the core and report plain numbers and the name of the step on the way. The interface only draws them, so a different interface
   gets correct progress without any core change.

6. **The command line tool is the proof.** `deck16-cli` uses nothing but the
   public interface of the core. Whatever it can do, any other interface can
   do too. With `--json` it prints exactly what the core returned.

## The app window

`crates/app` is a thin layer: each Tauri command calls the same function of
the core the command line tool calls, with the same data shapes and error
codes. `ui/` is the interface. The set of commands is the contract:

| Command | What it does |
| --- | --- |
| `start` | Everything the window needs to draw itself: build, catalog, games, settings, names of the pictures |
| `set_setting` | Changes one setting and returns all of them |
| `diagnostics_report` | The report behind "Copy diagnostics" |
| `third_party_licenses` | The list of bundled software |
| `open_link` | Opens a page **by its name** from `crates/app/links.json` in the browser; the interface cannot open any other address |
| `server_list`, `stored_servers` | The servers of a game; the first asks the master servers if the list is old enough |
| `ping_servers`, `visit_server`, `quick_server` | Ask servers from the list how they are, or find a good one |
| `saved_servers`, `set_favourite` | Favourites and the servers joined last |
| `enter_server`, `forget_server` | Takes the address of a server the user typed in, or forgets it |
| `installed_games`, `play` | Finds games, starts one, if wanted on a server from the list |
| `consoles`, `choose_console` | The console titles that can be played here with what is missing, and choosing files for one, which then count as dropped |
| `free_space` | The room that is free on the disk where Deck16 keeps its things, for the list of dropped files: each find says what it needs |
| `storage`, `clear_storage` | How much room Deck16's own folder takes and how much of it was fetched and is not in use, and removing that. Refused while a game is being installed, see `crates/core/src/tidy.rs` |
| `show_game` | Shows the user's own game for a console title in the file manager, where it lies. The interface names the title, never a path |
| `look_dropped`, `bring_dropped`, `cancel_dropped` | What is in the files dropped onto the window, whatever they are packed in, and putting the chosen ones where they belong. Both say how far they are: the look with the file it is at, out of how many |
| `inserted_disc`, `read_disc`, `finish_discs`, `drop_discs` | The real CD or DVD in the drive, if it has a game that can be brought here: reading it, which answers with the disc that is wanted next or with what is to be set up now, saying that there is no further disc, and stopping. The window hears `disc` when one goes in or comes out, see `crates/core/src/drive.rs`. In a development build `DECK16_DISC_IMAGES=1` lets opened images count as discs |
| `removal_plan`, `remove_game` | What taking a game off the machine would remove, and doing it, with or without its settings. Only for games Deck16 installed itself, see `crates/core/src/remove.rs`; for console titles it removes the unpacked copy and the emulator nothing else needs, never the user's own file, see `crates/core/src/emulator/remove.rs` |
| `components`, `choose_version` | The emulators and Wines on this machine with the version that runs, and going back to the version before the newest one or forward again, see `crates/core/src/versions.rs` |
| `wait_for_game` | Answers when the game that was started has ended. If it fell over with a program that was just brought up to date and the version before is still there, the answer offers the way back |
| `return_to_game`, `end_game` | Back to the running game, or out of it |
| `follow_window` | Takes a channel for news: fullscreen, the height the camera takes, and "Shift+Escape was pressed" |
| `set_fullscreen`, `drag_window` | The window itself |
| `install_plan`, `install`, `cancel_install` | What an installation would fetch, the installation itself, and its end |
| `mods_search`, `mods_news`, `mod_details`, `open_mod_page` | What the Unreal Archive has for a game: searched, the latest, and one of them with its files and pictures |
| `mods_library`, `mod_fetch`, `cancel_mod`, `mod_switch`, `mod_lacks`, `mod_remove`, `mod_readme`, `mods_set` | The library of mods: fetching, switching on and off, taking away, and sets of what is on, see "Mods" below |
| `report_problem` | Writes a problem of the interface into the log |

* Changing layout, navigation, style or even the whole front-end technology
  touches only `ui/`. No command changes, no core test changes.
* Adding a feature adds a command (or a field); existing ones stay as they
  are, so old and new interface code keep working.
* Long work gets a channel along with its call and answers when it is done.
  The window may not listen to any other events.
* On a Mac, Deck16 never uses the system's own fullscreen. From there a game
  cannot get to fullscreen itself (`crates/app/src/window_mode.rs`).
* On a Mac the page draws as often as the display shows a picture, 120 times
  a second on the displays that can. The web view would hold it at 60; the
  switch for that is not public, so `crates/app/src/frame_rate.rs` asks for
  it first and leaves everything as it is where it is missing.

Inside `ui/src` the same split is repeated on a smaller scale:

| Folder | What it holds |
| --- | --- |
| `core/` | The only place that talks to the app (`bridge.ts`), the state, the settings keys |
| `design/` | Every colour, size and duration (`tokens.css`) and the basic elements |
| `components/` | Parts used by several pages: box, pad, dialog, notes |
| `layouts/` | Navigation. A new one is a new file with the same interface |
| `views/` | The pages. They draw the state and call actions, nothing else |
| `motion/` | Movement. Every loop ends at rest, except the sparks in the light of the one pad that is lit, and reduced motion is respected |
| `i18n/` | One file of texts per language |

`crates/app/tests/interface.rs` compares the six languages with each other
and with the core's code lists, and refuses foreign addresses and raw HTML
in the interface.

### Game servers

`crates/core/src/servers` gets the list from 333networks, or from others who
keep it if that fails, adds servers a few further master servers know
(`masters.rs`; only those that answer themselves), and asks the game
servers themselves for everything that changes quickly. The rules, most of
them wishes of 333networks, live in the core, so no interface can break them:

* A game's list is fetched at most every eight minutes, however often an
  interface asks. Without a connection the last list is shown with its time.
* Only servers from the list are asked, never private or local addresses, at
  most 20 at once, each with one second to answer.
* An address the user types in is the one way to a server that is on no list
  (`typed.rs`). It is read strictly before anything is asked there, may be in
  the same house, and stays out of the log. A password goes to the game and is
  kept nowhere.
* Names and everything else a server sends is foreign text. It is cut to a
  sensible length, freed of control characters and never treated as HTML.
* Bots are recognised by a ping of zero, because the answers do not name them.
* While a game runs, the window asks nobody.

The Unreal Tournament of 2014 has a list of its own: it comes from the master
server the community runs in place of Epic's, with the same eight minutes
between two requests. Its servers say nothing about themselves, but they
answer the first packet of a game that wants to connect, and that is enough
to measure the distance. Name, map and players come from the list.

### The games of the third and fourth engine

Unreal Tournament 3 and the Unreal Tournament of 2014 are for Windows; a Mac
runs them with Wine like Unreal II. They keep their program elsewhere than
the older games (`play::program_path`) and are told on the command line how
to open (`screen::arguments`).

* The Unreal Tournament of 2014 draws with Direct3D 11, which Wine cannot do
  on a Mac by itself. For it `crates/core/src/wine.rs` fetches a second Wine,
  built so that DXMT can reach the window, and DXMT, which turns Direct3D 11
  into Metal. Both with a fixed size and SHA-256, both Deck16's alone.
* Unreal Tournament 3 is installed from the user's own copy, like Unreal II.
* The Unreal Tournament of 2014 was given away by Epic until 2023. Deck16
  fetches the original files from UT4ever, the players who keep them, with a
  fixed size and SHA-256 (`install::own::fetch_and_bring`). A copy the user
  has can be dropped in as well.
* `crates/core/src/online.rs` makes them find today's master servers: the
  file of UT3.sk beside the program of the one, a few lines in the settings
  of the other. Only in copies Deck16 installed itself, and only by adding.

### Installing

`crates/core/src/install` fetches the files the signed catalog names, checks
their SHA-256, unpacks them next to their final places and renames at the
very end. What is there already is never changed. A cancelled or failed
installation leaves nothing behind but the downloads, which are continued
next time. This follows OldUnreal's own instructions: on macOS the program
must carry their signature, and of the disc only maps, music, sounds and
textures are used; on Windows the patch is laid over the disc's folders.

Unreal II and UT2003 may not be offered by anyone, so they are never fetched.
On Windows `install/own.rs` unpacks what the user has of them: images of the
discs, or RAR, ZIP and 7Z archives with those images, their files or the whole
game. A whole game goes to `Deck16/Games` in the local application data and can
be started at once. Discs come together in one folder, also when they are
dropped one after the other, so the setup finds everything; `disc.rs` starts
it, and it does the rest as it did back then. Cabinets of discs nobody has
checked are never opened by Deck16 itself (see `extract/iscab.rs`). Only an
image Deck16 cannot read is given to Windows to insert.
`play.rs` finds the game afterwards, through the note the setup leaves in the
registry or in the usual folders. Files can be chosen or dropped onto the
window; the interface never sees their paths.

Some games have more than one thing to start (`Extra` in `play.rs`): Unreal
Gold its second campaign, which is only another first map, and Unreal II the
multiplayer part XMP, a program of its own that its community hands out.

### Original and Remastered

`crates/core/src/style.rs` gives a game a second pair of settings files
(`UT2004-Remastered.ini`, `User-Remastered.ini`), made from its own the first
time, and starts it with `-INI=` and `-USERINI=`. "Original" starts it without
them, so neither can spoil the other. The user's choices and the player are
in `styles.json` in the data directory and are written into the second pair
before each start; everything else in it belongs to the game. Better textures
come from an archive the user drops onto the page of the game. They go to
`TexturesHD` beside the game's `Textures`, and only the second pair looks
there first.

The interface calls this four levels: "Original", and "Balanced", "Maximum"
and "Competitive", which are three starting points for the choices of the
second pair (`ui/src/components/remastered.ts`). Below the levels it says in
one line what the chosen one is, and behind a small "i" exactly what it
sets, made from the choices themselves, so it cannot say more than happens.
The core knows nothing of the levels.

One of the choices is how much a game shows (`Effects` in `style.rs`): as in
its own files, everything ("Maximum"), or a clear view ("Competitive").
"Everything" puts every detail the settings files know to its highest value.
"Clear view" follows what those who play matches today have written down,
not what seemed sensible, and nothing in it is more than the games' own
menus and files allow:

| What | Value | Where it is from |
| --- | --- | --- |
| UT99: connection speed | 25000, and `MaxClientRate` so the game allows it | InstaGib+ sets 25000 for its players by default (`DesiredNetspeed`, github.com/utspect/InstaGibPlus); eatsleeput.com/d/647 says its servers force it and that pictures per second online are the speed divided by 64 |
| UT99: mouse smoothing off | `bNoMouseSmoothing=True` | The default since patch 469 (OldUnreal release notes); InstaGib+ carries the same back to older games |
| UT2004: connection speed | 20000, not lowered by the game (`bDynamicNetSpeed=False`) | Above 10000 the game stops holding online play at 90 pictures a second (miasma.rocks, topics 1477 and 1485); UTComp Omni lets players set 15000 to 25000 (`MutUTComp.uc`, github.com/zenakuten/UTCompOmni); UTOptimizer switches the lowering off |
| UT2004: pictures per second | 250 online, the most the patch allows | The same Miasma topics; UTOptimizer raises low limits to 240 |
| UT2004: "Reduce Mouse Lag" off, no V-Sync | `ReduceMouseLag=False` | Measured in miasma.rocks topic 1477; UTOptimizer (github.com/zenakuten/UTOptimizer) |
| UT2004: no smoothing, no slowing of the mouse | `MouseSmoothingMode=0`, `MouseAccelThreshold=0` | `PlayerInput` in the game's own script does nothing at these values; named in the lists below |
| UT2004: no weapon bob, no shake on landing | `bWeaponBob=False`, `bLandingShake=False` | "Competition settings" of the Unreal North community (h-townmadness.com, 2014) |
| UT2004: no decals, coronas, grass, projectors, weather, screen flashes, dynamic lights | the keys of those names | "Ut2004 tweaks" on esreality.com (post 649958); miasma.rocks topic 1477: "set all graphics settings to Lowest or off" |

The last two sources refused to be read by a program, so they are known here
only from what a search showed of them. For UT99 nothing written was found
on view bob, decals or a hidden weapon, so "Clear view" leaves them alone
there. Bright skins, forced models and hit sounds are not in these files at
all: the servers' own additions (InstaGib+, UTComp) bring them, with menus
of their own. A value a level set goes back to what the game's own file says
when the level is left; `User-Remastered.ini` notes the level it was made
with last, in a section the games do not know and keep.

One value holds in every level: on Windows and Linux Unreal Tournament 2003,
Unreal II and its multiplayer part start with `ReduceMouseLag=False` where
they do not wait for the beat of the screen (`waits` in `fine.rs`). The games
come with it on and then begin a picture only when the last one is drawn. On
a laptop with an Intel UHD 620 at 1920 x 1080 that took "Original" from 94 to
228 pictures a second, from 138 to 217, and from 111 to 262. Nothing that is
seen changes, and who turns it on again in the settings file keeps it.

What cannot be started yet is in `ui/src/data/coming.ts`, with how well each
title runs today. `docs/emulators.md` has the plan for the console versions.

### Dropped files

Whatever is dropped onto the window goes through `crates/core/src/dropped.rs`.
It first only looks: archives are listed without being unpacked, discs are
told by their first bytes, and the answer is a list of finds with what each
one is, whether Deck16 can use it here and where it would go. The interface
shows that list and the user chooses. Only then is anything written: games
and system files for consoles are unpacked or remembered, maps and the like
are put into the folders of their game without replacing anything, and games
for Windows are handed to the installation. `docs/windows-games-on-mac.md`
says how those run on a Mac.

A whole folder of install files can be dropped as well, for example on a new
machine. `crates/core/src/known.rs` lists every file Deck16 would otherwise
fetch (patches, discs, emulators, Wine, with size and SHA-256). A dropped
file of such a size is hashed, and if it is one of them, its place is written
to `local-files.json`. The download step then takes the user's file, checks
it like a fetched one and fetches only if it is gone or changed. Nothing in
the folder is moved or changed, and its names and its order do not matter. A
file that has the name of a known one but not its content, or is another
version of it, or is meant for another system, is shown with a note saying so.

### Taking a game off again

`crates/core/src/remove.rs` removes a game, and only one that Deck16
installed itself: a game in one of Deck16's own folders (its games folder on
Windows, a Windows folder for Wine on a Mac), or one it has a record of in
`installed/<game>.json` of its data directory. The record is written at the
end of an installation and holds when it began and ended. A game from Steam,
GOG or the user's own hands is refused with `not-installed-by-deck16`.

There are two ways. Keeping the settings removes the program and every file
that was created during the installation; settings, saved games, the key,
the cache and everything that came later, such as the user's own maps, stay,
and the folder is marked with `.deck16-kept` so that a new installation may
go in beside them without replacing one of them. Removing everything takes
the program, the game's data folder and, for a Windows game on a Mac, its
whole Windows folder; Wine goes with the last such game.

The interface asks which way, shows the folders and how much becomes free,
and can be left without anything happening.

To try it without touching the games of the machine, Deck16 takes a
throwaway home: `HOME=<directory> DECK16_ONLY_HOME=1 deck16-cli install ut99`.
`scripts/fresh-test-app.sh` makes a second app for the Mac out of a disk
image that starts this way: its own name and identifier, its own home, and
nothing in it yet. It is for trying the first start, again and again.

### Artwork

Deck16 is published without box art, logos and backgrounds. If there are
pictures in `art/` inside the data directory, or in the resources of the app,
the core lists them and the window loads them through its own `deck16-art`
address, which reaches nothing but pictures in those folders. For trying
things out, `assets/app-art` (never committed) is used by the browser
preview.

### The Vault

The scans and manuals in The Vault belong to others and are not part of
Deck16. `crates/core/src/vault.json` lists them by name with their place at
the Internet Archive; `crates/core/src/vault.rs` fetches one when somebody
looks at it and keeps it in `vault/` inside the data directory, where
"Clean up" in the settings may remove it again. Scans are held to their
checksum. The pages of manuals are made by the archive in the size asked for,
so they only have to be pictures. The window gets them through the same
address as the artwork, below `vault/`, and can ask for nothing that is not
in the list. What is told about them is in `ui/src/data/vault.ts` and in the
texts, each with the source it was read at.

A build with the private pictures has all of them at hand.
`scripts/build-vault-art.py` makes them from the scans in `assets/vault`: it
cuts the wrap of a case into front, spine and back, straightens what lay
askew, and writes every page of the manuals. Cases, galleries and the Korean
manuals only exist this way; without the pictures the interface leaves the
cases and those manuals out, and a gallery opens its source instead. A side
or page nobody has scanned shows the logo of the game on green.

### Mods

Maps, mutators, skins and whole mods for Unreal, Unreal Tournament, UT2003,
UT2004 and Unreal Tournament 3 come from the [Unreal Archive](https://unrealarchive.org). The
interface names a page of the archive; `crates/core/src/mods/archive.rs`
builds the address, reads the page and asks only the archive and the stores
of files it has. A download has to have the checksum the archive names.
Those for the Unreal Tournament of 2014 come from
[UT Custom Content](https://utcustomcontent.com), which gives its lists and
pages as JSON (`utcc.rs`); there the checksum is the MD5 the game goes by.

Searching goes to a local index where there is one:
`scripts/build-mod-index.py` reads a clone of the archive's data
(github.com/unreal-archive/unreal-archive-data) and GameBanana's open
interface into one SQLite file with full-text search, `mods/index.sqlite`
in a folder of pictures. `crates/core/src/mods/index.rs` searches it on the
computer, over all games and both sites at once, in a few milliseconds.
What GameBanana marks for grown-ups is shown with a small 18+ mark; one
filter in the mods page hides it, and it is off unless the user turns it
on. Entries the site calls outdated or without a file stay out. GameBanana
entries open on their page, since Deck16 has no checksum for them.
ModDB refuses programs, so its large mods and total conversions come from
a list kept by hand, `scripts/mod-index/moddb.json`, in our own words; they
open on ModDB. Without the index Deck16 asks the
archive's own search, one game at a time.

A mod lives in Deck16's own library, in `mods/` inside the data directory.
Being on means that a copy of its files is in the folder of the game for the
user's own files:

* A file the game has already is never replaced.
* Switching off takes away what switching on brought, and only while it is
  still the same file. Settings changed in the meantime are kept in the
  library.
* Two mods with different files of one name are not on together: the user is
  asked which one should go.

Only what the engine itself reads is taken out of a download. Programs and
libraries for an operating system stay out, and installers are never run; the
packages of the games' own installer (`.umod` and its relatives) are read by
`umod.rs`. Mods that are a game of their own, such as Killing Floor, are told
by the file that marks them and started with `-mod=`. Those of Unreal
Tournament and UT2003 are told by settings that name a menu out of their own
packages (`own.rs`). At each start their settings are put together from those
of the game and what makes the mod what it is. In UT2003 such a mod, Face-Off
for one, also gets the folder beside those of the game that its settings name:
some of its files have the names of the game's own.

Before a start, `Mods::lacks` follows what the packages themselves name
(`package.rs`): those of the map, the kind of match and the chosen mutators,
those of a mod that is a game of its own, or those of everything that is on
where the game opens in its menu. What is missing is fetched first
(`mod_lacks`, `ui/src/components/mod-parts.ts`). If nobody has it, the user is
told and decides. The menu of the game always opens, though: a chosen mutator
that lacks something is taken out of the game's list for that one start and
put back when the game ends (`quick::set_aside`, `mutators-aside.json`). The empty rooms the engine waits in, `Entry` and `Index`, are never
offered as a map to begin on.

The two later games keep what is added to them in the documents of the user
(`later.rs`): Unreal Tournament 3 in a tree like its own, where the last
known folder in the path of a file says where it belongs, the game of 2014 as
whole packages in `Saved/Paks/DownloadedPaks`, whose list says which maps are
in them. That game takes no map from its command line, so Deck16 writes the
map it is to begin on into its `Engine.ini` and takes the line out again at
the next start.

An installer for Windows (`.exe`) is read like an archive where that is
possible, and never run either: `extract/program.rs` finds what lies behind
the program, `nsis.rs` reads those made with NSIS 2 and later, libarchive the
self-extracting ones (ZIP, 7Z, RAR, CAB). The others (Inno Setup,
InstallShield, Wise, Setup Factory) are named to the user, with the reason.

Which mods Deck16 recommends is in `ui/src/data/picks.ts`. Only what has been
seen running out of the library goes onto that list.

### Safe graphics

Some Linux systems show an empty window because of the graphics driver. The
app notes when the window opens and when it is ready. If the last start never
became ready, the next one switches WebKit's accelerated drawing off.
`DECK16_GRAPHICS=normal` or `safe` overrides the choice.

## Versions of what Deck16 fetches, and the way back

Emulators and Wine come in versions, and which ones is fixed in the program
(`emulators.json`, `wine.rs`). A newer Deck16 can therefore want a newer
emulator than the one on the disk. `crates/core/src/versions.rs` keeps that
in order:

- Every version has a folder of its own, so a new one never overwrites the
  one before. The newest and the one before stay, anything older goes.
  `versions.json` in the data folder says which ones are there.
- A little after its start the app fetches what it wants newer than it is on
  the disk (`Shell::update_components`). Until that is done, games run with
  the version that is there.
- The user can go back to the version before, in the settings or when
  Deck16 offers it: a game that falls over with a version no game has run
  with for a minute yet, while the one before is still there, ends with that
  offer (`versions::after_game`). Going back holds for the version it was
  decided about; the next one is tried again by itself.
- DXMT is part of the Wine it is laid into. One of its files also lies in
  the Windows folder of the game and has to match, so it is laid there again
  whenever another version of that Wine runs the game (`wine::fit`).
- Settings and saves of an emulator are apart from its program and shared by
  its versions. RPCS3 on Windows keeps everything beside its program, so a
  new version fetches the system software again there.

Not part of this yet: the patches of OldUnreal, which replace files of the
game itself, and a list of versions that comes over the net. That needs a
signed list like the catalog, and is the next step.

## Safety and speed do not depend on the interface

Everything that must be right lives in the core and is tested there:
signature checks, hash checks, safe unpacking, where files are written. A new
or experimental interface therefore cannot weaken any of it, and heavy work
(hashing, unpacking) runs in native code regardless of how the interface is
built.
