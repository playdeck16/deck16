// SPDX-License-Identifier: GPL-3.0-only

// Covers the window while files are held over it, so it is plain that they
// can be let go anywhere.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

export function showDropZone(app: App): void {
  hideDropZone();
  const zone = h(
    "div",
    { class: "drop-zone", role: "status" },
    h(
      "div",
      {},
      icon("download", 46),
      h("b", {}, app.text("drop.title")),
      h("span", {}, app.text("drop.text")),
    ),
  );
  // An open dialog covers the rest of the page.
  (document.querySelector("dialog[open]") ?? document.body).append(zone);
}

export function hideDropZone(): void {
  document.querySelector(".drop-zone")?.remove();
}
