// SPDX-License-Identifier: GPL-3.0-only

// The start: all games that can be played, and the way to those to come.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { shelf } from "../components/shelf.ts";
import { statusText } from "../components/status.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { View } from "./view.ts";

export function carousel(app: App): View {
  const meta = h("p", { class: "carousel-meta" });
  const putMeta = () => {
    const { game } = app;
    meta.textContent = [game.look.year, statusText(app, game)].filter(Boolean).join(" · ");
  };
  const enter = () => app.choose(app.game.id, "play");
  const row = shelf(app, {
    label: app.text("common.allGames"),
    games: app.games,
    first: app.game,
    info: h(
      "div",
      { class: "carousel-info" },
      h(
        "div",
        { class: "carousel-row" },
        meta,
        button({
          label: app.text("carousel.enter"),
          icon: "play",
          kind: "primary",
          tip: app.text("carousel.enterTip"),
          onClick: enter,
        }),
      ),
      h("small", {}, app.text("carousel.browse")),
    ),
    extras: [
      h(
        "button",
        {
          type: "button",
          class: "more-button",
          tip: app.text("more.buttonTip"),
          on: { click: () => app.go("more") },
        },
        h("span", {}, app.text("more.button")),
        icon("right", 14),
      ),
    ],
    onFront: ({ id }) => app.store.set({ game: id }),
    onOpen: enter,
  });
  putMeta();
  return {
    ...row,
    update: (_, changed) => {
      if (["game", "installed", "playing", "installing"].some((part) => changed.has(part as "game"))) {
        putMeta();
      }
    },
  };
}
