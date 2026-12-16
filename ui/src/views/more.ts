// SPDX-License-Identifier: GPL-3.0-only

// The titles that are still to come: what each of them is, how well it runs
// today on each system, and what Deck16 is going to do about it.

import { type App, isComplete } from "../app.ts";
import { archiveHint } from "../components/archive-hint.ts";
import { button } from "../components/controls.ts";
import { shelf } from "../components/shelf.ts";
import { CHECKED, COMING, COMING_GAMES, type Level } from "../data/coming.ts";
import { h } from "../design/dom.ts";
import { icon, systemMark } from "../design/icons.ts";
import type { ConsoleTitle, SystemFile } from "../core/types.ts";
import type { TextKey } from "../i18n/index.ts";
import type { View } from "./view.ts";

const SYSTEMS = [["macos", "macOS"], ["windows", "Windows"], ["linux", "Linux"]] as const;

const LEVELS: Record<Level, TextKey> = {
  good: "coming.good",
  partly: "coming.partly",
  open: "coming.open",
  none: "coming.none",
};

const FILES: Record<SystemFile, TextKey> = {
  "xbox-boot-rom": "console.bootRom",
  "xbox-bios": "console.xboxBios",
  "playstation2-bios": "console.ps2Bios",
  "dreamcast-bios": "console.dcBios",
};

/** What the user still has to bring for a title, and the way to do it. */
function needs(app: App, title: ConsoleTitle): HTMLElement {
  const line = (text: string, there: boolean) =>
    h("li", { class: there ? "there" : "" }, h("i", { "aria-hidden": "true" }, there && icon("ok", 12)), text,
      h("small", {}, app.text(there ? "console.there" : "console.missing")));
  return h(
    "div",
    { class: "coming-needs" },
    h(
      "ul",
      {},
      line(title.game ?? app.text("console.game"), title.game !== undefined),
      ...title.files.map(([file, there]) => line(app.text(FILES[file]), there)),
    ),
    isComplete(title)
      ? button({
        label: app.text("carousel.enter"), icon: "play", kind: "primary", small: true,
        onClick: () => app.choose(title.title, "play"),
      })
      : button({
        label: app.text("console.choose"), icon: "download", kind: "primary", small: true,
        onClick: () => void app.chooseConsole(title.title),
      }),
  );
}

export function more(app: App): View {
  const facts = h("div", { class: "glass coming", "aria-live": "polite" });

  const putFacts = () => {
    const { id, look } = app.coming;
    const title = COMING[id]!;
    const emulator = title.ways.windows.with;
    const console = app.state.consoles[id];
    facts.replaceChildren(
      h("p", { class: "coming-kind" }, `${title.platform} · ${look.year}`,
        h("span", { class: "badge" }, app.text("game.testing")),
      ),
      h("p", { class: "coming-text" }, app.text(title.text)),
      h(
        "ul",
        { class: "coming-systems" },
        ...SYSTEMS.map(([os, name]) => {
          const way = title.ways[os];
          return h(
            "li",
            { class: way.level },
            h("b", {}, systemMark(os, 15), name),
            h("span", {}, app.text(LEVELS[way.level])),
            h("small", {}, app.text(way.how, { name: way.with ?? "" })),
          );
        }),
      ),
      ...(console ? [needs(app, console)] : []),
      h(
        "p",
        { class: "note" },
        console ? app.text("console.text", { name: console.emulator }) : emulator ? app.text("coming.planEmulator", { name: emulator }) : app.text("coming.plan"),
        " ",
        title.ownDisc && archiveHint(app),
      ),
    );
  };

  const back = () => app.go("carousel");
  const row = shelf(app, {
    label: app.text("more.title"),
    games: COMING_GAMES,
    first: app.coming,
    info: h(
      "div",
      { class: "carousel-info more-info" },
      facts,
      h("small", {}, app.text("more.goal"), " ", app.text("more.checked", { date: app.state.i18n.date(CHECKED) })),
    ),
    extras: [
      h(
        "div",
        { class: "more-back" },
        button({ label: app.text("more.back"), icon: "left", small: true, onClick: back }),
      ),
    ],
    onFront: ({ id }) => app.store.set({ coming: id }),
    // There is nothing to open yet, but the back of the box is worth a look.
    onOpen: (_, turn) => turn(),
  });
  row.element.classList.add("more");
  const leave = (event: KeyboardEvent) => {
    if (event.key === "Escape" && !document.querySelector("dialog[open]")) back();
  };
  addEventListener("keydown", leave);
  putFacts();
  return {
    ...row,
    update: (_, changed) => {
      if (changed.has("coming")) row.bring(app.coming);
      if (changed.has("coming") || changed.has("consoles")) putFacts();
    },
    destroy: () => {
      removeEventListener("keydown", leave);
      row.destroy?.();
    },
  };
}
