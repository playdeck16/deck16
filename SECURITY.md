<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Security

## Reporting a problem

Please report security problems privately: **Security** tab, then **Report a
vulnerability**. Don't open a public issue for them. I do this in my spare time, but
these come first.

## What Deck16 does

* The catalog of the one-click games is signed. A catalog that is altered, or older
  than one already accepted, is refused. See [docs/signing.md](docs/signing.md).
* Games, patches, Wine and emulators are checked against a fixed SHA-256 before use.
* The private signing keys are not in this repository. The key in `testdata/keys` is a
  test key, public on purpose, and only development builds accept it.
* Programs and libraries that come with a mod are left out. The exceptions are a few
  plugins for the Unreal Tournament of 2014 that Deck16 knows by name.
* No telemetry, no accounts, no analytics.

## What belongs here

Deck16 itself. Problems in the games, OldUnreal's patches, Wine, the emulators or a mod
belong to their projects. If you're not sure where yours belongs, report it here.
