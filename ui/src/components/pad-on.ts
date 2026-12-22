// SPDX-License-Identifier: GPL-3.0-only

// A game that takes a controller and nothing else is about to start, and
// none is switched on.

import type { App } from "../app.ts";
import { pads } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

/** How often to look for a controller while the question is open. */
const LOOK_EVERY = 700;

/** Whether the question has to be asked at all. */
export async function lacksPad(app: App, game: string): Promise<boolean> {
  if (!app.state.consoles[game]?.needs_pad) return false;
  // Not knowing is no reason to hold anybody up.
  return (await pads().catch(() => null))?.length === 0;
}

/**
 * Asks to switch the controller on, and goes on by itself as soon as there
 * is one. Answers whether to go on with the start.
 */
export function askForPad(app: App, game: string): Promise<boolean> {
  return new Promise((resolve) => {
    let start = false;
    const actions = h(
      "div",
      { class: "actions" },
      button({
        label: app.text("padOn.anyway"), kind: "primary",
        onClick: () => {
          start = true;
          close();
        },
      }),
      button({ label: app.text("install.cancel"), onClick: () => close() }),
    );
    const close = openDialog(
      app,
      app.text("padOn.title"),
      h("p", { class: "lead" }, app.text("padOn.lead", { game })),
      actions,
    );
    const dialog = actions.closest("dialog")!;
    let looking = false;
    const look = window.setInterval(async () => {
      if (looking) return;
      looking = true;
      const [found] = await pads().catch(() => []);
      looking = false;
      if (!found || !dialog.open) return;
      start = true;
      toast(app.text("padOn.found", { name: found.name }));
      close();
    }, LOOK_EVERY);
    dialog.addEventListener(
      "close",
      () => {
        clearInterval(look);
        resolve(start);
      },
      { once: true },
    );
  });
}
