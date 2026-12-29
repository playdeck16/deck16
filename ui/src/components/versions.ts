// SPDX-License-Identifier: GPL-3.0-only

// The emulators and Wine come in versions, and Deck16 fetches new ones by
// itself. The version before always stays, so there is a way back: in the
// settings, and offered here when a game falls over right after a new
// version came. Which versions there are and which one runs is the core's.

import type { App } from "../app.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";
import * as commands from "../core/commands.ts";
import type { ComponentState, VersionOffer } from "../core/types.ts";
import { h } from "../design/dom.ts";

/** One line per program, with the way back or forward. Fills itself. */
export function versionRows(app: App): HTMLElement {
  const rows = h("div", { class: "glass rows" }, h("p", { class: "note" }, "…"));
  const draw = (states: ComponentState[]) => {
    if (states.length === 0) {
      rows.replaceChildren(h("p", { class: "note" }, app.text("versions.none")));
      return;
    }
    rows.replaceChildren(...states.map(line));
  };
  const choose = async (state: ComponentState, back: boolean) => {
    try {
      const states = await commands.chooseVersion(state.id, back);
      draw(states);
      const now = states.find((other) => other.id === state.id);
      toast(app.text("versions.done", { name: state.name, version: now?.version ?? "" }));
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
  };
  const line = (state: ComponentState) => {
    const { name, version, newest, previous } = state;
    const text = state.back
      ? app.text("versions.wentBack", { version, newest })
      : state.waiting
        ? app.text("versions.waiting", { version, newest })
        : app.text("versions.inUse", { version });
    const control = state.back
      ? button({
          label: app.text("versions.forward", { version: newest }),
          small: true,
          onClick: () => void choose(state, false),
        })
      : previous && !state.waiting
        ? button({
            label: app.text("versions.back", { version: previous }),
            small: true,
            onClick: () => void choose(state, true),
          })
        : null;
    return h("div", { class: "row" }, h("div", {}, h("b", {}, name), h("span", {}, text)), control);
  };
  commands.components().then(draw, () => draw([]));
  return rows;
}

/** Asks whether to go back, after a game fell over with a new version. */
export function offerWayBack(app: App, game: string, offer: VersionOffer): void {
  const { id, name, from, to } = offer;
  offerBack(app, game, {
    text: app.text("versions.offerText", { name, from, to }),
    note: app.text("versions.offerNote"),
    label: app.text("versions.back", { version: to }),
    done: app.text("versions.done", { name, version: to }),
    back: () => commands.chooseVersion(id, true),
  });
}

/** Asks whether to take the saves from before, after an emulator fell over
 *  in the middle of a game. */
export function offerFormerSaves(app: App, game: string, name: string): void {
  offerBack(app, name, {
    text: app.text("saves.offerText"),
    note: app.text("saves.offerNote"),
    label: app.text("saves.back"),
    done: app.text("saves.done"),
    back: () => commands.takeFormerSaves(game),
  });
}

interface WayBack {
  text: string;
  note: string;
  label: string;
  done: string;
  back: () => Promise<unknown>;
}

function offerBack(app: App, game: string, way: WayBack): void {
  const problem = h("p", { class: "note problem", role: "alert", hidden: true });
  const back = async () => {
    try {
      await way.back();
      close();
      toast(way.done);
    } catch (thrown) {
      problem.textContent = app.errorText(thrown);
      problem.hidden = false;
    }
  };
  const close = openDialog(
    app,
    app.text("versions.offerTitle", { game }),
    h("p", { class: "lead" }, way.text),
    h("p", { class: "note" }, way.note),
    problem,
    h(
      "div",
      { class: "find-buttons" },
      button({ label: way.label, kind: "primary", onClick: () => void back() }),
      button({ label: app.text("versions.offerKeep"), onClick: () => close() }),
    ),
  );
}
