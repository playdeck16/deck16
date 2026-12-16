// SPDX-License-Identifier: GPL-3.0-only

import { h } from "../design/dom.ts";

/** A short message at the lower edge that leaves by itself. */
export function toast(text: string): void {
  document.querySelector(".toast")?.remove();
  const element = h("div", { class: "toast", role: "status" }, text);
  // An open dialog covers the rest of the page, also for screen readers.
  (document.querySelector("dialog[open]") ?? document.body).append(element);
  setTimeout(() => element.remove(), Math.max(5000, text.length * 70));
}
