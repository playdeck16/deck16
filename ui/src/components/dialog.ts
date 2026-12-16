// SPDX-License-Identifier: GPL-3.0-only

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

/** Opens a window inside the window. Escape, the cross and a click outside
 * close it, and so does the function it returns. */
export function openDialog(app: App, title: string, ...content: (HTMLElement | null)[]): () => void {
  const heading = h("h2", { id: "dialog-title" }, title);
  const dialog = h(
    "dialog",
    { class: "dialog", "aria-labelledby": "dialog-title" },
    h(
      "div",
      { class: "glass dialog-card" },
      h(
        "button",
        {
          type: "button",
          class: "dialog-close",
          "aria-label": app.text("common.close"),
          on: { click: () => dialog.close() },
        },
        icon("close", 20),
      ),
      h("div", { class: "dialog-body" }, heading, ...content),
    ),
  );
  dialog.addEventListener("pointerdown", (event) => {
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
  return () => dialog.close();
}
