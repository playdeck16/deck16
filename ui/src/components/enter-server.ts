// SPDX-License-Identifier: GPL-3.0-only

// Takes the address of a server that is on no list: one of a friend, or one
// in the same house. The core reads it and says whether it is one.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { SavedServers } from "../core/types.ts";
import { passwordFits } from "../data/servers.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { button } from "./controls.ts";
import { openWorkDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

/** What the games take if nobody names a port. */
const USUAL_PORT = 7777;

export interface Taken {
  address: string;
  saved: SavedServers;
  password: string;
  /** Straight into the game, not only a look at the server. */
  join: boolean;
}

/** `changed` hears of every other change to what is saved.
 *  `cannotJoin`: why the game cannot be started now, if so. `life` ends when
 *  the page this belongs to is left. */
export function enterServer(
  app: App, game: string, { typed }: SavedServers, cannotJoin: string | null,
  life: AbortSignal, took: (taken: Taken) => void, changed: (saved: SavedServers) => void,
): void {
  let closed = false;
  let busy = false;
  const problem = h("p", { class: "note problem", role: "alert", hidden: true });
  const say = (text: string) => {
    problem.textContent = text;
    problem.hidden = false;
  };
  const field = h("input", {
    type: "text", class: "line-field", spellcheck: "false", autocomplete: "off", autocapitalize: "off", maxlength: "300",
    placeholder: `192.168.0.5:${USUAL_PORT}`,
  });
  const password = h("input", { type: "password", class: "line-field", autocomplete: "off", maxlength: "60" });
  const keep = h("input", { type: "checkbox", class: "tick" });

  const go = async (join: boolean): Promise<void> => {
    if (busy) return;
    problem.hidden = true;
    if (!passwordFits(password.value)) {
      say(app.text("error.server-password-wrong"));
      password.focus();
      return;
    }
    const word = password.value;
    const favourite = keep.checked;
    busy = true;
    try {
      const { address, saved } = await commands.enterServer(game, field.value);
      let now = saved;
      if (favourite && !closed) {
        // Too many of them is no reason to stay away from the server.
        now = await commands.setFavourite(game, address, true).catch((thrown) => {
          toast(app.errorText(thrown));
          return saved;
        });
      }
      // Whoever closed the window meanwhile does not want to go there.
      const wanted = !closed;
      dialog.close();
      if (life.aborted) return;
      if (wanted) took({ address, saved: now, password: word, join });
      else changed(now);
    } catch (thrown) {
      if (closed) return;
      say(app.errorText(thrown));
      field.focus();
    } finally {
      busy = false;
    }
  };
  const joinButton = button({
    label: app.text("servers.join"), icon: "play", kind: "primary", disabled: cannotJoin !== null, onClick: () => go(true),
  });
  const lookButton = button({ label: app.text("servers.look"), icon: "eye", onClick: () => go(false) });

  const list = h("ul", { class: "typed-servers" });
  const drawTyped = (all: SavedServers["typed"]) => {
    known.hidden = all.length === 0;
    list.replaceChildren(
      ...all.map(({ address, name }) =>
        h(
          "li",
          {},
          h(
            "button",
            {
              type: "button",
              class: "typed-server",
              on: {
                click: () => {
                  field.value = address;
                  problem.hidden = true;
                  field.focus();
                },
              },
            },
            h("span", {}, name),
            name === address ? null : h("small", {}, address),
          ),
          h(
            "button",
            {
              type: "button",
              class: "typed-forget",
              tip: app.text("servers.forget"),
              "aria-label": `${app.text("servers.forget")}: ${name}`,
              on: {
                click: async () => {
                  try {
                    const saved = await commands.forgetServer(game, address);
                    drawTyped(saved.typed);
                    changed(saved);
                    field.focus();
                  } catch (thrown) {
                    say(app.errorText(thrown));
                  }
                },
              },
            },
            icon("close", 13),
          ),
        ),
      ),
    );
  };
  const known = h("div", { class: "typed-known" }, h("b", {}, app.text("servers.typed")), list);

  const form = h(
    "form",
    {
      class: "enter-server",
      on: {
        submit: (event) => {
          event.preventDefault();
          // The same as the button, so that a second Enter starts nothing twice.
          (cannotJoin === null ? joinButton : lookButton).click();
        },
      },
    },
    h("label", {}, h("span", {}, app.text("servers.enterField")), field),
    h("label", {}, h("span", {}, app.text("servers.enterPassword")), password),
    h("label", { class: "check" }, keep, h("span", {}, app.text("servers.enterKeep"))),
    problem,
    cannotJoin === null ? null : h("p", { class: "note" }, cannotJoin),
    // Without one of its own the Enter key sends no form of two fields.
    h("button", { type: "submit", hidden: true, tabindex: "-1", "aria-hidden": "true" }),
    h("div", { class: "find-buttons" }, joinButton, lookButton),
  );
  drawTyped(typed);
  const leave = () => dialog.close();
  const dialog = openWorkDialog(
    app,
    app.text("servers.enterTitle"),
    {
      closed: () => {
        closed = true;
        life.removeEventListener("abort", leave);
      },
    },
    h("p", { class: "lead" }, app.text("servers.enterLead", { port: USUAL_PORT })),
    form,
    known,
  );
  life.addEventListener("abort", leave);
  field.focus();
}
