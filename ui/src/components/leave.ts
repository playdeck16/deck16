// SPDX-License-Identifier: GPL-3.0-only

// Leave the running game, or go on playing?

import type { App } from "../app.ts";
import { endGame, returnToGame } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

let open = false;

export function askToLeave(app: App): void {
  const game = app.state.playing;
  if (!game || open || !app.holdsGame) return;
  open = true;
  let leave = false;
  const close = openDialog(
    app,
    app.text("leave.title", { game: app.nameOf(game) }),
    h("p", { class: "lead" }, app.text("leave.lead")),
    h(
      "div",
      { class: "actions" },
      button({ label: app.text("leave.goOn"), icon: "play", kind: "primary", onClick: () => close() }),
      button({
        label: app.text("leave.leave"),
        onClick: () => {
          leave = true;
          close();
        },
      }),
    ),
  );
  const dialog = [...document.querySelectorAll("dialog[open]")].at(-1)!;
  // Enter goes on with the game, whatever was pressed by mistake.
  dialog.querySelector<HTMLElement>(".btn")?.focus();
  // If the game ends by itself, there is nothing left to ask.
  const forget = app.store.subscribe((state) => {
    if (state.playing === null) close();
  });
  dialog.addEventListener("close", () => {
    open = false;
    forget();
    if (app.state.playing !== game) return;
    // Closing the question in any other way means: go on.
    void (leave ? endGame() : returnToGame());
  });
}
