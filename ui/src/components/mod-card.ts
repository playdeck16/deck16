// SPDX-License-Identifier: GPL-3.0-only

// One mod as a card: its picture, what it is, and how it stands with it on
// this computer. What has no picture in the archive gets a made one.

import type { App } from "../app.ts";
import { artAddress } from "../core/bridge.ts";
import type { ModEntry } from "../core/types.ts";
import { KINDS, percentOf, yearOf } from "../data/mods.ts";
import { css, h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { ownedFrom } from "./mod-work.ts";

/** Its picture over a made one, which stays if there is none. */
export function modPicture(entry: ModEntry, picture = entry.picture): HTMLElement {
  const frame = h(
    "div",
    { class: `mod-picture ${entry.kind}`, "aria-hidden": "true" },
    h("span", {}, entry.name.replaceAll(/[_-]+/g, " ")),
  );
  if (picture) {
    const image = h("img", {
      src: artAddress(`vault/mods/${picture}`), alt: "", loading: "lazy", decoding: "async", draggable: "false",
      on: { load: () => image.classList.add("there"), error: () => image.remove() },
    });
    frame.append(image);
  }
  return frame;
}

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
  const element = h(
    "button",
    { type: "button", class: "mod-card", on: { click: open } },
    h("div", { class: "mod-frame" }, modPicture(entry), sign, bar),
    h("b", {}, entry.name),
    h("span", { class: "mod-about" }, note ? h("em", {}, note) : about(app, entry)),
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
