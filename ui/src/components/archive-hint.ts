// SPDX-License-Identifier: GPL-3.0-only

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";

/** Where to look when the own disc is long gone. The name is the link. */
export function archiveHint(app: App): HTMLElement {
  const [before = "", after = ""] = app.text("disc.archive").split("{archive}");
  return h(
    "span",
    {},
    before,
    h(
      "button",
      { type: "button", class: "link", on: { click: () => void app.openLink("internet-archive-home") } },
      "Internet Archive",
    ),
    after,
  );
}
