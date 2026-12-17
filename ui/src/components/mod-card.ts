// SPDX-License-Identifier: GPL-3.0-only

// One mod as a card: its picture, what it is, and how it stands with it on
// this computer.
//
// Pictures are shown whole and in their own shape: never cut, never blown up
// beyond a touch. What has no picture, or only a stamp of one, gets no
// made-up picture either; its card is plain type.

import type { App } from "../app.ts";
import { artAddress } from "../core/bridge.ts";
import type { ModEntry } from "../core/types.ts";
import { KINDS, percentOf, yearOf } from "../data/mods.ts";
import { css, h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { ownedFrom } from "./mod-work.ts";

/** Pictures already asked for, by name. Kept while Deck16 runs. */
const pictures = new Map<string, Promise<HTMLImageElement>>();

/** Gets a picture of the archive ready, once; later asks are answered at once. */
export function loadModPicture(name: string): Promise<HTMLImageElement> {
  const before = pictures.get(name);
  if (before) return before;
  const image = new Image();
  image.decoding = "async";
  image.src = artAddress(`vault/mods/${name}`);
  const ready = image.decode().then(() => image);
  pictures.set(name, ready);
  ready.catch(() => pictures.delete(name));
  return ready;
}

/** Fetches pictures ahead, a few at a time, so they are there when looked at. */
export function warmModPictures(names: readonly string[]): void {
  const waiting = names.filter((name) => !pictures.has(name));
  const next = () => {
    const name = waiting.shift();
    if (name) void loadModPicture(name).catch(() => {}).finally(next);
  };
  for (let i = 0; i < 4; i += 1) next();
}

/**
 * The picture in its own shape, at most as wide as it really is. `least` is
 * the width below which it is only a stamp and stays away; `gone` is told
 * then, or when there is none.
 */
export function modImage(name: string | undefined, least: number, gone: () => void): HTMLElement {
  const frame = h("div", { class: "mod-image waiting", "aria-hidden": "true" });
  if (!name) {
    queueMicrotask(gone);
    return frame;
  }
  loadModPicture(name).then(
    (loaded) => {
      if (loaded.naturalWidth < least) return gone();
      const image = h("img", { src: loaded.src, alt: "", draggable: "false" });
      css(frame, {
        "aspect-ratio": `${loaded.naturalWidth} / ${loaded.naturalHeight}`,
        "max-width": `${loaded.naturalWidth}px`,
      });
      frame.classList.remove("waiting");
      frame.replaceChildren(image);
    },
    gone,
  );
  return frame;
}

/** The game a page of the archive belongs to. */
const GAME_OF_PAGE: [string, string][] = [
  ["unreal-tournament-2004/", "ut2004"],
  ["unreal-tournament-2003/", "ut2003"],
  ["unreal-tournament/", "ut99"],
  ["unreal/", "unreal"],
];

/**
 * In place of a picture there is none of: the logo of its game, quiet in
 * the middle, and its name below it.
 */
export function modPlate(app: App, entry: ModEntry): HTMLElement {
  const game = GAME_OF_PAGE.find(([start]) => entry.page.startsWith(start))?.[1];
  const logo = app.picture(app.games.find(({ id }) => id === game)?.look.logo);
  return h(
    "div",
    { class: "mod-plate", "aria-hidden": "true" },
    logo ? h("img", { src: logo, alt: "", draggable: "false" }) : null,
    h("span", {}, entry.name),
  );
}

/** Below this width a picture is too small for a card. */
export const CARD_LEAST = 236;

/** "Map · 2002 · Cliff", as far as the archive knows. */
export const about = (app: App, entry: ModEntry): string =>
  [app.text(KINDS[entry.kind].one), yearOf(entry), /^unknown$/i.test(entry.author) ? "" : entry.author]
    .filter(Boolean)
    .join(" · ");

/** In one word how it stands with a mod here, or nothing. */
export function standing(app: App, page: string): string {
  const coming = app.state.fetching[page];
  if (coming) {
    const percent = percentOf(coming);
    return percent === null ? app.text("mods.coming") : `${percent} %`;
  }
  const mod = ownedFrom(app, page);
  return mod ? app.text(mod.on ? "mods.on" : "mods.off") : "";
}

export interface Card {
  element: HTMLElement;
  page: string;
  update: () => void;
}

/** `note`: something worth more than what it is, such as who plays it. */
export function modCard(app: App, entry: ModEntry, open: () => void, note?: string): Card {
  const sign = h("span", { class: "mod-sign" });
  const bar = h("i", { class: "mod-bar", "aria-hidden": "true" });
  const element = h("button", { type: "button", class: `mod-card ${entry.kind}`, on: { click: open } });
  const picture = modImage(entry.picture, CARD_LEAST, () => {
    picture.replaceWith(modPlate(app, entry));
    element.classList.add("plain");
  });
  element.append(
    picture,
    ...(entry.adult ? [h("span", { class: "mod-adult", title: app.text("mods.adultTip") }, "18+")] : []),
    h("span", { class: "mod-kind" }, note ? h("em", {}, note) : about(app, entry)),
    h("b", {}, entry.name),
    sign,
    bar,
  );
  const update = () => {
    const { page } = entry;
    const coming = app.state.fetching[page];
    const text = standing(app, page);
    const on = !coming && ownedFrom(app, page)?.on === true;
    sign.hidden = !text;
    sign.className = `mod-sign${on ? " on" : ""}`;
    sign.replaceChildren(...(on ? [icon("ok", 11)] : []), text);
    bar.hidden = !coming;
    css(bar, { transform: `scaleX(${(coming ? (percentOf(coming) ?? 0) : 0) / 100})` });
  };
  update();
  return { element, page: entry.page, update };
}
