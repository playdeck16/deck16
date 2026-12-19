// SPDX-License-Identifier: GPL-3.0-only

// What can be done with mods: fetch, switch, remove, start. The state is
// the app's; every page that shows mods is told when something changes.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Mod, ModBringer, ModEntry, ModOutcome } from "../core/types.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

const say = (app: App, thrown: unknown) => toast(app.errorText(thrown));

export async function refreshMods(app: App): Promise<void> {
  try {
    const mods = await commands.modsLibrary();
    if (JSON.stringify(mods) !== JSON.stringify(app.state.mods)) app.store.set({ mods });
  } catch (thrown) {
    say(app, thrown);
  }
}

/** What the library has from this page of the archive, the one that is on
 *  before one that is off. */
export function ownedFrom(app: App, page: string): Mod | undefined {
  const all = app.state.mods?.mods.filter((mod) => mod.page === page) ?? [];
  return all.find((mod) => mod.on) ?? all[0];
}

/** Asks what to do when two mods bring the same file in two versions. */
function askToReplace(app: App, mod: Mod, { conflicts }: ModOutcome): void {
  const close = openDialog(
    app,
    app.text("mods.conflict"),
    h("p", { class: "lead" }, app.text("mods.conflictLead", { name: mod.name })),
    h(
      "ul",
      { class: "remove-ways" },
      ...conflicts.map(({ name, files }) =>
        h("li", {}, h("b", {}, name), h("span", {}, [...files.slice(0, 4), ...(files.length > 4 ? ["…"] : [])].join(", "))),
      ),
    ),
    h(
      "div",
      { class: "find-buttons" },
      button({
        label: app.text("mods.conflictSwap", { name: mod.name }),
        kind: "primary",
        onClick: () => {
          close();
          return switchMod(app, mod, true, true);
        },
      }),
      button({ label: app.text("mods.conflictLeave"), onClick: () => close() }),
    ),
  );
}

export async function switchMod(app: App, mod: Mod, on: boolean, replace = false): Promise<void> {
  try {
    const outcome = await commands.modSwitch(mod.game, mod.id, on, replace);
    await refreshMods(app);
    if (outcome.conflicts.length > 0) askToReplace(app, mod, outcome);
  } catch (thrown) {
    say(app, thrown);
    await refreshMods(app);
  }
}

/** Fetches something from the archive and switches it on. */
export async function fetchMod(app: App, game: string, entry: ModEntry, sha1: string | null = null): Promise<boolean> {
  const { page, name } = entry;
  if (app.state.fetching[page]) return false;
  const note = (change: object | null) => {
    const { [page]: _, ...others } = app.state.fetching;
    app.store.set({ fetching: change ? { ...others, [page]: { step: "ask", done: 0, total: 0, ...change } } : others });
  };
  note({});
  try {
    const outcome = await commands.modFetch(game, entry, sha1, (progress) => {
      if (app.state.fetching[page]) note(progress);
    });
    await refreshMods(app);
    note(null);
    const mod = app.state.mods?.mods.find(({ id }) => id === outcome.id);
    if (mod && outcome.conflicts.length > 0) askToReplace(app, mod, outcome);
    else toast(app.text(mod?.on ? "mods.nowOn" : "mods.nowKept", { name }));
    return mod?.on === true;
  } catch (thrown) {
    note(null);
    // Stopped by the user: they know.
    if (commands.asErrorInfo(thrown).code !== "install-cancelled") say(app, thrown);
    return false;
  }
}

const bringers = new Map<string, ModBringer[]>();

/** The mods that bring what this one lacks. Asked for once, `later` tells
 *  when the answer is there; until then there is none. */
export function bringersOf(app: App, mod: Mod, later: () => void): ModBringer[] {
  if (!mod.on || mod.needs.length === 0) return [];
  const asked = JSON.stringify([mod.game, mod.needs]);
  const known = bringers.get(asked);
  if (known) return known;
  bringers.set(asked, []);
  commands.modsBringing(mod.game, mod.needs).then(
    (found) => {
      bringers.set(asked, found);
      if (found.length > 0) later();
    },
    (thrown) => say(app, thrown),
  );
  return [];
}

/** Fetches what a mod lacks. Each may bring more than it was chosen for, so
 *  it is looked at again after every one. */
export async function fetchMissing(app: App, { id, game }: Mod): Promise<void> {
  const tried = new Set<string>();
  for (;;) {
    const needs = app.state.mods?.mods.find((mod) => mod.id === id)?.needs ?? [];
    if (needs.length === 0) return;
    const next = (await commands.modsBringing(game, needs).catch(() => [])).find(({ sha1 }) => !tried.has(sha1));
    if (!next) return;
    tried.add(next.sha1);
    if (!(await fetchMod(app, game, next.entry, next.sha1))) return;
  }
}

export function askToRemoveMod(app: App, mod: Mod): void {
  const close = openDialog(
    app,
    app.text("mods.removeTitle", { name: mod.name }),
    h("p", { class: "lead" }, app.text("mods.removeLead")),
    h(
      "div",
      { class: "find-buttons" },
      button({
        label: app.text("mods.remove"),
        kind: "danger",
        onClick: async () => {
          try {
            await commands.modRemove(mod.game, mod.id);
            close();
          } catch (thrown) {
            say(app, thrown);
          }
          await refreshMods(app);
        },
      }),
      button({ label: app.text("install.cancel"), onClick: () => close() }),
    ),
  );
}

/** What the makers wrote beside their mod. */
export async function readMod(app: App, mod: Mod): Promise<void> {
  const text = await commands.modReadme(mod.id).catch(() => null);
  if (text) openDialog(app, mod.name, h("pre", { class: "long-text readme", tabindex: "0" }, text));
}

/** Uses, keeps or drops a set of what is on. */
export async function workWithSet(
  app: App, game: string, name: string | null, what: "keep" | "use" | "drop",
): Promise<void> {
  try {
    await commands.modsSet(game, name, what);
  } catch (thrown) {
    say(app, thrown);
  }
  await refreshMods(app);
}

export async function openAtArchive(app: App, page: string): Promise<void> {
  try {
    await commands.openModPage(page);
  } catch (thrown) {
    say(app, thrown);
  }
}

/** Starts a mod that is a game of its own, or the game on one of its maps. */
export const playMod = (app: App, mod: Mod, map?: string): Promise<void> =>
  app.play(mod.game, null, false, null, map ? { map } : { own: mod.id }, map ? undefined : mod.name);
