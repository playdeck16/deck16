// SPDX-License-Identifier: GPL-3.0-only

// The window after something was dropped: everything Deck16 found in it,
// what it is and where it would go. The user takes all of it, a part, or
// nothing.

import type { App } from "../app.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import * as commands from "../core/commands.ts";
import type { Brought, Find, InstallProgress } from "../core/types.ts";
import { COMING } from "../data/coming.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";

const CONSOLES = {
  xbox: "Xbox", xbox360: "Xbox 360", playstation2: "PlayStation 2", playstation3: "PlayStation 3", dreamcast: "Dreamcast",
} as const;
const SYSTEMS = { macos: "macOS", windows: "Windows", linux: "Linux" } as const;
/** A file Deck16 would fetch otherwise, by what it is for. */
const PARTS: Record<string, TextKey> = {
  patch: "finds.patch",
  disc: "finds.discFile",
  emulator: "finds.emulator",
  wine: "finds.wine",
  online: "finds.online",
};
const SYSTEM: Record<string, TextKey> = {
  "xbox-boot-rom": "console.bootRom",
  "xbox-bios": "console.xboxBios",
  "playstation2-bios": "console.ps2Bios",
  "dreamcast-bios": "console.dcBios",
};

/** What a find is, in the words of the user. */
function whatText(app: App, { what, note }: Find): string {
  if (what.kind === "unknown" && note) return app.text("finds.notThis");
  switch (what.kind) {
    case "game":
      return app.text(what.sure ? "finds.game" : "finds.gameGuess", { game: app.nameOf(what.game) });
    case "textures":
      return app.text("finds.textures", { game: app.nameOf(what.game) });
    case "additions":
      return app.text(what.maps > 0 ? "finds.maps" : "finds.additions", {
        game: app.nameOf(what.game), maps: what.maps, files: what.files,
      });
    case "console-game":
      return app.text("finds.consoleGame", {
        game: app.nameOf(what.title), console: COMING[what.title]?.platform ?? CONSOLES[what.console],
      });
    case "system":
      return app.text(SYSTEM[what.file] ?? "finds.unknown");
    case "disc":
      return app.text("finds.disc");
    case "other-game":
      return app.text("finds.otherGame", { name: what.name, console: CONSOLES[what.console] });
    case "download": {
      const game = what.part === "emulator" || what.part === "wine" ? what.of : app.nameOf(what.of);
      return app.text(PARTS[what.part] ?? "finds.unknown", { game });
    }
    default:
      return app.text("finds.unknown");
  }
}

/** Where it goes, or why it goes nowhere. */
function whereText(app: App, find: Find): string {
  const { what } = find;
  if (!find.usable) {
    if (what.kind === "game") {
      return app.text(app.state.installed[what.game] ? "error.already-installed" : "error.disc-not-possible");
    }
    if (what.kind === "additions") return app.text("finds.noGame", { game: app.nameOf(what.game) });
    return "";
  }
  if (what.kind === "disc") return app.text("finds.discLater");
  if (what.kind === "download") return app.text("finds.own");
  return find.target ? app.text("finds.to", { place: find.target }) : app.text("finds.stays");
}

/** What is wrong with it, and what would be right, where Deck16 can tell. */
function noteText(app: App, { note }: Find): string {
  switch (note?.kind) {
    case "other-version":
      return app.text("finds.otherVersion", { wanted: note.wanted });
    case "changed":
      return app.text("finds.changed", { wanted: note.wanted });
    case "other-system": {
      const list = new Intl.ListFormat(app.state.i18n.language, { type: "conjunction" });
      return app.text("finds.otherSystem", { systems: list.format(note.systems.map((os) => SYSTEMS[os])) });
    }
    case "from-japan":
      return app.text("finds.fromJapan");
    case "crack":
      return app.text("finds.crack");
    default:
      return "";
  }
}

function row(app: App, find: Find, changed: () => void): { element: HTMLElement; box: HTMLInputElement } {
  const box = h("input", {
    type: "checkbox",
    "aria-label": find.name,
    on: { change: changed },
  });
  box.checked = find.usable;
  box.disabled = !find.usable;
  const from = [
    find.more > 0 ? app.text("finds.more", { count: find.more }) : "",
    find.inside ? app.text("finds.inside", { archive: find.inside }) : "",
    find.size > 0 ? app.state.i18n.size(find.size) : "",
  ].filter(Boolean);
  const where = whereText(app, find);
  const note = noteText(app, find);
  const element = h(
    "label",
    { class: `find check${find.usable ? "" : " off"}` },
    find.usable ? box : h("span", { class: "find-no" }, icon("close", 16)),
    h(
      "span",
      { class: "find-text" },
      h("b", {}, whatText(app, find)),
      h("span", { class: "find-name" }, [find.name, ...from].join(" · ")),
      where ? h("span", { class: "find-where", tip: find.usable && find.target ? find.target : undefined }, where) : null,
      note ? h("span", { class: "find-note" }, note) : null,
    ),
  );
  return { element, box };
}

/**
 * Looks at what was dropped, shows it and brings what the user chooses.
 * Answers with what became of it; null if the user wanted nothing.
 */
export function showFinds(app: App, inView: string | null): Promise<Brought | null> {
  return new Promise((resolve) => {
    let done: Brought | null = null;
    let busy = true;
    const body = h("div", { class: "finds" }, h("p", { class: "lead" }, app.text("finds.looking")));
    const close = openDialog(app, app.text("finds.title"), body);
    const dialog = body.closest("dialog")!;
    dialog.addEventListener("close", () => {
      if (busy) void commands.cancelDropped();
      resolve(done);
    });

    const show = (finds: Find[]) => {
      busy = false;
      const usable = finds.filter((find) => find.usable);
      if (finds.length === 0) {
        body.replaceChildren(h("p", { class: "lead" }, app.text("finds.none")));
        return;
      }
      // What Deck16 can say nothing about is one line, however many they are.
      const plain = (find: Find) => find.what.kind === "unknown" && !find.note;
      const rest = finds.filter(plain);
      const shown = rest.length > 3 ? finds.filter((find) => !plain(find)) : finds;
      const rows = shown.map((find) => ({ find, ...row(app, find, () => mark()) }));
      const others = shown.length < finds.length
        ? h("p", { class: "find-rest" }, app.text("finds.unknownMore", { count: rest.length }))
        : null;
      const chosen = () => rows.filter(({ box, find }) => find.usable && box.checked).map(({ find }) => find.id);
      const fill = h("div", {});
      const bar = h(
        "div",
        { class: "install-bar", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100", hidden: true },
        fill,
      );
      const problem = h("p", { class: "note problem", role: "alert", hidden: true });
      const go = button({
        label: app.text("finds.all"),
        kind: "primary",
        icon: "download",
        onClick: () => void bring(),
      });
      const no = button({ label: app.text("install.cancel"), onClick: () => close() });
      const mark = () => {
        const count = chosen().length;
        go.querySelector("span")!.textContent = app.text(
          count === usable.length ? "finds.all" : "finds.some", { count },
        );
        go.toggleAttribute("aria-disabled", count === 0);
      };
      const bring = async () => {
        const ids = chosen();
        if (busy || ids.length === 0) return;
        busy = true;
        problem.hidden = true;
        bar.hidden = false;
        go.classList.add("busy");
        rows.forEach(({ box }) => (box.disabled = true));
        try {
          done = await commands.bringDropped(ids, ({ overall = 0 }: InstallProgress) => {
            fill.style.transform = `scaleX(${overall / 1000})`;
            bar.setAttribute("aria-valuenow", String(Math.floor(overall / 10)));
          });
          busy = false;
          close();
        } catch (thrown) {
          busy = false;
          // The list is used up by then; a new look needs a new drop.
          bar.hidden = true;
          go.hidden = true;
          problem.hidden = false;
          problem.textContent = app.errorText(thrown);
        }
      };
      body.replaceChildren(
        h("p", { class: "lead" }, app.text(usable.length > 0 ? "finds.lead" : "finds.none")),
        h("div", { class: "find-list" }, ...rows.map(({ element }) => element), others),
        bar,
        problem,
        h("div", { class: "find-buttons" }, usable.length > 0 ? go : null, no),
      );
      if (usable.length > 0) mark();
    };

    commands.lookDropped(inView).then(
      (finds) => dialog.open && show(finds),
      (thrown) => {
        busy = false;
        body.replaceChildren(h("p", { class: "note problem" }, app.errorText(thrown)));
      },
    );
  });
}
