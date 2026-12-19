// SPDX-License-Identifier: GPL-3.0-only

// The matches recorded in a game: watched with a click.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Demo } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { toast } from "./toast.ts";

/** The games whose recordings Deck16 can start. */
export const DEMO_GAMES: readonly string[] = ["ut99", "ut2004"];

/** Each opens with this many; the rest after a click. */
const FIRST = 6;

export function demoRows(app: App, game: string): HTMLElement {
  const rows = h("div", { class: "glass rows" }, h("p", { class: "note" }, "…"));
  const { i18n } = app.state;
  const when = (time: number) =>
    new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium", timeStyle: "short" }).format(time * 1000);
  const row = (demo: Demo) =>
    h(
      "div",
      { class: "row" },
      h("div", {}, h("b", {}, demo.name), h("span", {}, `${when(demo.time)} · ${i18n.size(demo.size)}`)),
      h(
        "div",
        { class: "actions" },
        demo.playable &&
          button({
            label: app.text("demos.watch"),
            icon: "play",
            small: true,
            disabled: !app.canPlay(game),
            onClick: () => void app.play(game, null, false, null, { demo: demo.name }),
          }),
        button({
          label: app.text("expert.show"),
          small: true,
          onClick: () => void commands.showDemo(game, demo.name).catch((thrown) => toast(app.errorText(thrown))),
        }),
      ),
    );
  const draw = (demos: Demo[], all: boolean) => {
    const shown = all ? demos : demos.slice(0, FIRST);
    const more = demos.length - shown.length;
    rows.replaceChildren(
      ...(demos.length ? shown.map(row) : [h("p", { class: "note" }, app.text("demos.none"))]),
      more > 0
        ? h(
            "div",
            { class: "row" },
            button({
              label: app.text("demos.more", { count: String(more) }),
              small: true,
              onClick: () => draw(demos, true),
            }),
          )
        : "",
    );
  };
  void commands.demos(game).then(
    (demos) => draw(demos ?? [], false),
    (thrown) => rows.replaceChildren(h("p", { class: "note" }, app.errorText(thrown))),
  );
  return rows;
}
