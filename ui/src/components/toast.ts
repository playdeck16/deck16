// SPDX-License-Identifier: GPL-3.0-only

import { h } from "../design/dom.ts";

/** A short message at the lower edge that leaves by itself. `action` is one
 *  thing to do about it, such as undoing what it tells. */
export function toast(text: string, action?: { label: string; run: () => void }): void {
  document.querySelector(".toast")?.remove();
  let over = false;
  const element = h("div", { class: "toast", role: "status" }, text);
  if (action) {
    element.append(
      h("button", { type: "button", class: "link", on: { click: () => ((over = true), element.remove(), action.run()) } }, action.label),
    );
  }
  // An open dialog covers the rest of the page, also for screen readers.
  const dialog = document.querySelector("dialog[open]");
  (dialog ?? document.body).append(element);
  // "Saved" is said as the dialog leaves, and must not leave with it. The
  // dialog may be gone from the page by the time it tells that it closed.
  const stay = () => !over && !document.querySelector(".toast") && document.body.append(element);
  dialog?.addEventListener("close", () => (element.remove(), stay()), { once: true });
  setTimeout(() => (over = true, element.remove()), Math.max(action ? 12_000 : 5000, text.length * 70));
}
