// SPDX-License-Identifier: GPL-3.0-only

// Something that takes the whole window for itself, over everything else:
// a manual to read, a scan to look at closely.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";

export interface Stage {
  readonly element: HTMLDialogElement;
  close(): void;
}

/** Escape and the cross close it. `closed` is called once. */
export function openStage(
  app: App,
  title: string,
  kind: string,
  tools: HTMLElement[],
  content: HTMLElement,
  closed: () => void = () => {},
): Stage {
  const close = () => element.close();
  const heading = h("h2", { tabindex: "-1", autofocus: true }, title);
  const element = h(
    "dialog",
    { class: `stage-window ${kind}`, "aria-label": title },
    h(
      "header",
      {},
      heading,
      ...tools,
      h(
        "button",
        { type: "button", class: "dialog-close", "aria-label": app.text("common.close"), on: { click: close } },
        icon("close", 20),
      ),
    ),
    content,
  );
  element.addEventListener("close", () => {
    closed();
    element.remove();
  });
  document.body.append(element);
  element.showModal();
  return { element, close };
}
