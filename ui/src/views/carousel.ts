// SPDX-License-Identifier: GPL-3.0-only

// The start: one box per game, in the version that runs best, and below it
// the systems the game came out for.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { shelf } from "../components/shelf.ts";
import { statusText } from "../components/status.ts";
import { systems } from "../components/systems.ts";
import { h } from "../design/dom.ts";
import type { View } from "./view.ts";

export function carousel(app: App): View {
  const meta = h("p", { class: "carousel-meta" });
  const marks = h("div", { class: "carousel-systems" });
  const putMeta = () => {
    const { title } = app;
    const [first] = title.versions;
    meta.textContent = [first.look.year, statusText(app, app.entrance(title))].filter(Boolean).join(" · ");
    marks.replaceChildren(systems(app, title));
  };
  const enter = () => app.choose(app.entrance(app.title).id, "play");
  // The box of a game is that of its best version, whichever was looked at.
  const fronts = app.titles.map(({ versions }) => versions[0]);
  const row = shelf(app, {
    label: app.text("common.allGames"),
    games: fronts,
    first: app.title.versions[0],
    info: h(
      "div",
      { class: "carousel-info" },
      marks,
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
    onFront: ({ id }) => app.store.set({ game: id }),
    onOpen: enter,
  });
  putMeta();
  return {
    ...row,
    update: (_, changed) => {
      const parts = ["game", "installed", "consoles", "playing", "installing"] as const;
      if (parts.some((part) => changed.has(part))) putMeta();
    },
  };
}
