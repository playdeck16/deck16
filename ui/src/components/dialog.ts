// SPDX-License-Identifier: GPL-3.0-only

import type { App } from "../app.ts";
import { h, sentences } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

/** A window inside the window that can be set aside and brought back. */
export interface Dialog {
  /** Closes it for good. */
  close(): void;
  /** Takes it off the screen without ending what it is for. */
  hide(): void;
  /** Brings it back. */
  show(): void;
  readonly hidden: boolean;
}

interface Ways {
  /** Asked when the user wants out by Escape, the cross or a click outside.
   *  False keeps the window, or lets the asked one set it aside. */
  leave?: () => boolean;
  /** Called once, when it is closed for good. */
  closed?: () => void;
}

/** A dialog for work that goes on while it is not looked at. */
export function openWorkDialog(app: App, title: string, ways: Ways, ...content: (HTMLElement | null)[]): Dialog {
  const leave = ways.leave ?? (() => true);
  let hidden = false;
  let ended = false;
  const end = () => {
    if (ended) return;
    ended = true;
    if (dialog.open) dialog.close();
    dialog.remove();
    ways.closed?.();
  };
  const out = () => {
    if (leave()) end();
  };
  // Opened by a click the cross would have a frame around it from the start.
  // The heading takes the focus; the first Tab goes to the cross.
  const heading = h("h2", { id: "dialog-title", tabindex: "-1", autofocus: true }, title);
  const dialog = h(
    "dialog",
    { class: "dialog", "aria-labelledby": "dialog-title" },
    h(
      "div",
      { class: "glass dialog-card" },
      // Stays where it is while what is below it moves.
      h(
        "header",
        { class: "dialog-head" },
        heading,
        h(
          "button",
          {
            type: "button",
            class: "dialog-close",
            "aria-label": app.text("common.close"),
            on: { click: out },
          },
          icon("close", 20),
        ),
      ),
      h("div", { class: "dialog-body" }, ...content),
    ),
  );
  dialog.addEventListener("pointerdown", (event) => {
    if (event.target === dialog) out();
  });
  // Escape.
  dialog.addEventListener("cancel", (event) => {
    event.preventDefault();
    out();
  });
  // Closed by something else than the ways above. Set aside and brought
  // back at once, it is open again by the time this is heard.
  dialog.addEventListener("close", () => {
    if (!hidden && !dialog.open) end();
  });
  for (const lead of dialog.querySelectorAll<HTMLElement>("p.lead")) {
    if (lead.childElementCount === 0) lead.replaceChildren(...sentences(lead.textContent).filter((part) => part !== false && part != null));
  }
  document.body.append(dialog);
  dialog.showModal();
  return {
    close: end,
    hide: () => {
      if (ended) return;
      hidden = true;
      dialog.close();
    },
    show: () => {
      if (ended) return;
      hidden = false;
      if (!dialog.open) dialog.showModal();
    },
    get hidden() {
      return hidden;
    },
  };
}

/** Opens a window inside the window. Escape, the cross and a click outside
 * close it, and so does the function it returns. */
export function openDialog(app: App, title: string, ...content: (HTMLElement | null)[]): () => void {
  return openWorkDialog(app, title, {}, ...content).close;
}
