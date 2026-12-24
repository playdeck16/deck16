// SPDX-License-Identifier: GPL-3.0-only

// A mod is about to start, and packages it was made with are not there. The
// game would end with an error or stay black, so they are fetched first.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { ModBringer } from "../core/types.ts";
import { lackingMod, nobodyBrings, partNames, percentOf } from "../data/mods.ts";
import { css, h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { type Dialog, openWorkDialog } from "./dialog.ts";
import { fetchMod, refreshMods } from "./mod-work.ts";

/** What became of one: it is on, the user stopped it, a question about it is
 *  open, or it could not be had. */
type Outcome = "on" | "stopped" | "asked" | "none";

/** What the user did not want to wait for when the game was to open in its
 *  menu. It is not asked again on such a start while the app runs. */
const declined = new Set<string>();
/** What nobody has and the user was told of on such a start, likewise. */
const told = new Set<string>();

/** Fetches one and shows how far it is. `goesOn`: the game starts without it
 *  too, and the button says so. */
async function fetchPart(
  app: App, game: string, name: string, { entry, sha1 }: ModBringer, goesOn: boolean,
): Promise<Outcome> {
  const { page } = entry;
  let stopped = false;
  const stop = () => {
    stopped = true;
    void commands.cancelMod(page);
  };
  const line = h("p", { class: "find-progress", role: "status" }, app.text("mods.stepAsk"));
  const fill = h("div", {});
  const dialog = openWorkDialog(
    app,
    app.text("modParts.title"),
    { leave: () => (stop(), false) },
    h("p", { class: "lead" }, app.text("modParts.lead", { name, mod: entry.name })),
    h("div", { class: "install-bar" }, fill),
    line,
    h("div", { class: "find-buttons" }, button({ label: app.text(goesOn ? "modParts.without" : "install.cancel"), onClick: stop })),
  );
  const steps = { ask: "mods.stepAsk", load: "mods.stepLoad", unpack: "mods.stepUnpack", place: "mods.stepPlace" } as const;
  const draw = () => {
    const now = app.state.fetching[page];
    if (!now) return;
    const { i18n } = app.state;
    css(fill, { transform: `scaleX(${(percentOf(now) ?? 0) / 100})` });
    const amount = now.step === "load" && now.total > 0
      ? ` · ${app.text("install.amount", { done: i18n.size(now.done), total: i18n.size(now.total) })}`
      : "";
    line.textContent = app.text(steps[now.step]) + amount;
  };
  const quiet = app.store.subscribe((_, changed) => changed.has("fetching") && draw());
  try {
    // Someone else may be at it already: then it is theirs to finish.
    if (app.state.fetching[page]) await gone(app, page, () => stopped);
    else if (await fetchMod(app, game, entry, sha1)) return "on";
  } finally {
    quiet();
    dialog.close();
  }
  if (stopped) return "stopped";
  const here = app.state.mods?.mods.find(({ id }) => id === sha1);
  // In the library and still off: it stands against another one, and that
  // question is open now.
  return !here ? "none" : here.on ? "on" : "asked";
}

/** Waits until something that is being fetched is there or given up. */
const gone = (app: App, page: string, stopped: () => boolean): Promise<void> =>
  new Promise((resolve) => {
    const end = app.store.subscribe(({ fetching }) => {
      if (fetching[page] && !stopped()) return;
      end();
      resolve();
    });
  });

/** Says what is missing and nobody has, of a mod that has just come. Answers
 *  whether to take back that it came. */
export function tellMissing(app: App, name: string, missing: string[]): Promise<boolean> {
  return new Promise((resolve) => {
    let back = false;
    const dialog: Dialog = openWorkDialog(
      app,
      app.text("modParts.noneTitle"),
      { closed: () => resolve(back) },
      h("p", { class: "lead" }, app.text("modParts.noneLead", { name, names: partNames(missing) })),
      h(
        "div",
        { class: "actions" },
        button({ label: app.text("common.close"), kind: "primary", onClick: () => dialog.close() }),
        button({
          label: app.text("finds.undo"),
          onClick: () => {
            back = true;
            dialog.close();
          },
        }),
      ),
    );
  });
}

/** Says what is missing and nobody has. Answers whether to start anyway. */
const askWithout = (app: App, name: string, missing: string[], inMenu: boolean): Promise<boolean> =>
  new Promise((resolve) => {
    let start = false;
    const dialog: Dialog = openWorkDialog(
      app,
      app.text("modParts.noneTitle"),
      { closed: () => resolve(start) },
      h("p", { class: "lead" }, app.text("modParts.noneLead", { name, names: partNames(missing) })),
      h(
        "div",
        { class: "actions" },
        button({ label: app.text("modParts.leave"), kind: "primary", onClick: () => dialog.close() }),
        button({
          label: app.text(inMenu ? "modParts.without" : "modParts.anyway"),
          onClick: () => {
            start = true;
            dialog.close();
          },
        }),
      ),
    );
  });

/** Gets what a start on this map, of this mod or in the menu of the game
 *  would miss. Answers whether to go on with it. On the way to the menu each
 *  thing is said once while the app runs: what the user can do without there
 *  is left out of that start by the core, as far as it can be. */
export async function completeMods(app: App, game: string, first: commands.First): Promise<boolean> {
  const { own, map } = first;
  const inMenu = !own && !map;
  const tried = new Set<string>();
  for (;;) {
    // Not knowing is no reason to hold anybody up.
    const missing: string[] = await commands.modLacks(game, own ?? null, map ?? null).catch(() => []);
    if (missing.length === 0) return true;
    // Nobody may have looked at the mods yet.
    if (!app.state.mods) await refreshMods(app);
    const ours = app.state.mods?.mods.filter((mod) => mod.game === game && mod.on) ?? [];
    const name = lackingMod(ours, missing, first)?.name ?? app.nameOf(game);
    const from = await commands.modsBringing(game, missing).catch(() => []);
    const next = from.find(({ sha1 }) => !tried.has(sha1) && !(inMenu && declined.has(sha1)));
    if (!next) {
      const open = inMenu ? nobodyBrings(missing, from, declined).filter((one) => !told.has(one)) : missing;
      if (open.length === 0) return true;
      const goesOn = await askWithout(app, name, open, inMenu);
      if (goesOn && inMenu) open.forEach((one) => told.add(one));
      return goesOn;
    }
    tried.add(next.sha1);
    const owned = app.state.mods?.mods.find(({ id }) => id === next.sha1);
    if (owned && !owned.on) {
      // Fetched once and switched off: it only has to go on again.
      const outcome = await commands.modSwitch(game, owned.id, true, false).catch(() => null);
      await refreshMods(app);
      if (outcome?.conflicts.length === 0) continue;
      // It stands against another one: known since it was fetched, and no
      // reason to ask at every start.
      if (inMenu) {
        declined.add(next.sha1);
        continue;
      }
    }
    const became = await fetchPart(app, game, name, next, inMenu);
    if (became === "asked") return false;
    if (became === "stopped") {
      if (inMenu) declined.add(next.sha1);
      return inMenu;
    }
  }
}
