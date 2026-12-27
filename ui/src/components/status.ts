// SPDX-License-Identifier: GPL-3.0-only

import { type App, isComplete } from "../app.ts";
import { COMING } from "../data/coming.ts";
import type { Game } from "../data/games.ts";

/** In a few words: is this game on this computer, or can it be? */
export function statusText(app: App, game: Game): string {
  const { availability } = game;
  if (app.state.playing === game.id) return app.text(app.state.leaving ? "leave.leaving" : "game.running");
  const installing = app.state.installing[game.id];
  if (installing) return app.text(installing.waiting ? "install.waiting" : "install.running");
  if (app.state.installed[game.id]) return app.text("game.installed");
  if (COMING[game.id]) {
    return app.text(isComplete(app.state.consoles[game.id]) ? "game.ready" : "game.notFound");
  }
  switch (availability.kind) {
    case "available":
      return app.text("game.ready");
    case "not-in-catalog":
      return app.text(game.look.windowsOnly ? "game.notFound" : "game.notInCatalog");
    case "unavailable":
      return (
        app.state.i18n.code("reason", availability.reason) ?? app.text("reason.not-offered")
      );
  }
}
