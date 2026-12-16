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
│   today:  deck16-cli   (text or JSON on a terminal)        │
│   later:  the app window (web technology inside Tauri)     │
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

## What comes with the app window (build step 1b)

The window will talk to the core through Tauri commands and events. They will
be thin wrappers around the same functions the command line tool calls, with
the same data shapes and error codes. The set of commands is the contract:

* Changing layout, navigation, style or even the whole front-end framework
  touches only the interface. No command changes, no core test changes.
* Adding a feature adds a command (or a field); existing ones stay as they
  are, so old and new interface code keep working.

Inside the interface, the same split is repeated on a smaller scale: one
layer fetches data from the commands and holds the state, the views only draw
that state. A new navigation is then a new set of views over the same state.

## Safety and speed do not depend on the interface

Everything that must be right lives in the core and is tested there:
signature checks, hash checks, safe unpacking, where files are written. A new
or experimental interface therefore cannot weaken any of it, and heavy work
(hashing, unpacking) runs in native code regardless of how the interface is
built.
