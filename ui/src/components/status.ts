// SPDX-License-Identifier: GPL-3.0-only

import type { App } from "../app.ts";
import type { Game } from "../data/games.ts";

/** In a few words: can this game be had on this computer? */
export function statusText(app: App, game: Game): string {
  const { availability } = game;
  switch (availability.kind) {
    case "available":
      return app.text("game.ready");
    case "not-in-catalog":
      return app.text("game.notInCatalog");
    case "unavailable":
      return (
        app.state.i18n.code("reason", availability.reason) ?? app.text("reason.not-offered")
      );
  }
}
