// SPDX-License-Identifier: GPL-3.0-only

// Demos: the matches a game recorded. They have a card of their own on the
// page of the game, beside the one to play from: the switch that lets the
// game record by itself, and the list, each watched with a click, renamed
// or thrown away.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Demo } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button, segment } from "./controls.ts";
import { toast } from "./toast.ts";

/** The games whose recordings Deck16 lists, and lets them record. */
export const DEMO_GAMES: readonly string[] = ["ut99", "ut2003", "ut2004"];
/** Of those, the one that has a menu of its own for its recordings. Where
 *  the core cannot have it show one, the card says where to go instead. */
const SHOWN_IN_GAME: readonly string[] = ["ut2004"];

/** The list opens with this many, so that the card keeps its size; the rest
 *  comes after a click, and is leafed through inside the card. */
const FIRST = 3;
/** As many missing files are called by their name; the rest is counted. */
const NAMED = 3;

/** What a game records once it is told to. Unreal Tournament records
 *  everything, the one of 2004 also on servers, the one of 2003 only the
 *  match Deck16 starts. */
const recordsText = (app: App, game: string): string =>
  app.text(game === "ut99" ? "demos.autoAll" : game === "ut2004" ? "demos.autoStarted" : "demos.autoMatch");

/** Files a game lacks, the first by name. `one` and `more` are the texts
 *  for a few and for many. */
export function lacksText(
  app: App, missing: readonly string[], one: "demos.lacks" | "finds.recordingLacks",
  more: "demos.lacksMore" | "finds.recordingLacksMore",
): string {
  const list = new Intl.ListFormat(app.state.i18n.language, { type: "conjunction" });
  const rest = missing.length - NAMED;
  return rest > 1
    ? app.text(more, { names: list.format(missing.slice(0, NAMED)), count: rest })
    : app.text(one, { names: list.format(missing) });
}

/** The switch and the list of a game, for its card "Demos". */
export function demoRows(app: App, game: string): HTMLElement {
  const card = h("div", { class: "demos" }, h("p", { class: "note" }, "…"));
  const { i18n } = app.state;
  const when = (time: number) =>
    new Intl.DateTimeFormat(i18n.language, { dateStyle: "medium", timeStyle: "short" }).format(time * 1000);
  /** All of them, and whether more than the first are shown. */
  let demos: Demo[] = [];
  let all = false;
  /** The one that is being renamed, and the one whose files are missing. */
  let renaming: string | null = null;
  let lacking: { name: string; missing: string[] } | null = null;

  const watch = async (demo: Demo, anyway: boolean) => {
    if (!anyway) {
      const missing = await commands.demoLacks(game, demo.name).catch(() => null);
      if (missing && missing.length > 0) {
        lacking = { name: demo.name, missing };
        draw();
        return;
      }
    }
    void app.play(game, null, false, null, { demo: demo.name });
  };
  const trash = async (demo: Demo) => {
    try {
      await commands.trashDemo(game, demo.name);
      toast(app.text("demos.trashed", { name: demo.name }));
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
    await load();
  };
  /** A small word to click, beside the others of its row. */
  const word = (label: string, run: () => void, tip?: string) =>
    h("button", { type: "button", class: "link", tip, on: { click: run } }, label);

  /** The row of one that gets another name. */
  const renameRow = (demo: Demo) => {
    const problem = h("p", { class: "note problem", role: "alert", hidden: true });
    const hint = h("p", { class: "note" }, app.text("demos.nameHint"));
    const field = h("input", {
      type: "text", class: "demo-field", spellcheck: "false", autocomplete: "off", maxlength: "64",
      "aria-label": app.text("demos.newName"), value: demo.name,
    });
    const over = () => {
      renaming = null;
      draw();
    };
    const keep = async () => {
      try {
        await commands.renameDemo(game, demo.name, field.value);
        renaming = null;
        await load();
      } catch (thrown) {
        // It says what a name may be made of, as the hint did.
        problem.textContent = app.errorText(thrown);
        problem.hidden = false;
        hint.hidden = true;
        field.focus();
      }
    };
    const form = h(
      "form",
      {
        class: "demo renaming",
        on: {
          submit: (event) => {
            event.preventDefault();
            void keep();
          },
          keydown: (event) => {
            if ((event as KeyboardEvent).key !== "Escape") return;
            // Only the name is given up, nothing around it.
            event.preventDefault();
            event.stopPropagation();
            over();
          },
        },
      },
      field,
      h(
        "div",
        { class: "actions" },
        button({ label: app.text("demos.rename"), kind: "primary", small: true, onClick: keep }),
        button({ label: app.text("install.cancel"), small: true, onClick: over }),
      ),
      hint,
      problem,
    );
    queueMicrotask(() => {
      field.focus();
      field.select();
    });
    return form;
  };

  /** One of them: its name, when it was made, and what can be done with it. */
  const row = (demo: Demo) => {
    if (renaming === demo.name) return renameRow(demo);
    const missing = lacking?.name === demo.name ? lacking.missing : null;
    return h(
      "div",
      { class: missing ? "demo lacking" : "demo" },
      h(
        "div",
        {},
        h("b", {}, demo.name),
        h(
          "p",
          { class: "demo-what" },
          h("span", {}, `${when(demo.time)} · ${i18n.size(demo.size)}`),
          h(
            "span",
            { class: "demo-words" },
            word(app.text("demos.rename"), () => {
              renaming = demo.name;
              draw();
            }),
            word(
              app.text("expert.show"),
              () => void commands.showDemo(game, demo.name).catch((thrown) => toast(app.errorText(thrown))),
            ),
            word(app.text("demos.trash"), () => void trash(demo), app.text("demos.trashTip")),
          ),
        ),
      ),
      demo.playable &&
        button({
          label: app.text(missing ? "demos.anyway" : "demos.watch"),
          icon: "play",
          small: true,
          disabled: !app.canPlay(game),
          onClick: () => watch(demo, missing !== null),
        }),
      missing && h("p", { class: "note problem", role: "alert" }, lacksText(app, missing, "demos.lacks", "demos.lacksMore")),
    );
  };

  /** Lets the game record by itself from now on, and says what that means. */
  const auto = () =>
    h(
      "div",
      { class: "demo-switch" },
      h("b", {}, app.text("demos.auto")),
      segment<"off" | "on">(
        app.text("demos.auto"),
        [
          { value: "off", label: app.text("style.off") },
          { value: "on", label: app.text("style.on") },
        ],
        app.state.recording[game] === true ? "on" : "off",
        (value) => void app.setRecording(game, value === "on"),
      ),
      h("p", { class: "note" }, recordsText(app, game)),
    );

  const draw = () => {
    const shown = all ? demos : demos.slice(0, FIRST);
    const more = demos.length - shown.length;
    card.replaceChildren(
      h("p", { class: "note" }, app.text("demos.lead")),
      auto(),
      demos.length
        ? h("div", { class: all ? "demo-list all" : "demo-list" }, ...shown.map(row))
        : h("p", { class: "note none" }, app.text("demos.none")),
      more > 0
        ? word(app.text("demos.more", { count: String(more) }), () => {
            all = true;
            draw();
          })
        : "",
      SHOWN_IN_GAME.includes(game) && demos.length > 0 && !demos.some((demo) => demo.playable)
        ? h("p", { class: "note" }, app.text("demos.inGame"))
        : "",
      h("p", { class: "note others" }, app.text("demos.others")),
    );
  };
  const load = async () => {
    try {
      demos = (await commands.demos(game)) ?? [];
      if (lacking && !demos.some((demo) => demo.name === lacking?.name)) lacking = null;
      draw();
    } catch (thrown) {
      card.replaceChildren(h("p", { class: "note" }, app.errorText(thrown)));
    }
  };
  // New ones may be dropped while the list is open, and a game that has just
  // ended may have left one.
  let there = false;
  const forget = app.store.subscribe((_, changed) => {
    there ||= card.isConnected;
    // Taken off the page: that was it. Not yet on it: nothing to show.
    if (!card.isConnected) {
      if (there) forget();
    } else if (changed.has("demosBrought") || changed.has("playing")) void load();
    else if (changed.has("recording")) draw();
  });
  void load();
  return card;
}
