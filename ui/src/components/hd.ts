// SPDX-License-Identifier: GPL-3.0-only

// "HD" beside "Play": a game drawn sharper than it came, or not. For a PC
// game that is better textures, which have to be fetched once; for a console
// game it is how finely the emulator draws. It counts from the next start.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

const pill = (app: App, on: boolean, tip: string, onClick: () => void): HTMLElement =>
  h(
    "button",
    {
      type: "button", class: `btn secondary hd${on ? " on" : ""}`, role: "switch",
      "aria-checked": String(on), "aria-label": app.text("hd.label"), tip, on: { click: onClick },
    },
    h("i", { "aria-hidden": "true" }),
    h("span", {}, "HD"),
  );

/** Puts the textures Deck16 can fetch by itself in line. */
export const fetchTextures = (app: App, game: string, size: number, then = () => {}): HTMLElement =>
  button({
    label: app.text("hd.fetch", { size: app.state.i18n.size(size) }),
    icon: "download",
    kind: "primary",
    small: true,
    disabled: Boolean(app.state.installing[game]),
    onClick: () => {
      then();
      app.install(game);
    },
  });

/** Where better textures come from that are not there yet. */
function askForTextures(app: App, game: string): void {
  const size = app.state.styles.games[game]!.hd_fetched;
  const makers = button({
    label: app.text("style.hdLink"), small: true, onClick: () => void app.openLink("unreal-hd-textures"),
  });
  const close: () => void = openDialog(
    app,
    app.text("hd.title", { game: app.nameOf(game) }),
    size ? h("p", { class: "lead" }, app.text("hd.text")) : null,
    size ? h("div", { class: "actions" }, fetchTextures(app, game, size, () => close())) : null,
    size ? h("h3", {}, app.text("hd.more")) : null,
    h("p", { class: size ? "note" : "lead" }, app.text("style.hdGet")),
    h("div", { class: "actions" }, makers),
  );
}

/** The switch of a game that is there, or nothing if it has none. */
export function hdSwitch(app: App, game: string): HTMLElement[] {
  const sharp = app.state.consoles[game]?.sharp;
  if (sharp !== undefined) {
    const tip = app.text(sharp ? "hd.consoleOn" : "hd.consoleOff");
    return [pill(app, sharp, tip, () => void app.chooseConsoleSharp(game, !sharp))];
  }
  const offer = app.state.styles.games[game];
  if (!offer?.hd_textures) return [];
  const { tuning, hd_ready } = offer;
  if (!hd_ready) return [pill(app, false, app.text("hd.get"), () => askForTextures(app, game))];
  // As it came, the game has its own textures.
  const on = tuning.hd_textures && app.styleOf(game) === "remastered";
  const change = () => {
    app.setTuning(game, { ...tuning, hd_textures: !on });
    if (!on) app.setStyle(game, "remastered");
  };
  return [pill(app, on, app.text(on ? "hd.on" : "hd.off"), change)];
}
