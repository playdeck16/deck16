// SPDX-License-Identifier: GPL-3.0-only

// How well a version runs on this system: a small sign in the colour of the
// rating, the word, and how many pictures a second were seen. What is known
// comes from the core, see crates/core/src/ratings.rs.

import type { App } from "../app.ts";
import type { Extra, Rated } from "../core/types.ts";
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

/** The numbers. What does not stay open says so beside them: they alone
 *  would look as if it could be played. */
function pictures(app: App, rated: Rated): string {
  const numbers = counts(app, rated);
  return numbers && rated.note === "falls-over" ? app.text("rating.crashes", { numbers }) : numbers;
}

function counts(app: App, { fps, size }: Rated): string {
  if (!fps) return "";
  const [fewest, most] = fps;
  if (size && fewest !== most) return app.text("rating.byMap", { fewest, most });
  // Not held to a number of its own, it is what a match showed on the whole.
  if (most > 60 && fewest === most) return app.text("rating.around", { count: most });
  // One short of what it is held to is that number: nobody sees the one
  // picture. A wider span stays as it was measured.
  return most - fewest <= 1
    ? app.text("rating.fps", { count: most })
    : app.text("rating.between", { fewest, most });
}

/** What the numbers were counted on: a slower or a faster Mac shows others. */
function counted(app: App, { size }: Rated): string {
  if (!size) return app.text("rating.on");
  const [width, height] = size;
  return app.text("rating.onWithBots", { size: width === 1920 && height === 1080 ? "1080p" : `${width} × ${height}` });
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

/** The line for what is a game of its own on the page of another. It has no
 *  bots, so it does not say that it was counted with them. */
export function extraRating(app: App, extra: Extra, name: string): HTMLElement | null {
  const rated = app.start.ratings.find(({ title }) => title === extra);
  return rated ? h(
    "p",
    { class: "rating", tip: app.text(`rating.${rated.rating}.text`), tabindex: "0" },
    ratingSign(rated),
    h("b", {}, `${name}: ${app.text(`rating.${rated.rating}`)}`),
    h("span", {}, pictures(app, rated)),
    h("small", {}, app.text("rating.on")),
  ) : null;
}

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
    numbers && h("small", {}, counted(app, rated)),
    rated.recommended && h("em", {}, icon("star", 12), app.text("rating.recommended")),
  );
}
