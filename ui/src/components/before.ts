// SPDX-License-Identifier: GPL-3.0-only

// What someone should know before a game starts for the first time, because
// the game itself does not say it well. Told once for each game.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

const HINTS: Record<string, { title: TextKey; text: TextKey; link?: string; linkText?: TextKey }> = {
  ut3: { title: "before.ut3Title", text: "before.ut3" },
  ut4: { title: "before.ut4Title", text: "before.ut4", link: "ut4-account", linkText: "online.ut4Link" },
};

export const hasHint = (game: string): boolean => game in HINTS;

/** Answers whether to go on with the start. */
export function tellBefore(app: App, game: string): Promise<boolean> {
  const { title, text, link, linkText } = HINTS[game]!;
  return new Promise((resolve) => {
    let start = false;
    const actions = h(
      "div",
      { class: "find-buttons" },
      button({
        label: app.text("game.play"), icon: "play", kind: "primary",
        onClick: () => {
          start = true;
          close();
        },
      }),
      link && linkText ? button({ label: `${app.text(linkText)} ↗`, tip: app.text("mods.leaves"), onClick: () => void app.openLink(link) }) : null,
    );
    const close = openDialog(app, app.text(title), h("p", { class: "lead" }, app.text(text)), actions);
    actions.closest("dialog")!.addEventListener("close", () => resolve(start), { once: true });
  });
}
