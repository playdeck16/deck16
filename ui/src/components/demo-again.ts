// SPDX-License-Identifier: GPL-3.0-only

// A game was left right after it was to show a demo. Now and then its
// picture stays black then, and one more start shows it.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

/** Asks whether to start the demo once more. Closing the question in any
 *  other way means no. */
export function askAgain(app: App, game: string): Promise<boolean> {
  return new Promise((resolve) => {
    let again = false;
    const actions = h(
      "div",
      { class: "actions" },
      button({
        label: app.text("demos.again"), kind: "primary",
        onClick: () => {
          again = true;
          close();
        },
      }),
      button({ label: app.text("install.cancel"), onClick: () => close() }),
    );
    const close = openDialog(
      app,
      app.text("demos.black"),
      h("p", { class: "lead" }, app.text("demos.blackLead", { game })),
      actions,
    );
    actions.closest("dialog")!.addEventListener("close", () => resolve(again), { once: true });
  });
}
