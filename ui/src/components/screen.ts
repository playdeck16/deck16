// SPDX-License-Identifier: GPL-3.0-only

import type { App } from "../app.ts";
import type { Screen } from "../core/types.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

/** Asks how a game should open. Null if the question was closed. */
export function askScreen(app: App, game: string): Promise<Screen | null> {
  return new Promise((done) => {
    let answer: Screen | null = null;
    // Empty at first, and drawn by us: the one of the system looks filled
    // on a dark page before it is ticked.
    const remember = h("input", { type: "checkbox", class: "tick" });
    remember.checked = false;
    const choose = (screen: Screen) => {
      answer = screen;
      if (remember.checked) app.setScreen(screen);
      close();
    };
    const close = openDialog(
      app,
      app.text("screen.title", { game }),
      h("p", { class: "lead" }, app.text("screen.lead")),
      h(
        "div",
        { class: "actions" },
        button({
          label: app.text("screen.fullscreen"),
          kind: "primary",
          onClick: () => choose("fullscreen"),
        }),
        button({ label: app.text("screen.window"), onClick: () => choose("window") }),
      ),
      h("label", { class: "check" }, remember, h("span", {}, app.text("screen.remember"))),
    );
    remember.closest("dialog")!.addEventListener("close", () => done(answer));
  });
}
