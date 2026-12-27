// SPDX-License-Identifier: GPL-3.0-only

// The window after something was dropped: everything Deck16 found in it,
// what it is and where it would go. The user takes all of it, a part, or
// nothing.

import type { App } from "../app.ts";
import { chipCorner } from "./activity.ts";
import { button, segment } from "./controls.ts";
import { lacksText } from "./demos.ts";
import { openWorkDialog } from "./dialog.ts";
import { toast } from "./toast.ts";
import * as commands from "../core/commands.ts";
import { roomFor } from "../core/queue.ts";
import type { Brought, Find, InstallProgress, Looking } from "../core/types.ts";
import { COMING } from "../data/coming.ts";
import { MOD_GAMES } from "../data/mods.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";

const CONSOLES = {
  xbox: "Xbox", xbox360: "Xbox 360", playstation2: "PlayStation 2", playstation3: "PlayStation 3", dreamcast: "Dreamcast",
} as const;
const SYSTEMS = { macos: "macOS", windows: "Windows", linux: "Linux" } as const;
/** A file Deck16 would fetch otherwise, by what it is for. */
const PARTS: Record<string, TextKey> = {
  patch: "finds.patch",
  disc: "finds.discFile",
  emulator: "finds.emulator",
  wine: "finds.wine",
  online: "finds.online",
  library: "finds.library",
};
const SYSTEM: Record<string, TextKey> = {
  "xbox-boot-rom": "console.bootRom",
  "xbox-bios": "console.xboxBios",
  "playstation2-bios": "console.ps2Bios",
  "dreamcast-bios": "console.dcBios",
};

/** What a find is, in the words of the user. */
function whatText(app: App, { what, note }: Find): string {
  if (note?.kind === "closed") return app.text("finds.closed");
  if (note?.kind === "setup" || note?.kind === "program" || note?.kind === "broken") {
    return app.text("finds.windowsProgram");
  }
  if (what.kind === "unknown" && (note?.kind === "solid" || note?.kind === "sealed")) return app.text("finds.solid");
  if (note?.kind === "whose-recording") return app.text("finds.recordingWhose");
  if (what.kind === "unknown" && note && note.kind !== "nothing") return app.text("finds.notThis");
  switch (what.kind) {
    case "game":
      return app.text(what.sure ? "finds.game" : "finds.gameGuess", { game: app.nameOf(what.game) });
    case "textures":
      return app.text("finds.textures", { game: app.nameOf(what.game) });
    case "additions":
      return app.text(what.maps > 0 ? "finds.maps" : "finds.additions", {
        game: app.nameOf(what.game), maps: what.maps, files: what.files,
      });
    case "console-game":
      return app.text("finds.consoleGame", {
        game: app.nameOf(what.title), console: COMING[what.title]?.platform ?? CONSOLES[what.console],
      });
    case "recording":
      // Only the page that is open says which game: that is a guess.
      if (!what.sure) return app.text("finds.recordingGuess", { game: app.nameOf(what.game) });
      return what.map
        ? app.text("finds.recordingOn", { game: app.nameOf(what.game), map: what.map })
        : app.text("finds.recording", { game: app.nameOf(what.game) });
    case "system":
      return app.text(SYSTEM[what.file] ?? "finds.unknown");
    case "newer-patch":
      return app.text("finds.newerPatch", { game: app.nameOf(what.game), version: what.version });
    case "trial":
      return app.text("finds.trial", { game: app.nameOf(what.title), version: what.version });
    case "disc":
      return app.text("finds.disc");
    case "other-game":
      return app.text("finds.otherGame", { name: what.name, console: CONSOLES[what.console] });
    case "download": {
      const game = ["emulator", "wine", "library"].includes(what.part) ? what.of : app.nameOf(what.of);
      return app.text(PARTS[what.part] ?? "finds.unknown", { game });
    }
    default:
      return app.text("finds.unknown");
  }
}

/** Where it goes, or why it goes nowhere. */
function whereText(app: App, find: Find): string {
  const { what } = find;
  if (!find.usable) {
    if (what.kind === "newer-patch") {
      return what.installed ? app.text("error.remove-while-running") : app.text("finds.noGame", { game: app.nameOf(what.game) });
    }
    if (what.kind === "game") {
      return app.text(app.state.installed[what.game] ? "error.already-installed" : "error.disc-not-possible");
    }
    // The note says it: the game is here, only this part of it is not.
    if (find.note?.kind === "needs-xmp") return "";
    if (what.kind === "additions") return app.text("finds.noGame", { game: app.nameOf(what.game) });
    if (what.kind === "recording") {
      return what.installed ? app.text("finds.recordingThere") : app.text("finds.noGame", { game: app.nameOf(what.game) });
    }
    return "";
  }
  if (what.kind === "recording") return app.text("finds.toDemos", { game: app.nameOf(what.game) });
  if (what.kind === "newer-patch") return app.text("finds.newerPatchWhere");
  if (what.kind === "trial") return app.text("finds.trialWhere");
  if (what.kind === "disc") return app.text("finds.discLater");
  if (what.kind === "download") return app.text(what.installs ? "finds.installs" : "finds.own");
  if (what.kind === "additions" && (MOD_GAMES as readonly string[]).includes(what.game)) {
    return app.text("finds.toMods", { game: app.nameOf(what.game) });
  }
  // Said once for all of them, below the list.
  if (find.copies) return "";
  return find.target ? app.text("finds.to", { place: find.target }) : app.text("finds.stays");
}

/** What is wrong with it, and what would be right, where Deck16 can tell. */
function noteText(app: App, { note, copy, what }: Find): string {
  if (copy) return app.text("finds.copy");
  if (what.kind === "newer-patch") return app.text("finds.newerPatchNote");
  if (what.kind === "trial") return app.text("finds.trialNote");
  // Said also where the game is missing: then it is the least of it.
  if (what.kind === "recording" && what.installed && what.missing.length > 0) {
    return lacksText(app, what.missing, "finds.recordingLacks", "finds.recordingLacksMore");
  }
  switch (note?.kind) {
    case "other-version":
      return app.text("finds.otherVersion", { wanted: note.wanted });
    case "changed":
      return app.text("finds.changed", { wanted: note.wanted });
    case "other-system": {
      const list = new Intl.ListFormat(app.state.i18n.language, { type: "conjunction" });
      return app.text("finds.otherSystem", { systems: list.format(note.systems.map((os) => SYSTEMS[os])) });
    }
    case "from-japan":
      return app.text("finds.fromJapan");
    case "crack":
      return app.text("finds.crack");
    case "closed":
      return app.text("finds.closedText");
    case "setup":
      return app.text("finds.setup", { maker: note.maker });
    case "program":
      return app.text("finds.program");
    case "broken":
    case "damaged":
      return app.text("finds.broken");
    case "nothing":
      return app.text("finds.nothingInside");
    case "solid":
      return app.text("finds.solidText");
    case "sealed":
      return app.text("finds.sealedText", { ending: note.ending.toUpperCase() });
    case "needs-xmp":
      return app.text("finds.needsXmp");
    case "not-for":
      return what.kind === "additions"
        ? app.text("finds.notFor", { game: app.nameOf(what.game), view: app.nameOf(note.game) })
        : "";
    case "whose-recording": {
      const list = new Intl.ListFormat(app.state.i18n.language, { type: "disjunction" });
      return app.text("finds.recordingWhoseText", { games: list.format(note.games.map((game) => app.nameOf(game))) });
    }
    default:
      return "";
  }
}

interface Row {
  element: HTMLElement;
  box: HTMLInputElement;
  /** The game it is for, where the user was asked. */
  game: () => string | null;
}

function row(app: App, find: Find, alone: boolean, changed: () => void): Row {
  const box = h("input", {
    type: "checkbox",
    "aria-label": find.name,
    on: { change: changed },
  });
  // What nobody has tried is taken only if it was meant.
  const untried = find.what.kind === "newer-patch" || find.what.kind === "trial";
  box.checked = find.usable && !find.copy && (alone || !untried);
  box.disabled = !find.usable;
  const from = [
    find.more > 0 ? app.text("finds.more", { count: find.more }) : "",
    find.inside ? app.text("finds.inside", { archive: find.inside }) : "",
    find.size > 0 ? app.state.i18n.size(find.size) : "",
  ].filter(Boolean);
  const where = whereText(app, find);
  const note = noteText(app, find);
  const size = (bytes: number) => app.state.i18n.size(bytes);
  const shared = find.with && { name: find.with.name, extra: size(find.with.bytes) };
  const needs = !find.usable
    ? ""
    : find.needs > 0
      ? app.text(shared ? "finds.needsWith" : "finds.needs", { size: size(find.needs), ...shared })
      : shared ? app.text("finds.onlyWith", shared) : "";
  // Two games it can be for, and nothing in the files tells which.
  const { what, or } = find;
  let game: string | null = null;
  const title = h("b", {}, whatText(app, find));
  const place = h("span", { class: "find-where", tip: find.usable && find.target ? find.target : undefined }, where);
  const pair = what.kind === "additions" && or ? [what.game, or].sort() : [];
  const ask = pair.length === 0 ? null : h(
    "span",
    { class: "find-game" },
    h("span", { class: "find-note" }, app.text("finds.whichGame")),
    segment(
      app.text("finds.whichGame"),
      pair.map((id) => ({ value: id, label: app.nameOf(id) })),
      (what as { game: string }).game,
      (chosen) => {
        game = chosen;
        const now = { ...find, target: undefined, what: { ...what, game: chosen } } as Find;
        title.textContent = whatText(app, now);
        place.textContent = whereText(app, now);
      },
    ),
  );
  const element = h(
    "label",
    { class: `find check${find.usable ? "" : " off"}` },
    find.usable ? box : h("span", { class: "find-no" }, icon("close", 16)),
    h(
      "span",
      { class: "find-text" },
      title,
      h("span", { class: "find-name" }, [find.name, ...from].join(" · ")),
      where ? place : null,
      ask,
      needs ? h("span", { class: "find-needs" }, needs) : null,
      note ? h("span", { class: "find-note" }, note) : null,
    ),
  );
  return { element, box, game: () => game };
}

/** The one look that is going on, if any: a second drop brings it back. */
let going: (() => void) | null = null;

/**
 * Looks at what was dropped, shows it and brings what the user chooses.
 * Answers with what became of it; null if the user wanted nothing.
 *
 * Both the look and the bringing can take minutes. The window says how far
 * they are, and can be set aside meanwhile: the work goes on, a small sign
 * in the corner says so and brings the window back. Only "Cancel" ends it.
 */
export function showFinds(app: App, inView: string | null, onPage: boolean): Promise<Brought | null> {
  if (going) {
    going();
    return Promise.resolve(null);
  }
  return new Promise((resolve) => {
    let done: Brought | null = null;
    let busy = true;
    let over = false;
    const percent = (overall: number) => Math.min(100, Math.floor(overall / 10));

    // The sign in the corner while the window is set aside.
    const sign = h("span", {});
    const chip = h(
      "button",
      { type: "button", class: "work-chip", hidden: true, on: { click: () => back() } },
      h("i", { class: "work-spin" }),
      sign,
    );
    const said = { text: "finds.chipLook" as TextKey, overall: 0 };
    const say = (text: TextKey, overall: number) => {
      Object.assign(said, { text, overall });
      sign.textContent = app.text(text, { percent: percent(overall) });
    };
    const back = () => {
      chip.hidden = true;
      dialog.show();
    };

    const fill = h("div", {});
    const bar = h(
      "div",
      { class: "install-bar", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100" },
      fill,
    );
    const move = (overall: number) => {
      fill.style.transform = `scaleX(${overall / 1000})`;
      bar.setAttribute("aria-valuenow", String(percent(overall)));
    };
    const where = h("p", { class: "find-progress" }, "\u00a0");
    const cancel = () => {
      const working = busy;
      dialog.close();
      if (working) toast(app.text("finds.cancelled"));
    };
    const body = h(
      "div",
      { class: "finds" },
      h("p", { class: "lead" }, app.text("finds.looking")),
      bar,
      where,
      h("p", { class: "note" }, app.text("finds.goesOn")),
      h("div", { class: "find-buttons" }, button({ label: app.text("install.cancel"), onClick: cancel })),
    );
    const dialog = openWorkDialog(
      app,
      app.text("finds.title"),
      {
        // Out of the way, not out of the world.
        leave: () => {
          if (!busy) return true;
          say(said.text, said.overall);
          chip.hidden = false;
          dialog.hide();
          return false;
        },
        closed: () => {
          over = true;
          going = null;
          chip.remove();
          if (busy) void commands.cancelDropped();
          resolve(done);
        },
      },
      body,
    );
    chipCorner().append(chip);
    going = back;

    const show = (finds: Find[]) => {
      busy = false;
      // There is something to decide now.
      back();
      const usable = finds.filter((find) => find.usable);
      if (finds.length === 0) {
        body.replaceChildren(h("p", { class: "lead" }, app.text("finds.none")));
        return;
      }
      // What Deck16 can say nothing about is one line, however many they are.
      const plain = (find: Find) => find.what.kind === "unknown" && !find.note;
      const rest = finds.filter(plain);
      const shown = rest.length > 3 ? finds.filter((find) => !plain(find)) : finds;
      const rows = shown.map((find) => ({ find, ...row(app, find, shown.length === 1, () => choose(find)) }));
      // Of several copies of a game only one is taken.
      const choose = ({ id, what }: Find) => {
        if (what.kind === "game" && rows.some(({ box, find }) => find.id === id && box.checked)) {
          for (const { box, find } of rows) {
            if (find.id !== id && find.what.kind === "game" && find.what.game === what.game) box.checked = false;
          }
        }
        mark();
      };
      const others = shown.length < finds.length
        ? h("p", { class: "find-rest" }, app.text("finds.unknownMore", { count: rest.length }))
        : null;
      const taken = () => rows.filter(({ box, find }) => find.usable && box.checked).map(({ find }) => find);
      const chosen = () => taken().map((find) => find.id);
      // How much room the choice needs, beside how much there is.
      const room = h("p", { class: "find-room" });
      let free: number | null = null;
      // Games for a console on a stick: copied, they are there without it.
      const copyBox = h("input", { type: "checkbox", on: { change: () => mark() } });
      copyBox.checked = true;
      const copyText = h("span", { class: "find-where" });
      const copyRow = h(
        "label",
        { class: "find check find-copy", hidden: true },
        copyBox,
        h("span", { class: "find-text" }, h("b", {}, app.text("finds.toComputer")), copyText),
      );
      const toCopy = () => taken().reduce((sum, { copies = 0 }) => sum + copies, 0);
      const copying = () => copyBox.checked && toCopy() > 0;
      const sayRoom = () => {
        const size = (bytes: number) => app.state.i18n.size(bytes);
        copyRow.hidden = toCopy() === 0;
        copyText.textContent = app.text("finds.toComputerText", { size: size(toCopy()) });
        const needs = roomFor(taken(), copying());
        // A patch for a game on another disk needs its room there.
        room.hidden = needs === 0 && taken().some(({ what }) => what.kind === "newer-patch");
        const short = free !== null && needs > free;
        room.classList.toggle("problem", short);
        room.setAttribute("role", short ? "alert" : "status");
        room.textContent = needs === 0
          ? app.text("finds.roomNone")
          : free === null
            ? app.text("finds.roomUnknown", { needs: size(needs) })
            : app.text(short ? "finds.noRoom" : "finds.room", { needs: size(needs), free: size(free) });
      };
      commands.freeSpace().then((bytes) => {
        free = bytes;
        sayRoom();
      }, () => undefined);
      const problem = h("p", { class: "note problem", role: "alert", hidden: true });
      const go = button({
        label: app.text("finds.all"),
        kind: "primary",
        icon: "download",
        onClick: () => void bring(),
      });
      const no = button({ label: app.text("install.cancel"), onClick: cancel });
      const mark = () => {
        const count = chosen().length;
        go.querySelector("span")!.textContent = app.text(
          count === usable.filter(({ copy }) => !copy).length ? "finds.all" : "finds.some", { count },
        );
        go.toggleAttribute("aria-disabled", count === 0);
        sayRoom();
      };
      const bring = async () => {
        const ids = chosen();
        if (busy || ids.length === 0) return;
        const games = rows.flatMap(({ find, game }): [number, string][] => {
          const said = game();
          return said ? [[find.id, said]] : [];
        });
        const copy = copying();
        busy = true;
        problem.hidden = true;
        bar.hidden = false;
        where.hidden = false;
        move(0);
        say("finds.chipBring", 0);
        go.classList.add("busy");
        rows.forEach(({ box, element }) => {
          box.disabled = true;
          element.querySelectorAll("button").forEach((one) => (one.disabled = true));
        });
        copyBox.disabled = true;
        try {
          done = await commands.bringDropped(ids, games, copy, ({ overall = 0 }: InstallProgress) => {
            move(overall);
            where.textContent = `${percent(overall)} %`;
            say("finds.chipBring", overall);
          });
          busy = false;
          dialog.close();
        } catch (thrown) {
          busy = false;
          if (over) return;
          // The list is used up by then; a new look needs a new drop.
          back();
          bar.hidden = true;
          where.hidden = true;
          go.hidden = true;
          problem.hidden = false;
          problem.textContent = app.errorText(thrown);
        }
      };
      bar.hidden = true;
      where.hidden = true;
      where.textContent = "";
      body.replaceChildren(
        h("p", { class: "lead" }, app.text(usable.length > 0 ? "finds.lead" : "finds.none")),
        h("div", { class: "find-list" }, ...rows.map(({ element }) => element), others),
        ...(usable.length > 0 ? [copyRow, room] : []),
        bar,
        where,
        problem,
        h("div", { class: "find-buttons" }, usable.length > 0 ? go : null, no),
      );
      if (usable.length > 0) mark();
    };

    const looked = ({ file, files, name, overall }: Looking) => {
      if (over) return;
      move(overall);
      where.textContent = `${percent(overall)} % · ${app.text("finds.progress", { file, files, name })}`;
      say("finds.chipLook", overall);
    };
    commands.lookDropped(inView, onPage, looked).then(
      (finds) => {
        if (!over) show(finds);
      },
      (thrown) => {
        busy = false;
        if (over) return;
        back();
        body.replaceChildren(h("p", { class: "note problem" }, app.errorText(thrown)));
      },
    );
  });
}
