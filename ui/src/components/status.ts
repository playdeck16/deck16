// SPDX-License-Identifier: GPL-3.0-only

import type { App } from "../app.ts";
import type { Game } from "../data/games.ts";

/** In a few words: is this game on this computer, or can it be? */
export function statusText(app: App, game: Game): string {
  const { availability } = game;
  if (app.state.playing === game.id) return app.text("game.running");
  if (app.state.installing?.game === game.id) return app.text("install.running");
  if (app.state.installed[game.id]) return app.text("game.installed");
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
