// SPDX-License-Identifier: GPL-3.0-only

// Demos: the matches a game recorded. They have a card of their own on the
// page of the game, beside the one to play from: the switch that lets the
// game record by itself, and the list, each watched with a click, renamed
// or thrown away.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Demo } from "../core/commands.ts";
import type { Extra } from "../core/types.ts";
import { h } from "../design/dom.ts";
import { button, segment } from "./controls.ts";
import { type Archive, openDemoArchive } from "./demo-archive.ts";
import { toast } from "./toast.ts";

/** The games whose recordings Deck16 lists. */
export const DEMO_GAMES: readonly string[] = ["ut99", "unreal", "ut2003", "ut2004", "ut3", "ut4", "unreal2"];
/** Of those, the ones Deck16 can have record: the match it starts, and with
 *  Unreal the mission of its story. */
const RECORDING_GAMES: readonly string[] = ["ut99", "unreal", "ut2003", "ut2004", "ut3", "ut4"];
/** The word that ends a recording in the console, where it is another. */
const STOPS: Readonly<Record<string, string>> = { ut3: "demostop" };
/** Where the core cannot have a game show a recording, the card says where
 *  to go instead: one has a menu of its own for them, one its console. */
const SHOWN_IN_GAME: Readonly<Record<string, "demos.inGame" | "demos.inConsole">> = {
  ut2004: "demos.inGame",
  unreal: "demos.inConsole",
};
/** The game that cannot record or show a match itself: the part of it for
 *  several does, and there a key begins a recording. Its card says so, and
 *  its recordings are watched in that part. */
const MADE_WITH: Readonly<Record<string, Extra>> = { unreal2: "xmp" };
/** The game that may hold a recording behind its table of scores until its
 *  button for being ready is pressed: one that begins before the match. */
const WAITS_FOR_READY: readonly string[] = ["ut3"];

/** The card shows the newest, so that it keeps its size. All of them, however
 *  many, are in a window of their own. */
const FIRST = 5;
/** As many missing files are called by their name; the rest is counted. */
const NAMED = 3;

/** What a game records once it is told to. Unreal Tournament records
 *  everything, the one of 2004 also on servers, the one of 2014 every match
 *  against bots, the others only what Deck16 starts: a match, or a mission
 *  of Unreal. */
type Records = "demos.autoAll" | "demos.autoStarted" | "demos.autoMission" | "demos.autoBots";
const RECORDS: Readonly<Record<string, Records>> = {
  ut99: "demos.autoAll",
  ut2004: "demos.autoStarted",
  unreal: "demos.autoMission",
  ut4: "demos.autoBots",
};
/** The game that keeps a recording as a folder and has no console command
 *  for one: nothing is dropped there, and what its card says of both is
 *  another line. */
const IN_FOLDERS: readonly string[] = ["ut4"];
const recordsText = (app: App, game: string): string => app.text(RECORDS[game] ?? "demos.autoMatch");

/** Files a game lacks, the first by name. `one` and `more` are the texts
 *  for a few and for many. */
export function lacksText(
  app: App, missing: readonly string[], one: "demos.lacks" | "demos.notFound" | "finds.recordingLacks",
  more: "demos.lacksMore" | "demos.notFoundMore" | "finds.recordingLacksMore",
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
  let demos: Demo[] = [];
  /** The window with all of them, while it is open. */
  let archive: Archive | null = null;
  /** Where a part of the game records: whether it is here, and its key. */
  let here = true;
  let key: string | null = null;
  /** The one that is being renamed, and the one whose files are missing:
   *  which, and whether they were looked for on the web. */
  let renaming: string | null = null;
  let lacking: { name: string; missing: string[]; looked: boolean; again: boolean } | null = null;
  /** The one whose missing files are being looked for, and whether that was
   *  stopped. How far it is stands in `status`, which outlives a new drawing. */
  let looking: { name: string; stopped: boolean } | null = null;
  const status = h("span", { role: "status" });
  /** What the search for the files of one is stopped by. */
  const keyOf = (name: string) => `demo:${game}:${name}`;

  /** Before a demo is watched, what it lacks is looked for and fetched. Only
   *  what was not found is said, and the game stays closed then. */
  const watch = async (demo: Demo, anyway: boolean) => {
    if (looking) return;
    if (!anyway) {
      const missing = await commands.demoLacks(game, demo.name).catch(() => null);
      // A second click may have come while that was asked.
      if (looking) return;
      if (missing && missing.length > 0) {
        const mine = { name: demo.name, stopped: false };
        const far = (percent: number) => (status.textContent = app.text("demos.looking", { percent }));
        looking = mine;
        lacking = null;
        far(0);
        draw();
        let after = { names: missing, looked: false };
        let failed = false;
        try {
          after = await commands.demoFetch(game, demo.name, keyOf(demo.name), ({ done, total }) =>
            far(total > 0 ? Math.min(99, Math.floor((done / total) * 100)) : 0));
        } catch (thrown) {
          failed = true;
          toast(app.errorText(thrown));
        }
        // Whoever went to another page meanwhile does not wait for it.
        const left = !card.isConnected;
        looking = null;
        // Stopped or not online, it is not known whether there is a place
        // that has them: it can be looked for again, or watched without.
        const again = mine.stopped || failed;
        if (after.names.length > 0) {
          lacking = { name: demo.name, missing: after.names, looked: after.looked && !again, again };
        }
        draw();
        if (after.names.length > 0 || again || left) return;
      }
    }
    archive?.close();
    void app.play(game, null, false, MADE_WITH[game] ?? null, { demo: demo.name });
  };
  const stopLooking = () => {
    if (!looking) return;
    looking.stopped = true;
    void commands.cancelMod(keyOf(looking.name));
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
  /** Throws many away, one after the other, and says how many are gone. */
  const trashMany = async (some: Demo[]) => {
    let gone = 0;
    let failed: unknown = null;
    for (const { name } of some) {
      try {
        await commands.trashDemo(game, name);
        gone += 1;
      } catch (thrown) {
        failed ??= thrown;
      }
    }
    if (failed) toast(app.errorText(failed));
    else toast(gone === 1 ? app.text("demos.trashed", { name: some[0]!.name }) : app.text("demos.trashedMany", { count: gone }));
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
    const looked = lacking?.looked === true;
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
          disabled: !app.canPlay(game) || looking !== null,
          onClick: () => watch(demo, missing !== null),
        }),
      looking?.name === demo.name && h("p", { class: "note" }, status, " ", word(app.text("install.cancel"), stopLooking)),
      missing &&
        h(
          "p",
          { class: "note problem", role: "alert" },
          lacksText(app, missing, looked ? "demos.notFound" : "demos.lacks", looked ? "demos.notFoundMore" : "demos.lacksMore"),
          " ",
          lacking?.again && word(app.text("common.retry"), () => void watch(demo, false)),
        ),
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

  /** What the card of such a game says before its list. */
  const byKey = () =>
    h(
      "p",
      { class: "note" },
      !here
        ? app.text("demos.xmpMissing")
        : key
          ? app.text("demos.xmpKey", { key })
          : app.text("demos.xmpConsole"),
    );

  const draw = () => {
    drawCard();
    // After the card: what says how far a search is stands in one place.
    archive?.draw();
  };
  const openArchive = () => {
    archive = openDemoArchive(app, game, { all: () => demos, row, trash: trashMany, closed: () => {
      archive = null;
      renaming = null;
      drawCard();
    } });
  };
  const drawCard = () => {
    // The newest, and one further down that something is said about.
    const shown = demos.filter(({ name }, i) => i < FIRST || name === looking?.name || name === lacking?.name);
    const more = demos.length > FIRST;
    const elsewhere = SHOWN_IN_GAME[game];
    const keyed = game in MADE_WITH;
    if (keyed && !here) {
      // Nothing records here, and nothing would show what is dropped.
      card.replaceChildren(
        h("p", { class: "note" }, app.text("demos.lead")),
        h("p", { class: "note" }, app.text("demos.xmpOnly")),
        byKey(),
      );
      return;
    }
    card.replaceChildren(
      h("p", { class: "note" }, app.text("demos.lead")),
      keyed ? h("p", { class: "note" }, app.text("demos.xmpOnly")) : "",
      keyed ? byKey() : "",
      RECORDING_GAMES.includes(game) ? auto() : "",
      demos.length
        ? h("div", { class: "demo-list" }, ...shown.map(row))
        : h("p", { class: "note none" }, app.text("demos.none")),
      more ? word(app.text("demos.showAll", { count: demos.length }), openArchive) : "",
      elsewhere && demos.length > 0 && !demos.some((demo) => demo.playable)
        ? h("p", { class: "note" }, app.text(elsewhere))
        : "",
      WAITS_FOR_READY.includes(game) && demos.some((demo) => demo.playable)
        ? h("p", { class: "note" }, app.text("demos.readyFirst"))
        : "",
      keyed && demos.some((demo) => demo.playable) ? h("p", { class: "note" }, app.text("demos.xmpEnd")) : "",
      IN_FOLDERS.includes(game)
        ? h("p", { class: "note others" }, app.text("demos.ownBar"))
        : h("p", { class: "note others" }, app.text("demos.others", { stop: STOPS[game] ?? "stopdemo" })),
    );
  };
  const load = async () => {
    try {
      const found = await commands.demos(game);
      here = found !== null;
      demos = found ?? [];
      if (game in MADE_WITH) key = await commands.demoKey(game).catch(() => null);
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
