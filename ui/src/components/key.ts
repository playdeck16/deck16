// SPDX-License-Identifier: GPL-3.0-only

// Asks for the key of a game whose own setup would have asked for it. The
// user types it once; Deck16 writes it where the game looks for it, shows it
// nowhere else and keeps no copy.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

/** How many characters each of the four groups of a key has. */
const signs = (game: string): number => (game === "ut3" ? 4 : 5);

/** Answers whether the game has its key now. `coming`: it is still being
 *  installed; then the key waits for it, or is asked for at the first start. */
export function askKey(app: App, game: string, coming = false): Promise<boolean> {
  return new Promise((resolve) => {
    const name = app.nameOf(game);
    let done = false;
    const problem = h("p", { class: "note problem", role: "alert", hidden: true });
    const field = h("input", {
      type: "text", class: "key-field", spellcheck: "false", autocomplete: "off", maxlength: "40",
      "aria-label": app.text("key.field"), placeholder: Array(4).fill("X".repeat(signs(game))).join("-"),
    });
    const keep = async () => {
      try {
        done = await commands.setKey(game, field.value);
        if (done) {
          await app.refreshInstalled();
          toast(app.text(coming ? "key.waits" : "key.kept", { game: name }));
          close();
          return;
        }
        problem.textContent = app.text("key.wrong", { signs: signs(game) });
      } catch (thrown) {
        problem.textContent = app.errorText(thrown);
      }
      problem.hidden = false;
      field.focus();
    };
    const form = h(
      "form",
      { class: "key-form", on: { submit: (event) => {
        event.preventDefault();
        void keep();
      } } },
      field,
      problem,
      h(
        "div",
        { class: "find-buttons" },
        button({ label: app.text("key.keep"), kind: "primary", onClick: () => void keep() }),
        button({ label: app.text(coming ? "key.later" : "install.cancel"), onClick: () => close() }),
      ),
    );
    const close = openDialog(
      app,
      app.text("key.title", { game: name }),
      h("p", { class: "lead" }, app.text("key.lead", { game: name })),
      coming ? h("p", {}, app.text("key.nowOrLater")) : null,
      form,
      h("p", { class: "note" }, app.text("key.note")),
    );
    const dialog = form.closest("dialog")!;
    dialog.addEventListener("close", () => resolve(done), { once: true });
    field.focus();
  });
}
