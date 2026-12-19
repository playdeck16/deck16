// SPDX-License-Identifier: GPL-3.0-only

// The controller profile: which button does what a game expects of a
// button in its place. One for all games, and one of its
// own for a game if wanted. A button is laid elsewhere by choosing its
// place and then pressing the button that is to do it.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { ConnectedPad, PadControl, PadProfile, PadProfiles } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button, segment } from "./controls.ts";
import { toast } from "./toast.ts";

type Kind = ConnectedPad["kind"];

/** Every place, in the order they are shown. */
const PLACES: PadControl[] = [
  "south", "east", "west", "north",
  "left-shoulder", "right-shoulder", "left-trigger", "right-trigger",
  "back", "start", "left-stick", "right-stick",
  "dpad-up", "dpad-down", "dpad-left", "dpad-right",
];

/** What the button in each place says on the controller of each kind. */
const SYMBOLS: Record<Kind, Record<PadControl, string>> = {
  playstation: {
    south: "✕", east: "○", west: "□", north: "△",
    "left-shoulder": "L1", "right-shoulder": "R1", "left-trigger": "L2", "right-trigger": "R2",
    back: "Share", start: "Options", "left-stick": "L3", "right-stick": "R3",
    "dpad-up": "↑", "dpad-down": "↓", "dpad-left": "←", "dpad-right": "→",
  },
  xbox: {
    south: "A", east: "B", west: "X", north: "Y",
    "left-shoulder": "LB", "right-shoulder": "RB", "left-trigger": "LT", "right-trigger": "RT",
    back: "View", start: "Menu", "left-stick": "LS", "right-stick": "RS",
    "dpad-up": "↑", "dpad-down": "↓", "dpad-left": "←", "dpad-right": "→",
  },
  nintendo: {
    south: "B", east: "A", west: "Y", north: "X",
    "left-shoulder": "L", "right-shoulder": "R", "left-trigger": "ZL", "right-trigger": "ZR",
    back: "−", start: "+", "left-stick": "LS", "right-stick": "RS",
    "dpad-up": "↑", "dpad-down": "↓", "dpad-left": "←", "dpad-right": "→",
  },
};

const PLAIN: PadProfile = { buttons: {}, invertLook: false, lookSpeed: null };

/** The games whose speed of looking around Deck16 sets; the others have it in their own menus. */
export const LOOK_SPEED_GAMES: readonly string[] = ["ut99", "ut2004"];

/** The symbol of a place on the controller in the hand. */
export function padSymbol(kind: Kind, place: PadControl): string {
  return SYMBOLS[kind][place];
}

const isPlain = (profile: PadProfile) =>
  !profile.invertLook && (profile.lookSpeed ?? 100) === 100 && Object.entries(profile.buttons).every(([wanted, pressed]) => wanted === pressed);

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/**
 * The rows for the profile for everything (no `game`) or for one game.
 * They load themselves and stay up to date while shown.
 */
export function controllerRows(app: App, game?: string): HTMLElement {
  const rows = h("div", { class: "glass rows controller" }, h("p", { class: "note" }, "…"));
  let profiles: PadProfiles = { all: PLAIN, games: {} };
  let pads: ConnectedPad[] = [];
  /** The place waiting for a button to be pressed. */
  let learning: PadControl | null = null;

  const kind = (): Kind => pads[0]?.kind ?? "xbox";
  const own = () => (game ? profiles.games[game] : undefined);
  const shown = (): PadProfile => own() ?? profiles.all;
  const editable = () => !game || own() !== undefined;

  // Changed in a game that follows the profile for everything, this and the
  // way of looking make it one of its own.
  const speed = () => {
    const said = h("output", {});
    const range = h("input", {
      type: "range",
      min: "30",
      max: "250",
      step: "10",
      "aria-label": app.text("pad.speed"),
      on: {
        input: () => draw(),
        change: () => void save({ ...shown(), lookSpeed: Number(range.value) }),
      },
    }) as HTMLInputElement;
    range.value = String(shown().lookSpeed ?? 100);
    const draw = () => {
      said.textContent = `${range.value} %`;
      range.style.setProperty("--level", `${((Number(range.value) - 30) / 220) * 100}%`);
    };
    draw();
    return h("div", { class: "music-volume pad-speed" }, range, said);
  };

  const save = async (profile: PadProfile | null) => {
    try {
      profiles = await commands.setControls(game ?? null, profile);
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
    draw();
  };

  const learn = async (place: PadControl) => {
    learning = place;
    draw();
    let pressed: PadControl | null = null;
    try {
      pressed = await commands.padPress();
    } catch {
      pressed = null;
    }
    learning = null;
    if (!pressed) {
      toast(app.text("pad.noPress"));
      draw();
      return;
    }
    const profile = shown();
    await save({ ...profile, buttons: { ...profile.buttons, [place]: pressed } });
  };

  const tile = (place: PadControl) => {
    const profile = shown();
    const pressed = profile.buttons[place] ?? place;
    const moved = pressed !== place;
    const waiting = learning === place;
    return h(
      "button",
      {
        type: "button",
        class: `pad-place${moved ? " moved" : ""}${waiting ? " waiting" : ""}`,
        disabled: !editable() || (learning !== null && !waiting),
        tip: app.text("pad.placeTip"),
        on: { click: () => void learn(place) },
      },
      h("b", {}, padSymbol(kind(), place)),
      h(
        "span",
        {},
        waiting ? app.text("pad.press") : moved ? `→ ${padSymbol(kind(), pressed)}` : app.text("pad.same"),
      ),
    );
  };

  const draw = () => {
    const found = pads.length
      ? pads.map((pad) => pad.name).join(", ")
      : app.text("pad.none");
    const parts: (HTMLElement | null)[] = [
      row(
        app.text("pad.found"),
        found,
        button({
          label: app.text("pad.look"),
          small: true,
          onClick: () => void load(),
        }),
      ),
    ];
    if (game) {
      parts.push(
        row(
          app.text("pad.own"),
          app.text("pad.ownText"),
          segment<"all" | "own">(
            app.text("pad.own"),
            [
              { value: "all", label: app.text("pad.ownAll") },
              { value: "own", label: app.text("pad.ownThis") },
            ],
            own() ? "own" : "all",
            (value) => void save(value === "own" ? { ...profiles.all } : null),
          ),
        ),
      );
    }
    parts.push(
      h("p", { class: "note" }, app.text(editable() ? "pad.text" : "pad.followsAll")),
      // What cannot be changed here is only in the way.
      editable() ? h("div", { class: "pad-places" }, ...PLACES.map(tile)) : null,
      row(
        app.text("pad.invert"),
        app.text("pad.invertText"),
        segment<"off" | "on">(
          app.text("pad.invert"),
          [
            { value: "off", label: app.text("pad.off") },
            { value: "on", label: app.text("pad.on") },
          ],
          shown().invertLook ? "on" : "off",
          (value) => void save({ ...shown(), invertLook: value === "on" }),
        ),
      ),
      !game || LOOK_SPEED_GAMES.includes(game) ? row(app.text("pad.speed"), app.text("pad.speedText"), speed()) : null,
      editable()
        ? row(
            app.text("pad.reset"),
            app.text("pad.resetText"),
            button({
              label: app.text("pad.reset"),
              small: true,
              disabled: isPlain(shown()),
              onClick: () => void save(game ? { ...PLAIN } : null),
            }),
          )
        : null,
    );
    rows.replaceChildren(...parts.filter((part): part is HTMLElement => part !== null));
  };

  const load = async () => {
    try {
      [profiles, pads] = await Promise.all([commands.controls(), commands.pads()]);
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
    draw();
  };
  void load();
  return rows;
}
