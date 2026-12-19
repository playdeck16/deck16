// SPDX-License-Identifier: GPL-3.0-only

// The library of mods of one game: what is in it, a switch for each, and
// sets that bring back a whole choice with one click.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { about, modImage, modPlate } from "../components/mod-card.ts";
import {
  askToRemoveMod, bringersOf, fetchMissing, openAtArchive, playMod, readMod, switchMod, workWithSet,
} from "../components/mod-work.ts";
import type { Mod, ModBringer } from "../core/types.ts";
import { contentsOf, siteOf } from "../data/mods.ts";
import { mapsOf } from "../data/picks.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

const LONGEST_NAME = 40;

export function modLibrary(app: App, game: string, toDiscover: () => void) {
  const element = h("div", { class: "mod-library" });

  /** What the user should know about it, the worst first. */
  const notes = (mod: Mod, bringers: ModBringer[]): HTMLElement[] => {
    const list = (names: string[]) => [...names.slice(0, 6), ...(names.length > 6 ? ["…"] : [])].join(", ");
    return [
      ...(mod.broken ? [app.text("mods.broken")] : []),
      ...(mod.on && mod.needs.length > 0
        ? [
            bringers.length > 0
              ? app.text("mods.missingIn", {
                  names: list(mod.needs),
                  mods: list(bringers.map(({ entry }) => entry.name)),
                  size: app.state.i18n.size(bringers.reduce((all, { size }) => all + size, 0)),
                })
              : app.text("mods.missing", { names: list(mod.needs) }),
          ]
        : []),
      ...(mod.programs.length > 0 ? [app.text("mods.programs", { names: list(mod.programs) })] : []),
    ].map((text) => h("p", { class: "note problem" }, text));
  };

  const maps = (mod: Mod): HTMLElement | null => {
    const all = mapsOf(mod);
    const [first] = all;
    if (!mod.on || mod.own_start || !first) return null;
    const start = (map: string) =>
      button({
        label: app.text("mods.startMap", { map }), icon: "play", small: true, disabled: !app.canPlay(game),
        onClick: () => playMod(app, mod, map),
      });
    if (all.length === 1) return start(first);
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
        label: app.text("mods.start"), icon: "play", small: true, disabled: !app.canPlay(game),
        onClick: () => playMod(app, mod, which.value),
      }),
    );
  };

  const row = (mod: Mod): HTMLElement => {
    const toggle = h(
      "button",
      {
        type: "button", class: "switch", role: "switch", "aria-checked": String(mod.on),
        "aria-label": mod.name, tip: app.text(mod.on ? "mods.switchOff" : "mods.switchOn"),
        on: {
          click: () => {
            if (toggle.classList.contains("busy")) return;
            toggle.classList.add("busy");
            void switchMod(app, mod, !mod.on).finally(() => toggle.classList.remove("busy"));
          },
        },
      },
      h("i", {}),
    );
    const inside = contentsOf(mod).map(([key, count]) => app.text(key, { count }));
    const picture = modImage(mod.picture, 120, () => {
      picture.replaceWith(modPlate(app, mod));
    });
    const bringers = bringersOf(app, mod, draw);
    const coming = bringers.some(({ entry }) => app.state.fetching[entry.page]);
    const row = h(
      "li",
      { class: `mod-row${mod.on ? " on" : ""}` },
      picture,
      h(
        "div",
        { class: "mod-said" },
        h("b", {}, mod.name),
        h("span", {}, about(app, mod)),
        h("span", { class: "dim" }, [...inside, app.state.i18n.size(mod.size)].join(" · ")),
        ...notes(mod, bringers),
        h(
          "div",
          { class: "mod-ways" },
          ...(mod.on && mod.own_start
            ? [
                button({
                  label: app.text("mods.start"), icon: "play", small: true, kind: "primary",
                  disabled: !app.canPlay(game), onClick: () => playMod(app, mod),
                }),
              ]
            : []),
          maps(mod),
          ...(bringers.length > 0
            ? [
                button({
                  label: app.text(coming ? "mods.stepLoad" : "mods.getMissing"), icon: "download", small: true, disabled: coming,
                  onClick: () => void fetchMissing(app, mod),
                }),
              ]
            : []),
          ...(mod.broken ? [button({ label: app.text("mods.repair"), small: true, onClick: () => switchMod(app, mod, true) })] : []),
          mod.readme && h("button", { type: "button", class: "link", on: { click: () => void readMod(app, mod) } }, app.text("mods.readme")),
          // What the user brought has no page anywhere.
          !mod.page.startsWith("own/") &&
            h("button", { type: "button", class: "link", on: { click: () => void openAtArchive(app, mod.page) } }, app.text(siteOf(mod.page))),
        ),
      ),
      h(
        "div",
        { class: "mod-hold" },
        toggle,
        button({ label: app.text("mods.remove"), icon: "trash", small: true, onClick: () => askToRemoveMod(app, mod) }),
      ),
    );
    return row;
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

  const draw = () => {
    // A name half typed is not taken away by something that changes.
    if (element.contains(document.activeElement) && document.activeElement instanceof HTMLInputElement &&
      document.activeElement.value) return;
    const mods = (app.state.mods?.mods ?? [])
      .filter((mod) => mod.game === game)
      .sort((a, b) => a.name.localeCompare(b.name));
    if (mods.length === 0) {
      element.replaceChildren(
        h("div", { class: "glass mod-empty" }, h("b", {}, app.text("mods.empty")), h("p", {}, app.text("mods.emptyText")),
          button({ label: app.text("mods.discover"), kind: "primary", onClick: toDiscover })),
      );
      return;
    }
    element.replaceChildren(
      ...(app.state.installed[game] ? [sets(mods)] : [h("p", { class: "note" }, app.text("mods.noGame", { game: app.nameOf(game) }))]),
      h("ul", { class: "glass mod-rows" }, ...mods.map(row)),
      h("p", { class: "note" }, app.text("mods.inGame")),
    );
  };
  draw();
  return { element, update: draw };
}
