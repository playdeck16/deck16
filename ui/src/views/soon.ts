// SPDX-License-Identifier: GPL-3.0-only

// Pages for what is planned. They say so plainly and show no made-up data.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";
import type { MakeView } from "./view.ts";

const soon =
  (title: TextKey, lead: TextKey, points: TextKey[]): MakeView =>
  (app: App) => ({
    element: h(
      "section",
      { class: "page" },
      h("h2", {}, app.text(title)),
      h("p", { class: "lead" }, app.text(lead)),
      h(
        "div",
        { class: "glass soon" },
        h("span", { class: "badge" }, app.text("common.later")),
        h("ul", {}, ...points.map((point) => h("li", {}, app.text(point)))),
        h("p", { class: "note" }, app.text("soon.note")),
      ),
    ),
  });

export const servers = soon("nav.servers", "soon.serversLead", [
  "soon.servers1",
  "soon.servers2",
  "soon.servers3",
]);
export const mods = soon("nav.mods", "soon.modsLead", ["soon.mods1", "soon.mods2", "soon.mods3"]);
export const vault = soon("nav.vault", "soon.vaultLead", [
  "soon.vault1",
  "soon.vault2",
  "soon.vault3",
]);
