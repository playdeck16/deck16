// SPDX-License-Identifier: GPL-3.0-only

// Everything that came into the games from outside, seen as one: mods of
// every kind from the library, and the better textures. Each can be switched
// and removed by itself or together with others.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Mod, ModKind } from "../core/types.ts";
import { KINDS } from "../data/mods.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { refreshMods, switchMod } from "./mod-work.ts";
import { toast } from "./toast.ts";

export type BroughtKind = ModKind | "hd";

export interface Brought {
  key: string;
  game: string;
  kind: BroughtKind;
  name: string;
  on: boolean;
  /** Not known for better textures. */
  size: number | null;
  mod: Mod | null;
}

/** The kinds in the order they are shown in. */
export const BROUGHT_KINDS: readonly BroughtKind[] = [...(Object.keys(KINDS) as ModKind[]), "hd"];
export const kindName = (kind: BroughtKind): TextKey => (kind === "hd" ? "style.hd" : KINDS[kind].many);

export function textures(app: App, game: string): Brought | null {
  const offer = app.state.styles.games[game];
  if (!offer?.hd_ready || !offer.hd_removable) return null;
  return {
    key: `hd/${game}`, game, kind: "hd", name: app.text("style.hd"), on: offer.tuning.hd_textures, size: null, mod: null,
  };
}

/** What there is for one game, or for all of them, by name. */
export function broughtIn(app: App, games: readonly string[]): Brought[] {
  const mods = (app.state.mods?.mods ?? [])
    .filter((mod) => games.includes(mod.game))
    .map((mod): Brought => {
      const { id, game, kind, name, on, size } = mod;
      return { key: id, game, kind, name, on, size, mod };
    })
    // They are kept in the order they came: the newest is on top.
    .reverse();
  return [...mods, ...games.flatMap((game) => textures(app, game) ?? [])];
}

export async function switchBrought(app: App, { game, mod }: Brought, on: boolean): Promise<void> {
  if (mod) return switchMod(app, mod, on);
  const offer = app.state.styles.games[game];
  if (offer) app.setTuning(game, { ...offer.tuning, hd_textures: on });
}

/** Switches many, and says in the end which stayed off because of others. */
export async function switchMany(app: App, all: readonly Brought[], on: boolean): Promise<void> {
  const inTheWay: string[] = [];
  let failed: unknown = null;
  for (const one of all.filter((one) => one.on !== on)) {
    if (!one.mod) {
      await switchBrought(app, one, on);
      continue;
    }
    try {
      const { conflicts } = await commands.modSwitch(one.game, one.mod.id, on, false);
      if (conflicts.length > 0) inTheWay.push(one.name);
    } catch (thrown) {
      // Goes on: another may be for a game that is not open.
      failed ??= thrown;
    }
  }
  await refreshMods(app);
  if (failed !== null) toast(app.errorText(failed));
  else if (inTheWay.length > 0) toast(app.text("brought.inTheWay", { names: inTheWay.join(", ") }));
}

/** More names than this are only counted. */
const NAMED = 8;

/** Asks, and then takes them away for good. */
export function askToRemove(app: App, all: readonly Brought[], done?: () => void): void {
  const [first] = all;
  if (!first) return;
  const single = all.length === 1;
  const more = all.length - NAMED;
  const work = async () => {
    let failed: unknown = null;
    for (const { game, mod } of all) {
      try {
        if (mod) await commands.modRemove(game, mod.id);
        else await commands.removeHdTextures(game);
      } catch (thrown) {
        failed ??= thrown;
      }
    }
    await Promise.all([refreshMods(app), app.refreshStyles()]);
    close();
    if (failed !== null) toast(app.errorText(failed));
    done?.();
  };
  const close = openDialog(
    app,
    single
      ? app.text("mods.removeTitle", { name: first.name })
      : app.text("brought.removeTitle", { count: all.length }),
    h("p", { class: "lead" }, app.text(!single ? "brought.removeLead" : first.mod ? "mods.removeLead" : "style.hdRemove")),
    single
      ? null
      : h(
          "ul",
          { class: "brought-names" },
          ...all.slice(0, NAMED).map(({ name, game }) => h("li", {}, name, h("span", {}, app.nameOf(game)))),
          more > 0 && h("li", { class: "more" }, app.text("brought.andMore", { count: more })),
        ),
    h(
      "div",
      { class: "find-buttons" },
      button({ label: app.text("mods.remove"), icon: "trash", kind: "danger", onClick: work }),
      button({ label: app.text("install.cancel"), onClick: () => close() }),
    ),
  );
}

/** On or off with one touch. */
export function broughtSwitch(app: App, one: Brought): HTMLButtonElement {
  const toggle = h(
    "button",
    {
      type: "button", class: "switch", role: "switch", "aria-checked": String(one.on),
      "aria-label": one.name, tip: app.text(one.on ? "mods.switchOff" : "mods.switchOn"),
      on: {
        click: () => {
          if (toggle.classList.contains("busy")) return;
          toggle.classList.add("busy");
          void switchBrought(app, one, !one.on).finally(() => toggle.classList.remove("busy"));
        },
      },
    },
    h("i", {}),
  ) as HTMLButtonElement;
  return toggle;
}
