// SPDX-License-Identifier: GPL-3.0-only

// The systems a game came out for, as fine marks: bright where that version
// is on this computer, dim where it is not.

import type { App } from "../app.ts";
import { systemOf, type Title } from "../data/titles.ts";
import { h } from "../design/dom.ts";

export function systems(app: App, title: Title): HTMLElement {
  return h(
    "ul",
    { class: "system-marks", "aria-label": app.text("game.systems") },
    ...title.versions.map((game) => {
      const there = app.has(game.id);
      return h(
        "li",
        { class: there ? "there" : "", tip: app.text(there ? "systems.there" : "systems.missing") },
        systemOf(game),
      );
    }),
  );
}
