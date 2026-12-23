// SPDX-License-Identifier: GPL-3.0-only

// A mod is about to start, and packages it was made with are not there. The
// game would end with an error or stay black, so they are fetched first.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { ModBringer } from "../core/types.ts";
import { percentOf } from "../data/mods.ts";
import { css, h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { type Dialog, openWorkDialog } from "./dialog.ts";
import { fetchMod, refreshMods } from "./mod-work.ts";

/** Fetches one and shows how far it is. Whether the start may go on, or
 *  `null` if it could not be had. */
async function fetchPart(app: App, game: string, name: string, { entry, sha1 }: ModBringer): Promise<boolean | null> {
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
    h("div", { class: "find-buttons" }, button({ label: app.text("install.cancel"), onClick: stop })),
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
    else if (await fetchMod(app, game, entry, sha1)) return true;
  } finally {
    quiet();
    dialog.close();
  }
  if (stopped) return false;
  const here = app.state.mods?.mods.find(({ id }) => id === sha1);
  // In the library and still off: it stands against another one, and that
  // question is open now.
  return here ? here.on : null;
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

/** Says what is missing and nobody has. Answers whether to start anyway. */
const askWithout = (app: App, name: string, missing: string[]): Promise<boolean> =>
  new Promise((resolve) => {
    let start = false;
    const dialog: Dialog = openWorkDialog(
      app,
      app.text("modParts.noneTitle"),
      { closed: () => resolve(start) },
      h("p", { class: "lead" }, app.text("modParts.noneLead", { name, names: missing.join(", ") })),
      h(
        "div",
        { class: "actions" },
        button({ label: app.text("modParts.leave"), kind: "primary", onClick: () => dialog.close() }),
        button({
          label: app.text("modParts.anyway"),
          onClick: () => {
            start = true;
            dialog.close();
          },
        }),
      ),
    );
  });

/** Gets what a start on this map, or of this mod, would miss. Answers
 *  whether to go on with it. */
export async function completeMods(app: App, game: string, first: commands.First): Promise<boolean> {
  const { own, map } = first;
  if (!own && !map) return true;
  const ours = app.state.mods?.mods.filter((mod) => mod.game === game && mod.on) ?? [];
  const mod = ours.find(({ id, maps }) => id === own || (map && maps.includes(map.map)));
  const name = mod?.name ?? app.nameOf(game);
  const tried = new Set<string>();
  for (;;) {
    // Not knowing is no reason to hold anybody up.
    const missing = await commands.modLacks(game, own ?? null, map?.map ?? null).catch(() => []);
    if (missing.length === 0) return true;
    const from = await commands.modsBringing(game, missing).catch(() => []);
    const next = from.find(({ sha1 }) => !tried.has(sha1));
    if (!next) return askWithout(app, name, missing);
    tried.add(next.sha1);
    const owned = app.state.mods?.mods.find(({ id }) => id === next.sha1);
    if (owned && !owned.on) {
      // Fetched once and switched off: it only has to go on again.
      const outcome = await commands.modSwitch(game, owned.id, true, false).catch(() => null);
      await refreshMods(app);
      if (outcome?.conflicts.length === 0) continue;
    }
    if ((await fetchPart(app, game, name, next)) === false) return false;
  }
}
