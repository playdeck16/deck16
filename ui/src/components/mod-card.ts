// SPDX-License-Identifier: GPL-3.0-only

// One mod as a card: its picture, what it is, and how it stands with it on
// this computer.
//
// All cards are the same size and their pictures fill the same frame: what
// is about as wide as the frame fills it, anything else stands whole before a
// blurred copy of itself. What has no picture, or only a stamp of one, gets
// the logo of its game. On a page of its own a picture keeps its own shape.

import type { App } from "../app.ts";
import { artAddress } from "../core/bridge.ts";
import type { ModEntry } from "../core/types.ts";
import { KINDS, percentOf, yearOf } from "../data/mods.ts";
import { css, h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { askToRemove, broughtIn, broughtSwitch } from "./brought.ts";
import { ownedFrom } from "./mod-work.ts";

/** Small pictures already asked for, by name. Kept while Deck16 runs. */
const pictures = new Map<string, Promise<HTMLImageElement>>();

function load(name: string): Promise<HTMLImageElement> {
  const image = new Image();
  image.decoding = "async";
  image.src = artAddress(`vault/mods/${name}`);
  return image.decode().then(() => image);
}

/**
 * Gets a picture of the archive ready. `small` is the one for a card: the
 * core makes it once, and it stays at hand. The large ones are the original
 * files; held on to, a few dozen of them fill the memory.
 */
export function loadModPicture(name: string, small = false): Promise<HTMLImageElement> {
  if (!small) return load(name);
  const before = pictures.get(name);
  if (before) return before;
  const ready = load(`${name}/small`);
  pictures.set(name, ready);
  ready.catch(() => pictures.delete(name));
  return ready;
}

/** Fetches small pictures ahead, a few at a time, so they are there when looked at. */
export function warmModPictures(names: readonly string[]): void {
  const waiting = names.filter((name) => !pictures.has(name));
  const next = () => {
    const name = waiting.shift();
    if (name) void loadModPicture(name, true).catch(() => {}).finally(next);
  };
  for (let i = 0; i < 4; i += 1) next();
}

/**
 * The picture in its own shape, at most as wide as it really is. `least` is
 * the width below which it is only a stamp and stays away; `gone` is told
 * then, or when there is none. `small`: the one for a card is enough.
 */
export function modImage(name: string | undefined, least: number, gone: () => void, small = false): HTMLElement {
  const frame = h("div", { class: "mod-image waiting", "aria-hidden": "true" });
  if (!name) {
    queueMicrotask(gone);
    return frame;
  }
  loadModPicture(name, small).then(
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
  ["cc/", "ut4"],
  ["gh/", "ut4"],
  ["unreal-tournament-3/", "ut3"],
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
  const game = entry.game ?? GAME_OF_PAGE.find(([start]) => entry.page.startsWith(start))?.[1];
  const logo = app.picture(app.games.find(({ id }) => id === game)?.look.logo);
  return h(
    "div",
    { class: "mod-plate", "aria-hidden": "true" },
    logo ? h("img", { src: logo, alt: "", draggable: "false" }) : h("span", {}, entry.name),
  );
}

/** Below this width a picture is too small for a card. */
const CARD_LEAST = 160;
/** Shapes between these fill the frame of a card and lose only a little. */
const FILLS: readonly [number, number] = [1.25, 2.05];

/** The picture of a card: always the same frame. */
export function modPicture(app: App, entry: ModEntry, name: string | undefined = entry.picture): HTMLElement {
  const frame = h("div", { class: "mod-frame waiting", "aria-hidden": "true" });
  const none = () => frame.replaceWith(modPlate(app, entry));
  if (!name) return modPlate(app, entry);
  loadModPicture(name, true).then((loaded) => {
    if (loaded.naturalWidth < CARD_LEAST) return none();
    const shape = loaded.naturalWidth / loaded.naturalHeight;
    const copy = (kind: string) => h("img", { class: kind, src: loaded.src, alt: "", draggable: "false" });
    const fills = shape >= FILLS[0] && shape <= FILLS[1];
    frame.classList.remove("waiting");
    frame.replaceChildren(...(fills ? [copy("fills")] : [copy("behind"), copy("whole")]));
  }, none);
  return frame;
}

/** "2002 · Cliff", as far as the archive knows. */
export const by = (entry: ModEntry): string =>
  [yearOf(entry), /^unknown$/i.test(entry.author) ? "" : entry.author].filter(Boolean).join(" · ");

/** "Map · 2002 · Cliff", as far as the archive knows. */
export const about = (app: App, entry: ModEntry): string =>
  [app.text(KINDS[entry.kind].one), by(entry)].filter(Boolean).join(" · ");

export interface Card {
  element: HTMLElement;
  page: string;
  update: () => void;
}

/** `note`: something worth more than what it is, such as who plays it. */
export function modCard(app: App, entry: ModEntry, open: () => void, note?: string): Card {
  const sign = h("span", { class: "mod-sign" });
  const bar = h("i", { class: "mod-bar", "aria-hidden": "true" });
  const card = h("button", { type: "button", class: `mod-card ${entry.kind}`, on: { click: open } });
  card.append(
    modPicture(app, entry),
    ...(entry.adult ? [h("span", { class: "mod-adult", title: app.text("mods.adultTip") }, "18+")] : []),
    h("b", { title: entry.name }, entry.name),
    h("span", { class: "mod-kind" }, note ? h("em", {}, note) : about(app, entry)),
    sign,
    bar,
  );
  // What is here already is switched and removed right on its picture.
  const quick = h("div", { class: "mod-quick" });
  const element = h("div", { class: "mod-tile" }, card, quick);
  let drawn = "";
  const update = () => {
    const { page } = entry;
    const coming = app.state.fetching[page];
    const mod = coming ? undefined : ownedFrom(app, page);
    const percent = coming ? percentOf(coming) : null;
    const text = !coming ? "" : percent === null ? app.text("mods.coming") : `${percent} %`;
    sign.hidden = !text;
    sign.replaceChildren(text);
    quick.hidden = !mod;
    const now = mod ? `${mod.id} ${mod.on}` : "";
    if (now !== drawn) {
      drawn = now;
      const one = mod && broughtIn(app, [mod.game]).find(({ key }) => key === mod.id);
      quick.replaceChildren(
        ...(one
          ? [
              h(
                "button",
                {
                  type: "button", class: "quiet", "aria-label": `${app.text("mods.remove")}: ${one.name}`, tip: app.text("mods.remove"),
                  on: { click: () => askToRemove(app, [one]) },
                },
                icon("trash", 15),
              ),
              broughtSwitch(app, one),
            ]
          : []),
      );
    }
    bar.hidden = !coming;
    css(bar, { transform: `scaleX(${(percent ?? 0) / 100})` });
  };
  update();
  return { element, page: entry.page, update };
}
