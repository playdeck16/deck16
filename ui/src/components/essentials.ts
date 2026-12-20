// SPDX-License-Identifier: GPL-3.0-only

// The shelf of what nearly everybody has on top of a game: each with a tick,
// and one button that fetches all that are ticked, one after the other.

import type { App } from "../app.ts";
import type { Essential } from "../data/essentials.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import type { Card } from "./mod-card.ts";
import { fetchMod, ownedFrom } from "./mod-work.ts";

/** What was unticked, by page, or ticked where it is not from the start. */
const turned = new Set<string>();

export function essentialsShelf(
  app: App, game: string, all: readonly Essential[], card: (essential: Essential) => HTMLElement,
): Card {
  const ticked = ({ entry, extra }: Essential) => turned.has(entry.page) === (extra === true);
  const here = ({ entry }: Essential) => ownedFrom(app, entry.page) !== undefined;
  const wanted = () => all.filter((one) => ticked(one) && !here(one));
  /** One at a time, and what is unticked meanwhile stays away. */
  const fetchAll = async (): Promise<void> => {
    const tried = new Set<string>();
    for (;;) {
      const next = wanted().find(({ entry }) => !tried.has(entry.page));
      if (!next) return;
      tried.add(next.entry.page);
      await fetchMod(app, game, next.entry);
    }
  };
  const all_ = button({ label: " ", kind: "primary", icon: "download", onClick: fetchAll });
  const label = all_.querySelector("span") ?? all_;
  const done = h("p", { class: "note" }, app.text("essentials.done"));
  const ticks = all.map((one) => {
    const box = h("input", {
      type: "checkbox", "aria-label": one.entry.name,
      on: {
        change: () => {
          if (!turned.delete(one.entry.page)) turned.add(one.entry.page);
          update();
        },
      },
    });
    const tick = h("label", { class: "essential-tick", tip: app.text("essentials.tick") }, box);
    return { one, box, tick, element: h("div", { class: "essential" }, card(one), tick) };
  });
  const update = () => {
    for (const { one, box, tick } of ticks) {
      box.checked = ticked(one);
      tick.hidden = here(one) || app.state.fetching[one.entry.page] !== undefined;
    }
    const left = wanted();
    const size = app.state.i18n.size(left.reduce((sum, one) => sum + one.size, 0));
    all_.hidden = left.length === 0;
    done.hidden = !all.every(here);
    label.textContent = app.text(left.length === all.length ? "essentials.all" : "essentials.some", { size });
  };
  update();
  const element = h("div", { class: "essentials" },
    h("div", { class: "essentials-head" }, h("p", { class: "note" }, app.text("essentials.lead")), all_, done),
    h("div", { class: "mod-cards" }, ...ticks.map(({ element }) => element)));
  return { element, page: "", update };
}
