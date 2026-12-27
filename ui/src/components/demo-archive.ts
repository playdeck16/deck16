// SPDX-License-Identifier: GPL-3.0-only

// All demos of a game, in a window of their own: by month, the newest first,
// found by a part of their name, and thrown away many at a time. Nothing goes
// by itself.

import type { App } from "../app.ts";
import type { Demo } from "../core/commands.ts";
import { byMonth } from "../data/by-month.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openWorkDialog } from "./dialog.ts";

export interface Archive {
  draw(): void;
  close(): void;
}

interface Demos {
  all: () => Demo[];
  /** One of them as the card shows it. */
  row: (demo: Demo) => HTMLElement;
  trash: (some: Demo[]) => Promise<void>;
  closed: () => void;
}

export function openDemoArchive(app: App, game: string, { all, row, trash, closed }: Demos): Archive {
  const { i18n } = app.state;
  const month = new Intl.DateTimeFormat(i18n.language, { month: "long", year: "numeric" });
  const ticked = new Set<string>();
  let asking = false;
  let shown: Demo[] = [];
  let boxes: { box: HTMLInputElement; of: Demo[] }[] = [];

  const bar = h("div", { class: "archive-bar" });
  const list = h("div", { class: "archive-list" });
  const search = h("input", {
    type: "search", class: "archive-search", placeholder: app.text("demos.search"), "aria-label": app.text("demos.search"),
    spellcheck: "false", autocomplete: "off",
    on: { input: () => draw() },
  });

  const tick = (label: string, set: (on: boolean) => void): HTMLInputElement => {
    const box = h("input", { type: "checkbox", class: "tick", "aria-label": label, on: { change: () => set(box.checked) } });
    return box;
  };
  /** A tick that stands for several. */
  const tickFor = (label: string, of: Demo[]): HTMLInputElement => {
    const box = tick(label, (on) => {
      for (const { name } of of) {
        if (on) ticked.add(name);
        else ticked.delete(name);
      }
      asking = false;
      choose();
    });
    boxes.push({ box, of });
    return box;
  };

  /** Draws the bar and brings every tick up to date. */
  const choose = () => {
    const chosen = shown.filter(({ name }) => ticked.has(name));
    if (chosen.length === 0) asking = false;
    const sizeOf = (some: Demo[]) => i18n.size(some.reduce((sum, { size }) => sum + size, 0));
    boxes = boxes.filter(({ box }) => !bar.contains(box));
    const throwAway = async () => {
      asking = false;
      await trash(chosen);
    };
    bar.replaceChildren(
      h(
        "label",
        {},
        tickFor(app.text("brought.all"), shown),
        h(
          "span",
          { "aria-live": "polite" },
          chosen.length > 0
            ? `${app.text("brought.chosen", { count: chosen.length })} · ${sizeOf(chosen)}`
            : shown.length === 1 ? sizeOf(shown) : app.text("demos.sum", { count: shown.length, size: sizeOf(shown) }),
        ),
      ),
      h(
        "div",
        { class: "actions" },
        ...(chosen.length === 0
          ? []
          : asking
            ? [
                h("span", {}, app.text("demos.trashMany", { count: chosen.length })),
                button({ label: app.text("demos.trash"), kind: "danger", small: true, onClick: throwAway }),
                button({
                  label: app.text("install.cancel"), small: true,
                  onClick: () => {
                    asking = false;
                    choose();
                  },
                }),
              ]
            : [
                button({
                  label: app.text("demos.trash"), icon: "trash", small: true, tip: app.text("demos.trashTip"),
                  onClick: () => {
                    if (chosen.length === 1) return throwAway();
                    asking = true;
                    choose();
                    return undefined;
                  },
                }),
              ]),
      ),
    );
    for (const { box, of } of boxes) {
      const count = of.filter(({ name }) => ticked.has(name)).length;
      box.checked = count > 0 && count === of.length;
      box.indeterminate = count > 0 && count < of.length;
    }
  };

  const draw = () => {
    const months = byMonth(all(), search.value, (time) => month.format(time * 1000));
    shown = months.flatMap(([, of]) => of);
    // Only what is seen is ticked: nothing goes that is out of sight.
    const seen = new Set(shown.map(({ name }) => name));
    for (const name of ticked) if (!seen.has(name)) ticked.delete(name);
    boxes = [];
    const place = list.scrollTop;
    list.replaceChildren(
      ...months.map(([name, of]) =>
        h(
          "section",
          {},
          h("label", { class: "archive-month" }, tickFor(name, of), h("b", {}, name), h("span", {}, String(of.length))),
          ...of.map((demo) => h("div", { class: "archive-row" }, tickFor(demo.name, [demo]), row(demo))),
        ),
      ),
      shown.length === 0 ? h("p", { class: "note" }, app.text(all().length === 0 ? "demos.none" : "demos.noMatch")) : "",
    );
    list.scrollTop = place;
    choose();
  };

  const dialog = openWorkDialog(
    app, `${app.text("demos.title")}: ${app.nameOf(game)}`, { closed },
    h("div", { class: "archive" }, search, bar, list),
  );
  draw();
  return { draw, close: () => dialog.close() };
}
