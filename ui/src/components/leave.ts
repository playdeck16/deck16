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
  if (!game || open || !app.holdsGame || app.state.leaving) return;
  open = true;
  let leave = false;
  const asked = performance.now();
  const goOn = button({ label: app.text("leave.goOn"), icon: "play", kind: "primary", onClick: () => close() });
  // What the controller goes on with while no button has the focus, see
  // `padInDialog` in main.ts.
  goOn.dataset["goesOn"] = "";
  const close = openDialog(
    app,
    app.text("leave.title", { game: app.nameOf(game) }),
    h("p", { class: "lead" }, app.text("leave.lead")),
    h(
      "div",
      { class: "actions" },
      goOn,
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
  // Enter goes on with the game, whatever was pressed by mistake. The focus
  // stays on the heading, as in every other window: given to the button, it
  // drew the mark of the keyboard into it, a line inside its edge, without
  // a key having led there. On a button a key did lead to, Enter presses
  // that button, and there the mark is as on every other one.
  dialog.addEventListener("keydown", (event) => {
    const { key, target, repeat } = event as KeyboardEvent;
    // Shift and Escape lead here, and still held, the same Escape would
    // answer the question at once.
    if (key === "Escape" && (repeat || performance.now() - asked < 500)) return event.preventDefault();
    if (key !== "Enter" || target instanceof HTMLButtonElement) return;
    event.preventDefault();
    close();
  });
  // If the game ends by itself, there is nothing left to ask.
  const forget = app.store.subscribe((state) => {
    if (state.playing === null) close();
  });
  dialog.addEventListener("close", () => {
    open = false;
    forget();
    if (app.state.playing !== game) return;
    // Closing the question in any other way means: go on.
    if (!leave) return void returnToGame();
    // That can take a moment, and whoever sees nothing happen clicks again.
    app.store.set({ leaving: true });
    void endGame();
  });
}
