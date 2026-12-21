// SPDX-License-Identifier: GPL-3.0-only

// All there is to know about one mod before it comes: its pictures, what is
// in it, what it needs, and which of its files to take.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { ModDetails, ModDownload, ModEntry } from "../core/types.ts";
import { percentOf, siteOf } from "../data/mods.ts";
import { mapsOf } from "../data/picks.ts";
import { css, h } from "../design/dom.ts";
import { askToRemove, broughtIn } from "./brought.ts";
import { lookCloser } from "./closer.ts";
import { button } from "./controls.ts";
import { openWorkDialog } from "./dialog.ts";
import { about, loadModPicture, modImage } from "./mod-card.ts";
import { fetchMod, openAtArchive, ownedFrom, playMod, switchMod } from "./mod-work.ts";
import { blade, dialogKeys, swipes } from "./slides.ts";

/** Pictures narrower than this are left out of the sheet. */
const SHOW_LEAST = 200;

/** Pages are not asked for twice while Deck16 is open. */
const known = new Map<string, Promise<ModDetails>>();

function ask(game: string, page: string): Promise<ModDetails> {
  const before = known.get(page);
  if (before) return before;
  const asked = commands.modDetails(game, page);
  known.set(page, asked);
  asked.catch(() => known.delete(page));
  return asked;
}

export interface Extras {
  /** What Deck16 says about it, instead of the archive's own words. */
  text?: string;
  /** Only its own site has it. */
  elsewhere?: boolean;
  /** Another one by chance. */
  again?: () => void;
}

export function openMod(app: App, game: string, entry: ModEntry, extras: Extras = {}): void {
  const { page } = entry;
  let details: ModDetails | null = null;
  let chosen: ModDownload | null = null;
  let problem = "";

  const show = h("div", { class: "mod-show" });
  const strip = h("div", { class: "mod-strip", role: "group", "aria-label": app.text("mods.pictures") });
  const facts = h("div", { class: "mod-facts" });
  const work = h("div", { class: "mod-work" });
  const text = extras.text ?? entry.description;
  const blades = [
    blade(app.text("vault.previousPicture"), -1, () => turnTo(-1)),
    blade(app.text("vault.nextPicture"), 1, () => turnTo(1)),
  ];
  const pictures = h(
    "div", { class: "mod-pictures", hidden: true }, h("div", { class: "slides-frame" }, show, ...blades), strip,
  );

  const sheet = h(
    "div",
    { class: "mod-sheet plain" },
    pictures,
    h(
      "div",
      { class: "mod-told" },
      h("p", { class: "mod-what" }, about(app, entry)),
      text ? h("p", {}, text) : null,
      facts,
      work,
    ),
  );

  /** The pictures worth showing, in the order the archive has them. */
  /** The pictures asked for last. */
  let asked = "";
  /** The picture that is large now. */
  let looked = "";
  const mark = (name: string) =>
    [...strip.children].forEach((one) => one.setAttribute("aria-pressed", String((one as HTMLElement).dataset["name"] === name)));
  const look = (name: string) => {
    show.replaceChildren(
      h(
        "button",
        {
          type: "button", "aria-label": app.text("vault.closer"),
          on: { click: () => closer(name) },
        },
        modImage(name, 0, () => {}),
      ),
    );
    looked = name;
    mark(name);
  };
  const shown = () => [...strip.children].map((one) => (one as HTMLElement).dataset["name"]!);
  /** As large as the window; what is looked at there is large here after. */
  const closer = (name: string) => {
    const all = shown();
    const names = all.includes(name) ? all : [name];
    lookCloser(app, names.map((one) => ({ name: `mods/${one}`, title: entry.name })), names.indexOf(name), (index) => {
      if (names[index] !== looked) look(names[index]!);
    });
  };
  /** The picture before or after the large one, round and round. */
  const turnTo = (step: -1 | 1) => {
    const names = shown();
    if (names.length > 1) look(names[(names.indexOf(looked) + step + names.length) % names.length]!);
  };
  swipes(show, turnTo);
  const drawPictures = async () => {
    const names = [...new Set([entry.picture, ...(details?.pictures ?? [])].filter((name) => name !== undefined))].slice(0, 16);
    if (names.join() === asked) return;
    asked = names.join();
    const turn = asked;
    // The small ones tell enough, and each shows as soon as it is there.
    const sizes: (number | undefined)[] = names.map(() => undefined);
    const put = () => {
      if (turn !== asked) return;
      // A stamp next to real pictures says nothing.
      const worth = names.filter((_, i) => (sizes[i] ?? 0) >= SHOW_LEAST);
      const waiting = sizes.includes(undefined);
      pictures.hidden = worth.length === 0;
      for (const one of blades) one.hidden = worth.length < 2;
      sheet.classList.toggle("plain", worth.length === 0 && !waiting);
      if (worth.length === 0) return;
      strip.replaceChildren(
        ...(worth.length > 1
          ? worth.map((name) =>
              h(
                "button",
                { type: "button", "data-name": name, "aria-label": entry.name, on: { click: () => look(name) } },
                modImage(name, 0, () => {}, true),
              ))
          : []),
      );
      // Who looks at one already keeps it.
      if (!looked || !worth.includes(looked)) look(worth[0]!);
      else mark(looked);
    };
    await Promise.all(
      names.map(async (name, i) => {
        sizes[i] = await loadModPicture(name, true).then((image) => image.naturalWidth, () => 0);
        put();
      }),
    );
  };

  const drawFacts = () => {
    if (extras.elsewhere) {
      facts.replaceChildren(h("p", { class: "note" }, app.text("mods.onlyThere")));
      return;
    }
    if (!details) {
      facts.replaceChildren(
        h("p", { class: "note", role: "status" }, problem || app.text("mods.asking")),
      );
      return;
    }
    if (!chosen) {
      facts.replaceChildren(h("p", { class: "note" }, app.text("error.mod-without-file")));
      return;
    }
    const { files, needs } = chosen;
    const which = h(
      "select",
      {
        "aria-label": app.text("mods.version"),
        on: {
          change: () => {
            chosen = details!.downloads[Number(which.value)] ?? chosen;
            drawFacts();
            drawWork();
          },
        },
      },
      ...details.downloads.map((one, i) =>
        h("option", { value: String(i), selected: one === chosen }, `${one.title || one.file} (${app.state.i18n.size(one.size)})`),
      ),
    );
    facts.replaceChildren(
      ...(details.downloads.length > 1
        ? [h("label", { class: "mod-which" }, h("span", {}, app.text("mods.version")), which)]
        : []),
      ...(needs.length > 0
        ? [h("p", { class: "note mod-needs" }, app.text("mods.needsToo", { names: needs.slice(0, 8).join(", ") }))]
        : []),
      ...(files.length > 0
        ? [
            h(
              "details",
              { class: "mod-files" },
              h("summary", {}, app.text("mods.files", { count: files.length })),
              h("ul", {}, ...files.map((file) => h("li", {}, h("span", {}, file.name), h("small", {}, file.size)))),
            ),
          ]
        : []),
    );
  };

  const drawWork = () => {
    const coming = app.state.fetching[page];
    const mod = ownedFrom(app, page);
    const installed = app.state.installed[game] !== undefined;
    const way = button({
      label: `${app.text(siteOf(page))} ↗`, small: !extras.elsewhere, kind: extras.elsewhere ? "primary" : "secondary",
      tip: app.text("mods.leaves"), onClick: () => void openAtArchive(app, page),
    });
    const again = extras.again &&
      button({
        label: app.text("mods.surpriseAgain"), small: true,
        onClick: () => {
          dialog.close();
          extras.again!();
        },
      });
    const others = h("div", { class: "mod-more" }, again ?? null, way);
    if (extras.elsewhere) {
      work.replaceChildren(others);
      return;
    }
    if (coming) {
      const percent = percentOf(coming);
      const fill = h("div", {});
      css(fill, { transform: `scaleX(${(percent ?? 0) / 100})` });
      const { i18n } = app.state;
      const step = {
        ask: app.text("mods.stepAsk"),
        load: app.text("mods.stepLoad"),
        unpack: app.text("mods.stepUnpack"),
        place: app.text("mods.stepPlace"),
      }[coming.step];
      const amount = coming.step === "load" && coming.total > 0
        ? ` · ${app.text("install.amount", { done: i18n.size(coming.done), total: i18n.size(coming.total) })}`
        : percent === null ? "" : ` · ${percent} %`;
      work.replaceChildren(
        h("div", { class: "mod-coming", role: "status" }, h("span", {}, step + amount),
          h("div", { class: "install-bar" }, fill)),
        button({ label: app.text("install.cancel"), small: true, onClick: () => commands.cancelMod(page) }),
      );
      return;
    }
    const size = chosen && app.state.i18n.size(chosen.size);
    const fresh = chosen && mod?.id !== chosen.sha1;
    const [map] = mod ? mapsOf(mod) : [];
    work.replaceChildren(
      ...(mod?.on && (mod.own_start || map)
        ? [
            button({
              label: app.text(mod.own_start ? "mods.start" : "mods.startMap", { map: map ?? "" }), icon: "play",
              kind: "primary", disabled: !app.canPlay(game),
              onClick: () => {
                dialog.close();
                void playMod(app, mod, mod.own_start ? undefined : map);
              },
            }),
          ]
        : []),
      ...(mod && !mod.on && installed
        ? [button({ label: app.text("mods.switchOn"), icon: "ok", kind: "primary", onClick: () => switchMod(app, mod, true) })]
        : []),
      ...(mod?.on && installed
        ? [button({ label: app.text("mods.switchOff"), onClick: () => switchMod(app, mod, false) })]
        : []),
      ...(mod
        ? [
            button({
              label: app.text("mods.remove"), icon: "trash",
              onClick: () => {
                dialog.close();
                askToRemove(app, broughtIn(app, [mod.game]).filter(({ key }) => key === mod.id));
              },
            }),
          ]
        : []),
      ...(fresh
        ? [
            button({
              label: app.text(mod ? "mods.getOther" : installed ? "mods.get" : "mods.getKeep", { size: size ?? "" }),
              icon: "download", kind: mod ? "secondary" : "primary",
              onClick: () => void fetchMod(app, game, entry, chosen!.sha1),
            }),
          ]
        : []),
      others,
    );
    if (!installed) work.append(h("p", { class: "note" }, app.text("mods.noGame", { game: app.nameOf(game) })));
  };

  const unsubscribe = app.store.subscribe((_, changed) => {
    if (changed.has("fetching") || changed.has("mods") || changed.has("installed") || changed.has("playing")) drawWork();
  });
  const dialog = openWorkDialog(app, entry.name, { closed: unsubscribe }, sheet);
  const around = sheet.closest("dialog");
  if (around) dialogKeys(around, { ArrowLeft: () => turnTo(-1), ArrowRight: () => turnTo(1) });
  void drawPictures();
  drawFacts();
  drawWork();
  if (extras.elsewhere) return;
  ask(game, page).then(
    (answer) => {
      details = answer;
      chosen = answer.downloads[0] ?? null;
      void drawPictures();
      drawFacts();
      drawWork();
    },
    (thrown: unknown) => {
      problem = app.errorText(thrown);
      drawFacts();
    },
  );
}
