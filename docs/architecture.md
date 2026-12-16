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
│   later: downloads, installation, game settings, launching │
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

5. **Long work reports progress as events.** Downloads and installations
   (from build step 2 on) will run in the core and send progress events with
   plain numbers. The interface only draws them, so a different interface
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
| `report_problem` | Writes a problem of the interface into the log |

* Changing layout, navigation, style or even the whole front-end technology
  touches only `ui/`. No command changes, no core test changes.
* Adding a feature adds a command (or a field); existing ones stay as they
  are, so old and new interface code keep working.
* Long work sends events named after what they are about
  (`install-progress`), with plain numbers and codes as content.

Inside `ui/src` the same split is repeated on a smaller scale:

| Folder | What it holds |
| --- | --- |
| `core/` | The only place that talks to the app (`bridge.ts`), the state, the settings keys |
| `design/` | Every colour, size and duration (`tokens.css`) and the basic elements |
| `components/` | Parts used by several pages: box, pad, dialog, notes |
| `layouts/` | Navigation. A new one is a new file with the same interface |
| `views/` | The pages. They draw the state and call actions, nothing else |
| `motion/` | Movement. Every loop ends at rest, and reduced motion is respected |
| `i18n/` | One file of texts per language |

`crates/app/tests/interface.rs` compares the six languages with each other
and with the core's code lists, and refuses foreign addresses and raw HTML
in the interface.

### Artwork

Deck16 is published without box art, logos and backgrounds. If there are
pictures in `art/` inside the data directory, or in the resources of the app,
the core lists them and the window loads them through its own `deck16-art`
address, which reaches nothing but pictures in those folders. For trying
things out, `assets/app-art` (never committed) is used by the browser
preview.

### Safe graphics

Some Linux systems show an empty window because of the graphics driver. The
app notes when the window opens and when it is ready. If the last start never
became ready, the next one switches WebKit's accelerated drawing off.
`DECK16_GRAPHICS=normal` or `safe` overrides the choice.

## Safety and speed do not depend on the interface

Everything that must be right lives in the core and is tested there:
signature checks, hash checks, safe unpacking, where files are written. A new
or experimental interface therefore cannot weaken any of it, and heavy work
(hashing, unpacking) runs in native code regardless of how the interface is
built.
