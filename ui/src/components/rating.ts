// SPDX-License-Identifier: GPL-3.0-only

// How well a version runs on this system: a small sign in the colour of the
// rating and the word. What is known comes from the core, see
// crates/core/src/ratings.rs.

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

/** Everything about it, for the little note that shows when asked. */
function details(app: App, rated: Rated): string {
  return [
    // What was not measured does not claim how it runs.
    !rated.judged && app.text(`rating.${rated.rating}.text`),
    rated.note && app.text(`rating.note.${rated.note}`),
    app.text(rated.judged ? "rating.judged" : rated.in_match ? "rating.match" : "rating.menu"),
  ].filter(Boolean).join("\n");
}

/** What does not stay open says so: the word alone would look as if it could
 *  be played. */
const falls = (app: App, rated: Rated): string =>
  rated.note === "falls-over" ? app.text("rating.crashes") : rated.note === "may-fall-over" ? app.text("rating.may-crash") : "";

/** In a few words, for a list: "Nicht empfohlen · Stürzt ab". */
export const ratingText = (app: App, rated: Rated): string =>
  [app.text(`rating.${rated.rating}`), falls(app, rated)].filter(Boolean).join(" · ");

/** The sign alone. */
export const ratingSign = (rated: Rated): HTMLElement =>
  h("i", { class: `rating-sign ${rated.rating}`, "aria-hidden": "true" });

/** The line for what is a game of its own on the page of another. */
export function extraRating(app: App, extra: Extra, name: string): HTMLElement | null {
  const rated = app.start.ratings.find(({ title }) => title === extra);
  return rated ? h(
    "p",
    { class: "rating", tip: app.text(rated.judged ? "rating.judged" : `rating.${rated.rating}.text`), tabindex: "0" },
    ratingSign(rated),
    h("b", {}, `${name}: ${app.text(`rating.${rated.rating}`)}`),
  ) : null;
}

/** The line on a game's card. Says so when nobody has tried it here yet. */
export function ratingLine(app: App, game: Game): HTMLElement {
  const rated = ratingOf(app, game);
  if (!rated) return h("p", { class: "rating none" }, h("i", { class: "rating-sign" }), app.text("rating.none"));
  const crashes = falls(app, rated);
  return h(
    "p",
    { class: "rating", tip: details(app, rated), tabindex: "0" },
    ratingSign(rated),
    h("b", {}, app.text(`rating.${rated.rating}`)),
    crashes && h("span", {}, crashes),
    rated.recommended && h("em", {}, icon("star", 12), app.text("rating.recommended")),
  );
}
