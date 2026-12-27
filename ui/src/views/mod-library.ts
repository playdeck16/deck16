// SPDX-License-Identifier: GPL-3.0-only

// Everything that came into the games from outside, at one glance: for one
// game or for all, sorted by kind. A switch and a way out for each, and for
// as many as are ticked at once. Below are sets that bring back a whole
// choice with one click.

import type { App } from "../app.ts";
import {
  askToRemove, type Brought, BROUGHT_KINDS, broughtIn, type BroughtKind, broughtSwitch, kindName, switchMany,
} from "../components/brought.ts";
import { button, segment } from "../components/controls.ts";
import { about, modImage, modPlate } from "../components/mod-card.ts";
import {
  bringersOf, fetchMissing, openAtArchive, playMod, readMod, switchMod, workWithSet,
} from "../components/mod-work.ts";
import type { Mod, ModBringer } from "../core/types.ts";
import { missedBy, pictureOf, ranWell } from "../data/essentials.ts";
import { contentsOf, MOD_GAMES, partNames, siteOf } from "../data/mods.ts";
import { mapsOf } from "../data/picks.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

const LONGEST_NAME = 40;
/** So many of a kind are shown at first; a click shows the rest. */
const FIRST = 8;
/** A list this long can be searched. */
const LONG = 12;

type Scope = "game" | "all";

// Kept while the app runs, like the rest of the page.
let scope: Scope = "game";
let kind: BroughtKind | null = null;
/** The kinds of which all are shown. */
const whole = new Set<string>();

export function modLibrary(app: App, game: string, toDiscover: () => void) {
  const element = h("div", { class: "mod-library" });
  const ticked = new Set<string>();
  const opened = new Set<string>();
  const search = h("input", {
    type: "search", class: "archive-search", placeholder: app.text("brought.search"), "aria-label": app.text("brought.search"),
    spellcheck: "false", autocomplete: "off", on: { input: () => draw() },
  });

  /** What the user should know about it, the worst first. */
  const notes = (mod: Mod, bringers: ModBringer[]): HTMLElement[] => {
    const list = (names: string[]) => [...names.slice(0, 6), ...(names.length > 6 ? ["…"] : [])].join(", ");
    return [
      ...(mod.broken ? [app.text("mods.broken")] : []),
      ...(mod.on && missedBy(mod).length > 0
        ? [
            bringers.length > 0
              ? app.text("mods.missingIn", {
                  names: partNames(missedBy(mod), 6),
                  mods: list(bringers.map(({ entry }) => entry.name)),
                  size: app.state.i18n.size(bringers.reduce((all, { size }) => all + size, 0)),
                })
              : app.text("mods.missing", { names: partNames(missedBy(mod), 6) }),
          ]
        : []),
      ...(mod.programs.length > 0 && !ranWell(mod) ? [app.text("mods.programs", { names: list(mod.programs) })] : []),
    ].map((text) => h("p", { class: "note problem" }, text));
  };

  /** Which of several maps to begin on; the first one starts in the row. */
  const maps = (mod: Mod): HTMLElement | null => {
    const all = mapsOf(mod);
    if (!mod.on || mod.own_start || all.length < 2) return null;
    const which = h(
      "select",
      { "aria-label": app.text("mods.whichMap") },
      ...all.map((map) => h("option", { value: map }, map)),
    );
    return h(
      "div",
      { class: "mod-maps" },
      which,
      button({
        label: app.text("mods.start"), icon: "play", small: true, disabled: !app.canPlay(mod.game),
        onClick: () => playMod(app, mod, which.value),
      }),
    );
  };

  /** What is in it and what the makers wrote: opens below its row. */
  const more = (mod: Mod): HTMLElement =>
    h(
      "div",
      { class: "brought-more" },
      h("span", {}, contentsOf(mod).map(([key, count]) => app.text(key, { count })).join(" · ")),
      maps(mod),
      mod.readme && h("button", { type: "button", class: "link", on: { click: () => void readMod(app, mod) } }, app.text("mods.readme")),
      // What the user brought has no page anywhere.
      !mod.page.startsWith("own/") &&
        h("button", { type: "button", class: "link", on: { click: () => void openAtArchive(app, mod.page) } }, `${app.text(siteOf(mod.page))} ↗`),
    );

  /** What helps when something is wrong with it. */
  const help = (mod: Mod): HTMLElement | null => {
    const bringers = bringersOf(app, mod, draw);
    const said = notes(mod, bringers);
    if (said.length === 0) return null;
    const coming = bringers.some(({ entry }) => app.state.fetching[entry.page]);
    return h(
      "div",
      { class: "brought-help" },
      ...said,
      mod.broken && button({ label: app.text("mods.repair"), small: true, onClick: () => switchMod(app, mod, true) }),
      bringers.length > 0 &&
        button({
          label: app.text(coming ? "mods.stepLoad" : "mods.getMissing"), icon: "download", small: true, disabled: coming,
          onClick: () => void fetchMissing(app, mod),
        }),
    );
  };

  const tick = (label: string, now: boolean | "some", set: (on: boolean) => void): HTMLInputElement => {
    const box = h("input", { type: "checkbox", class: "tick", "aria-label": label, on: { change: () => set(box.checked) } });
    box.checked = now === true;
    box.indeterminate = now === "some";
    return box;
  };

  const row = (one: Brought): HTMLElement => {
    const { key, mod } = one;
    const start = mod?.on && (mod.own_start ? null : mapsOf(mod)[0]);
    const starts = mod && (start || (mod.on && mod.own_start));
    const picture = mod
      ? modImage(pictureOf(mod), 96, () => picture.replaceWith(modPlate(app, mod)), true)
      : h("div", { class: "mod-plate" }, icon("eye", 22));
    const line = h(
      "li",
      { class: `brought-row${one.on ? " on" : ""}${ticked.has(key) ? " ticked" : ""}${opened.has(key) ? " open" : ""}` },
      tick(one.name, ticked.has(key), (on) => {
        if (on) ticked.add(key);
        else ticked.delete(key);
        line.classList.toggle("ticked", on);
        choose();
      }),
      picture,
      h(
        "div",
        { class: "brought-said" },
        mod
          ? h(
              "button",
              {
                type: "button", class: "brought-name", "aria-expanded": String(opened.has(key)),
                on: {
                  click: () => {
                    if (!opened.delete(key)) opened.add(key);
                    draw();
                  },
                },
              },
              h("b", {}, one.name),
              icon("right", 11),
            )
          : h("b", {}, one.name),
        h("span", {}, mod ? [about(app, mod), app.state.i18n.size(mod.size)].join(" · ") : app.text("style.hdText")),
        mod && help(mod),
        mod && opened.has(key) && more(mod),
      ),
      h(
        "div",
        { class: "brought-hold" },
        starts &&
          h(
            "button",
            {
              type: "button", class: "quiet", "aria-label": app.text("mods.startMap", { map: start || one.name }),
              tip: app.text("mods.startMap", { map: start || one.name }), "aria-disabled": app.canPlay(one.game) ? undefined : "true",
              on: { click: () => app.canPlay(one.game) && void playMod(app, mod, start || undefined) },
            },
            icon("play", 15),
          ),
        broughtSwitch(app, one),
        h(
          "button",
          {
            type: "button", class: "quiet", "aria-label": `${app.text("mods.remove")}: ${one.name}`, tip: app.text("mods.remove"),
            on: { click: () => askToRemove(app, [one]) },
          },
          icon("trash", 16),
        ),
      ),
    );
    return line;
  };

  const sets = (mods: Mod[]): HTMLElement => {
    const all = app.state.mods?.sets.filter((set) => set.game === game) ?? [];
    const on = mods.filter((mod) => mod.on).map(({ id }) => id).sort();
    const now = JSON.stringify(on);
    const name = h("input", {
      type: "text", placeholder: app.text("mods.setName"), "aria-label": app.text("mods.setName"),
      maxlength: String(LONGEST_NAME), spellcheck: "false", autocomplete: "off",
    });
    const keep = async () => {
      const text = name.value.trim();
      if (!text) return name.focus();
      name.value = "";
      await workWithSet(app, game, text, "keep");
    };
    name.addEventListener("keydown", (event) => {
      if (event.key === "Enter") void keep();
    });
    return h(
      "div",
      { class: "glass mod-sets" },
      h("div", {}, h("b", {}, app.text("mods.sets")), h("span", {}, app.text("mods.setsText"))),
      h(
        "div",
        { class: "chips" },
        ...all.map((set) =>
          h(
            "span",
            { class: "chip-pair" },
            h(
              "button",
              {
                type: "button", class: "chip", "aria-pressed": String(JSON.stringify([...set.mods].sort()) === now),
                on: { click: () => void workWithSet(app, game, set.name, "use") },
              },
              `${set.name} (${set.mods.length})`,
            ),
            h(
              "button",
              {
                type: "button", class: "chip-drop", "aria-label": app.text("mods.setDrop", { name: set.name }),
                tip: app.text("mods.setDrop", { name: set.name }),
                on: { click: () => void workWithSet(app, game, set.name, "drop") },
              },
              icon("close", 11),
            ),
          ),
        ),
        on.length > 0 &&
          h(
            "button",
            { type: "button", class: "chip", on: { click: () => void workWithSet(app, game, null, "use") } },
            app.text("mods.allOff"),
          ),
      ),
      on.length > 0 &&
        h("div", { class: "mod-keep" }, name, button({ label: app.text("mods.setKeep"), small: true, onClick: keep })),
    );
  };

  // ------------------------------------------------------- many at once

  const bar = h("div", { class: "brought-bar" });
  let shown: Brought[] = [];

  /** The state of a tick that stands for several. */
  const all = (some: readonly Brought[]): boolean | "some" => {
    const count = some.filter(({ key }) => ticked.has(key)).length;
    return count === 0 ? false : count === some.length || "some";
  };
  const tickAll = (some: readonly Brought[], on: boolean) => {
    for (const { key } of some) {
      if (on) ticked.add(key);
      else ticked.delete(key);
    }
    draw();
  };

  /** Draws the bar and the ticks that stand for others. */
  const choose = () => {
    const chosen = shown.filter(({ key }) => ticked.has(key));
    const size = chosen.reduce((sum, one) => sum + (one.size ?? 0), 0);
    const switchTo = (on: boolean) =>
      button({
        label: app.text(on ? "mods.switchOn" : "mods.switchOff"), small: true,
        disabled: chosen.every((one) => one.on === on), onClick: () => switchMany(app, chosen, on),
      });
    bar.classList.toggle("active", chosen.length > 0);
    bar.replaceChildren(
      h(
        "label",
        {},
        tick(app.text("brought.all"), all(shown), (on) => tickAll(shown, on)),
        h(
          "span",
          { "aria-live": "polite" },
          chosen.length === 0
            ? app.text("brought.all")
            : [app.text("brought.chosen", { count: chosen.length }), size > 0 && app.state.i18n.size(size)].filter(Boolean).join(" · "),
        ),
      ),
      ...(chosen.length > 0
        ? [
            h(
              "div",
              { class: "actions" },
              switchTo(true),
              switchTo(false),
              button({ label: app.text("mods.remove"), icon: "trash", small: true, onClick: () => askToRemove(app, chosen) }),
            ),
          ]
        : []),
    );
    for (const { box, of } of groups) {
      const now = all(of);
      box.checked = now === true;
      box.indeterminate = now === "some";
    }
  };

  let groups: { box: HTMLInputElement; of: Brought[] }[] = [];

  /** One kind of one game, with a tick for all of it. */
  const group = (title: string, of: Brought[], count: number, id: string): HTMLElement => {
    const box = tick(title, all(of), (on) => tickAll(of, on));
    groups.push({ box, of });
    return h(
      "section",
      { class: "brought-group" },
      h("label", { class: "brought-head" }, box, h("b", {}, title), h("span", {}, String(count))),
      h("ul", { class: "glass" }, ...of.map(row)),
      count > of.length &&
        h(
          "button",
          {
            type: "button", class: "link",
            on: {
              click: () => {
                whole.add(id);
                draw();
              },
            },
          },
          app.text("brought.showAll", { count }),
        ),
    );
  };
  const byKind = (some: Brought[]): HTMLElement[] =>
    BROUGHT_KINDS.flatMap((one) => {
      const of = some.filter((item) => item.kind === one);
      const seen = of.filter((item) => shown.includes(item));
      return seen.length > 0 ? [group(app.text(kindName(one)), seen, of.length, `${of[0]!.game} ${one}`)] : [];
    });

  const draw = () => {
    // A name half typed is not taken away by something that changes.
    const typing = document.activeElement;
    if (element.contains(typing) && typing instanceof HTMLInputElement && typing.type === "text" && typing.value) return;
    const searching = typing === search;
    const everywhere = broughtIn(app, MOD_GAMES);
    const here = everywhere.filter((one) => one.game === game);
    const inScope = scope === "all" ? everywhere : here;
    const there = BROUGHT_KINDS.filter((one) => inScope.some((item) => item.kind === one));
    if (kind && !there.includes(kind)) kind = null;
    const long = inScope.length >= LONG;
    const words = long ? search.value.toLowerCase().split(/\s+/).filter(Boolean) : [];
    const wanted = inScope.filter(
      (one) => (kind === null || one.kind === kind) && words.every((word) => one.name.toLowerCase().includes(word)),
    );
    const before = new Map<string, number>();
    shown = wanted.filter((one) => {
      const id = `${one.game} ${one.kind}`;
      const count = (before.get(id) ?? 0) + 1;
      before.set(id, count);
      return count <= FIRST || whole.has(id) || words.length > 0;
    });
    // Only what is seen is ticked: nothing goes that is out of sight.
    const seen = new Set(shown.map(({ key }) => key));
    for (const key of ticked) if (!seen.has(key)) ticked.delete(key);
    groups = [];

    const scopes = segment<Scope>(
      app.text("brought.where"),
      [
        { value: "game", label: app.nameOf(game) },
        { value: "all", label: app.text("common.allGames") },
      ],
      scope,
      (chosen) => {
        scope = chosen;
        draw();
      },
    );
    const chip = (one: BroughtKind | null, label: string, count: number) =>
      h(
        "button",
        {
          type: "button", class: "chip", "aria-pressed": String(kind === one),
          on: {
            click: () => {
              kind = one;
              draw();
            },
          },
        },
        label,
        h("span", {}, String(count)),
      );
    const top = h(
      "div",
      { class: "brought-top" },
      scopes,
      there.length > 1 &&
        h(
          "div",
          { class: "chips", role: "group", "aria-label": app.text("mods.kinds") },
          chip(null, app.text("brought.every"), inScope.length),
          ...there.map((one) => chip(one, app.text(kindName(one)), inScope.filter((item) => item.kind === one).length)),
        ),
    );
    if (inScope.length === 0) {
      element.replaceChildren(
        ...(everywhere.length > 0 ? [top] : []),
        h("div", { class: "glass mod-empty" }, h("b", {}, app.text("mods.empty")), h("p", {}, app.text("mods.emptyText")),
          button({ label: app.text("mods.discover"), kind: "primary", onClick: toDiscover })),
      );
      return;
    }
    const waits = (id: string) =>
      app.state.installed[id] ? null : h("p", { class: "note" }, app.text("mods.noGame", { game: app.nameOf(id) }));
    const lists =
      scope === "all"
        ? MOD_GAMES.flatMap((id) => {
            const of = wanted.filter((one) => one.game === id);
            return of.length > 0 ? [h("section", { class: "brought-game" }, h("h3", {}, app.nameOf(id)), waits(id), ...byKind(of))] : [];
          })
        : byKind(wanted);
    const mods = here.flatMap(({ mod }) => mod ?? []);
    element.replaceChildren(
      top,
      ...(long ? [search] : []),
      ...(scope === "game" ? [waits(game)] : []).filter((one) => one !== null),
      bar,
      ...lists,
      ...(wanted.length === 0 ? [h("p", { class: "note" }, app.text("brought.noMatch"))] : []),
      ...(scope === "game" && app.state.installed[game] && mods.length > 0 ? [sets(mods)] : []),
      h("p", { class: "note" }, app.text("mods.inGame")),
    );
    choose();
    if (searching) search.focus();
  };
  draw();
  return { element, update: draw };
}
