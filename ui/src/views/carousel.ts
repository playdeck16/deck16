// SPDX-License-Identifier: GPL-3.0-only

// The start: one box per game, in the best version that is here, and below it
// the systems the game came out for. The title of Unreal Tournament plays,
// the same piece whichever box is in front.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { soundControl } from "../components/music-player.ts";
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
    const first = app.entrance(title);
    // Only what goes on just now. What is there, the marks above tell.
    const busy = app.state.playing === first.id || Boolean(app.state.installing[first.id]);
    meta.textContent = busy ? statusText(app, first) : "";
    meta.hidden = !busy;
    marks.replaceChildren(systems(app, title, first, ({ id }) => app.choose(id, "play")));
  };
  // The box and the button open the best version, the marks any other.
  const enter = () => app.choose(app.entrance(app.title).id, "play");
  const sound = soundControl(app);
  const fronts = app.titles.map((title) => app.entrance(title));
  const row = shelf(app, {
    label: app.text("common.allGames"),
    games: fronts,
    first: app.entrance(app.title),
    info: h(
      "div",
      { class: "carousel-info" },
      marks,
      button({
        label: app.text("carousel.enter"),
        icon: "play",
        kind: "primary",
        tip: app.text("carousel.enterTip"),
        onClick: enter,
      }),
      meta,
      h("small", {}, app.text("carousel.browse")),
    ),
    extras: [sound.element],
    onFront: ({ id }) => app.store.set({ game: id }),
    onOpen: enter,
  });
  putMeta();
  return {
    ...row,
    shown: () => {
      row.shown?.();
      void app.music.startTheme();
    },
    update: (state, changed) => {
      const parts = ["game", "installed", "consoles", "playing", "leaving", "installing"] as const;
      if (parts.some((part) => changed.has(part))) putMeta();
      // Back from a game: the title again.
      if (changed.has("playing") && !state.playing) void app.music.startTheme();
    },
    destroy: () => {
      row.destroy?.();
      sound.destroy?.();
      app.music.stopTheme();
    },
  };
}
