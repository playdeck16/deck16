// SPDX-License-Identifier: GPL-3.0-only

// How well a version runs on this system: a small sign in the colour of the
// rating, the word, and how many pictures a second were seen. What is known
// comes from the core, see crates/core/src/ratings.rs.

import type { App } from "../app.ts";
import type { Rated } from "../core/types.ts";
import type { Game } from "../data/games.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

/** The rating of the way a version is played here, if it was tried. */
export function ratingOf(app: App, game: Game): Rated | undefined {
  const rated = app.start.ratings.filter(({ title }) => title === game.id);
  const title = app.state.consoles[game.id];
  // A console game can be here as its port or in the emulator.
  const emulated = rated.find(({ port }) => !port);
  return title && !title.port ? emulated : (rated.find(({ port }) => port) ?? emulated);
}

function pictures(app: App, { fps }: Rated): string {
  if (!fps) return "";
  const [fewest, most] = fps;
  // Held to the screen, nobody sees how many more there could be.
  if (fewest > 60) return app.text("rating.over", { count: 60 });
  // One short of what it is held to is that number: nobody sees the one
  // picture. A wider span stays as it was measured.
  return most - fewest <= 1
    ? app.text("rating.fps", { count: most })
    : app.text("rating.between", { fewest, most });
}

/** Everything about it, for the little note that shows when asked. */
function details(app: App, rated: Rated): string {
  return [
    app.text(`rating.${rated.rating}.text`),
    rated.note && app.text(`rating.note.${rated.note}`),
    app.text(rated.in_match ? "rating.match" : "rating.menu"),
  ].filter(Boolean).join("\n");
}

/** In a few words, for a list: "Sehr gut · 50 FPS". */
export const ratingText = (app: App, rated: Rated): string =>
  [app.text(`rating.${rated.rating}`), pictures(app, rated)].filter(Boolean).join(" · ");

/** The sign alone. */
export const ratingSign = (rated: Rated): HTMLElement =>
  h("i", { class: `rating-sign ${rated.rating}`, "aria-hidden": "true" });

/** The line on a game's card. Says so when nobody has tried it here yet. */
export function ratingLine(app: App, game: Game): HTMLElement {
  const rated = ratingOf(app, game);
  if (!rated) return h("p", { class: "rating none" }, h("i", { class: "rating-sign" }), app.text("rating.none"));
  const numbers = pictures(app, rated);
  return h(
    "p",
    { class: "rating", tip: details(app, rated), tabindex: "0" },
    ratingSign(rated),
    h("b", {}, app.text(`rating.${rated.rating}`)),
    numbers && h("span", {}, numbers),
    // A slower or a faster Mac shows other numbers.
    numbers && h("small", {}, app.text("rating.on")),
    rated.recommended && h("em", {}, icon("star", 12), app.text("rating.recommended")),
  );
}
