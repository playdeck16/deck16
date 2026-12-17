// SPDX-License-Identifier: GPL-3.0-only

// The systems a game came out for, as fine marks: bright where that version
// is on this computer, dim where it is not. Each one opens its version.

import type { App } from "../app.ts";
import type { Game } from "../data/games.ts";
import { systemOf, type Title } from "../data/titles.ts";
import { h } from "../design/dom.ts";

export function systems(app: App, title: Title, open: (game: Game) => void): HTMLElement {
  return h(
    "ul",
    { class: "system-marks", "aria-label": app.text("game.systems") },
    ...title.versions.map((game) => {
      const there = app.has(game.id);
      const system = systemOf(game);
      const state = app.text(there ? "systems.there" : "systems.missing");
      return h(
        "li",
        {},
        h(
          "button",
          {
            type: "button",
            class: there ? "there" : "",
            tip: `${app.text("systems.open", { system })}\n${state}`,
            on: { click: () => open(game) },
          },
          system,
        ),
      );
    }),
  );
}
