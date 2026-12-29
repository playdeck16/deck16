// SPDX-License-Identifier: GPL-3.0-only

// How fast a game runs here: one click starts it in a scene that is the same
// every time, counts its pictures and ends it. What was measured stays, so
// that a change in the settings can be compared.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Measured } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";

/** The games with such a scene. */
export const MEASURE_GAMES: readonly string[] = ["ut99", "ut2004"];

export function measureRows(app: App, game: string): HTMLElement {
  const { i18n } = app.state;
  const when = (time: number) =>
    new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium", timeStyle: "short" }).format(time * 1000);
  const start = h(
    "div",
    { class: "row" },
    h("div", {}, h("b", {}, app.text("measure.start")), h("span", {}, app.text("measure.startText"))),
    button({
      label: app.text("measure.button"),
      small: true,
      disabled: !app.canPlay(game),
      onClick: () => void app.play(game, null, false, null, { measure: true }),
    }),
  );
  const row = ({ time, remastered, average, low }: Measured) =>
    h(
      "div",
      { class: "row" },
      h(
        "div",
        {},
        h("b", {}, app.text("measure.fps", { count: String(Math.round(average)) })),
        h("span", {}, app.text("measure.low", { count: String(Math.round(low)) })),
      ),
      h(
        "span",
        { class: "note" },
        [when(time), app.state.styles.games[game] && (remastered ? "Remastered" : app.text("style.original"))]
          .filter(Boolean)
          .join(" · "),
      ),
    );
  const rows = h("div", { class: "glass rows" }, start);
  void commands.measured(game).then(
    (all) => rows.replaceChildren(start, ...(all ?? []).map(row)),
    (thrown) => rows.append(h("p", { class: "note" }, app.errorText(thrown))),
  );
  return rows;
}
