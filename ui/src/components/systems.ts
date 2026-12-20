// SPDX-License-Identifier: GPL-3.0-only

// The systems a game came out for, as fine marks: bright where that version
// is on this computer, dim where it is not. The line below marks the one the
// box shows, and the star the one that runs best. Each one opens its version.

import type { App } from "../app.ts";
import type { Game } from "../data/games.ts";
import { systemOf, type Title } from "../data/titles.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

export function systems(app: App, title: Title, shown: Game, open: (game: Game) => void): HTMLElement {
  return h(
    "ul",
    { class: "system-marks", "aria-label": app.text("game.systems") },
    ...title.versions.map((game) => {
      const there = app.has(game.id);
      const system = systemOf(game);
      const best = title.versions.length > 1 && game === app.best(title);
      const state = [best && app.text("systems.best"), app.text(there ? "systems.there" : "systems.missing")];
      return h(
        "li",
        {},
        h(
          "button",
          {
            type: "button",
            class: there ? "there" : "",
            "aria-pressed": String(game === shown),
            tip: [app.text("systems.open", { system }), ...state].filter(Boolean).join("\n"),
            on: { click: () => open(game) },
          },
          best && icon("star", 11),
          system,
        ),
      );
    }),
  );
}
