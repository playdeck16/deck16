// SPDX-License-Identifier: GPL-3.0-only

// What is set in every game, said the same way for all of them: the mouse
// and the view, how loud it is, the name of the player and the pictures per
// second. And, apart from these, the exact choices for those who know how
// they want to play: the way of the mouse for a full turn and the line to
// the servers, which can be handed on as a short code.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Fine, FineChoice, FineView, Loud } from "../core/commands.ts";
import { readFineCode, type SharedFine, writeFineCode } from "../core/fine-code.ts";
import { h } from "../design/dom.ts";
import { copyText } from "./clipboard.ts";
import { button, segment } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

export const PLAIN: FineChoice = {
  view: null, pace: null, slowLine: false, record: false,
  sensitivity: null, invert: null, music: null, effects: null, voice: null, sync: null, fps: null,
  size: null, level: null, quickMaps: false,
};

/** Whether there is anything to choose for a game. */
export const FINE_GAMES: readonly string[] = ["unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4"];

/** The games of consoles that can show their pictures a second, if nothing
 *  else. The two Championships do as programs of their own, and that of the
 *  Xbox 360 on a Mac, which counts by itself. */
export const countsPictures = (app: App, game: string): boolean => {
  const title = app.state.consoles[game];
  const { os } = app.start.build;
  return os !== "unknown"
    && (["ps2", "dc", "ut3ps3"].includes(game) || (["uc", "uc2"].includes(game) && title?.port === true)
      || (os === "macos" && game === "ut3x360"));
};

const LOUD = { music: "fine.music", effects: "fine.effects", voice: "fine.voice" } as const;

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/** The groups of rows for one game. They load themselves. */
export interface FineGroups {
  /** In the order in which they matter. */
  blocks: HTMLElement[];
  /** The rows for those who know exactly. */
  exact: HTMLElement;
}

/** Smaller pictures in the shape of a screen, the larger ones first. */
export function sizesFor([width, height]: [number, number]): [number, number][] {
  const even = (value: number) => Math.round(value / 2) * 2;
  // Half of a sharp screen puts four of its pixels on each of the picture.
  const half = height > 1500 ? [even(height / 2)] : [];
  const near = (one: number, other: number) => Math.abs(one - other) < other * 0.06;
  const all = [2160, 1440, 1200, 1080, 900, 720].filter(
    (one) => one < height && one > height / 4 && ![height, ...half].some((other) => near(one, other)),
  );
  all.push(...half);
  return all.sort((a, b) => b - a).map((one) => [even((width / height) * one), one]);
}

/** "1920 x 1080", however it is typed. */
export function readSize(text: string): [number, number] | null {
  const found = /^\s*(\d{3,5})\s*[x×*, ]\s*(\d{3,5})\s*$/i.exec(text);
  return found ? [Number(found[1]), Number(found[2])] : null;
}

/** What was shown last, so that the page does not jump when it is drawn anew. */
let last: { game: string; view: FineView } | null = null;

export function fineGroups(app: App, game: string, more: { sound: HTMLElement[]; exact: HTMLElement[] }): FineGroups {
  const exact = h("div", { class: "glass rows fine" });
  const group = (title: string) => {
    const rows = h("div", { class: "glass rows fine" });
    const block = h("section", { class: "block", hidden: true }, h("h3", {}, title), rows);
    return {
      block,
      fill: (parts: (HTMLElement | null)[]) => {
        const there = parts.filter((part): part is HTMLElement => part !== null);
        block.hidden = there.length === 0;
        rows.replaceChildren(...there);
      },
    };
  };
  const hand = group(app.text("fine.hand"));
  const sound = group(app.text("fine.sound"));
  const player = group(app.text("fine.player"));
  const pictures = group(app.text("fine.pictures"));
  let view: FineView | null = last?.game === game ? last.view : null;

  /** Changes what is remembered now: the list of recordings sets some too. */
  const save = async (change: (now: Fine) => Partial<Fine>): Promise<boolean> => {
    if (!view) return false;
    let kept = true;
    try {
      const { mouse, player, games } = await commands.fine();
      const now = { mouse, player, games };
      show({ ...view, ...(await commands.setFine({ ...now, ...change(now) })) });
    } catch (thrown) {
      kept = false;
      toast(app.errorText(thrown));
      draw();
    }
    return kept;
  };
  const show = (now: FineView) => {
    view = now;
    last = { game, view };
    draw();
  };

  const number = (label: string, value: number | null, unit: string, hint: string, set: (value: number | null) => void) => {
    const input = h("input", {
      type: "text",
      inputmode: "decimal",
      class: "style-name fine-number",
      maxlength: "6",
      autocomplete: "off",
      spellcheck: "false",
      "aria-label": label,
      placeholder: hint,
      value: value === null ? "" : value.toLocaleString(app.state.i18n.language, { maximumFractionDigits: 2, useGrouping: false }),
      on: {
        change: () => {
          const typed = input.value.trim().replace(",", ".");
          const said = Number(typed);
          if (typed === "") set(null);
          else if (Number.isFinite(said) && said > 0) set(said);
          else draw();
        },
      },
    });
    return h("label", { class: "fine-unit" }, input, unit && h("span", {}, unit));
  };

  const draw = () => {
    if (!view) return;
    const { mouse, can: all, hertz } = view;
    const can = all[game];
    if (!can) return;
    const choice = view.games[game] ?? PLAIN;
    const change = (part: Partial<FineChoice>) =>
      void save(({ games }) => ({ games: { ...games, [game]: { ...(games[game] ?? PLAIN), ...part } } }));
    const move = (part: Partial<Fine["mouse"]>) => void save(({ mouse }) => ({ mouse: { ...mouse, ...part } }));
    const onOff = (label: string, on: boolean, set: (on: boolean) => void, off = app.text("style.off")) =>
      segment<"off" | "on">(
        label,
        [
          { value: "off", label: off },
          { value: "on", label: app.text("style.on") },
        ],
        on ? "on" : "off",
        (value) => set(value === "on"),
      );
    const loud = (which: Loud) =>
      can[which]
        ? row(
            app.text(LOUD[which]),
            "",
            scale({
              label: app.text(LOUD[which]), least: 0, most: 100, step: 5,
              value: choice[which], own: view!.now[which], said: (value) => `${value} %`,
              set: (value) => change({ [which]: value }),
            }),
          )
        : null;
    /** Chosen as the game has it already, there is nothing to choose. */
    const unlike = (value: boolean, own: boolean | null) => (value === (own ?? false) ? null : value);

    const quick = can.sensitivity;
    const ways = can.turn && mouse.turn;
    hand.fill([
      quick
        ? row(
            app.text("fine.sensitivity"),
            app.text(ways ? "fine.sensitivityTurn" : "fine.sensitivityText"),
            ways
              ? button({ label: app.text("fine.turnOff"), small: true, onClick: () => move({ turn: null }) })
              : scale({
                  label: app.text("fine.sensitivity"), least: quick[0], most: quick[1],
                  step: quick[1] > 20 ? 0.5 : quick[1] > 1 ? 0.05 : 0.005,
                  value: choice.sensitivity, own: view.now.sensitivity,
                  set: (sensitivity) => change({ sensitivity }),
                }),
          )
        : null,
      can.view ? row(app.text("fine.view"), app.text("fine.viewText"), angle(can.view, choice.view, change)) : null,
      can.invert
        ? row(
            app.text("fine.invert"),
            app.text("fine.invertText"),
            onOff(app.text("fine.invert"), choice.invert ?? view.now.invert ?? false, (invert) =>
              change({ invert: unlike(invert, view!.now.invert) }),
            ),
          )
        : null,
    ]);
    sound.fill([loud("music"), loud("effects"), loud("voice"), ...more.sound]);
    player.fill([can.name ? row(app.text("fine.name"), app.text("fine.nameText"), called(view)) : null]);
    // Held to a number of pictures, the game also waits for the beat.
    const held = can.pace && choice.pace !== "free" && (choice.pace === "screen" || view.held);
    const beat = held || (view.now.sync ?? false);
    pictures.fill([
      can.size && view.screen
        ? row(
            app.text("fine.size"),
            app.text(game === "ut3" || game === "ut4" ? "fine.sizeTextWorld" : "fine.sizeText"),
            sizes(view.screen, choice.size, (size) => change({ size })),
          )
        : null,
      can.pace
        ? row(
            app.text("style.limit"),
            // Players tell of it; Deck16 has not measured it.
            game === "ut99" && (choice.pace === "free" || (choice.pace === "screen" && (hertz ?? 0) > 250))
              ? `${app.text("fine.paceText")} ${app.text("fine.fast")}`
              : app.text("fine.paceText"),
            segment<"" | "screen" | "free">(
              app.text("style.limit"),
              [
                { value: "", label: app.text("fine.paceAuto") },
                ...(hertz
                  ? [{ value: "screen" as const, label: app.text("fine.paceScreen", { hertz: String(hertz) }) }]
                  : []),
                { value: "free", label: app.text("style.noLimit") },
              ],
              choice.pace ?? "",
              (pace) => change({ pace: pace || null }),
            ),
          )
        : null,
      can.sync
        ? row(
            app.text("fine.sync"),
            app.text("fine.syncText"),
            onOff(app.text("fine.sync"), choice.sync ?? beat, (sync) =>
              change({ sync: unlike(sync, beat) }),
            ),
          )
        : null,
      can.show_fps
        ? row(
            app.text("fine.showFps"),
            app.text("fine.showFpsText"),
            onOff(app.text("fine.showFps"), choice.fps ?? can.fps_at_first, (fps) =>
              change({ fps: unlike(fps, can.fps_at_first) }),
            ),
          )
        : null,
    ]);
    const parts: (HTMLElement | null)[] = [
      can.turn
        ? row(
            app.text("fine.turn"),
            [
              app.text(app.start.build.os === "macos" ? "fine.turnTextMac" : "fine.turnText"),
              game === "ut3" ? app.text("fine.named") : "",
            ]
              .join(" ")
              .trim(),
            h(
              "div",
              { class: "actions" },
              number(app.text("fine.turn"), mouse.turn, "cm", app.text("fine.asGame"), (turn) =>
                move({ turn }),
              ),
              number("DPI", mouse.dpi, "DPI", "800", (dpi) =>
                move({ dpi: Math.round(dpi ?? 800) }),
              ),
            ),
          )
        : null,
      // A chosen way of the mouse is only exact without smoothing: no choice.
      can.straight && !ways
        ? row(
            app.text("fine.straight"),
            app.text("fine.straightText"),
            onOff(app.text("fine.straight"), mouse.straight, (straight) => move({ straight }), app.text("fine.asGame")),
          )
        : null,
      ...more.exact,
      can.quick_maps
        ? row(
            app.text("fine.quickMaps"),
            app.text("fine.quickMapsText"),
            onOff(app.text("fine.quickMaps"), choice.quickMaps, (quickMaps) => change({ quickMaps }), app.text("fine.asGame")),
          )
        : null,
      can.line
        ? row(
            app.text("style.net"),
            app.text("style.netText"),
            onOff(app.text("style.net"), !choice.slowLine, (on) => change({ slowLine: !on }), app.text("fine.asGame")),
          )
        : null,
      share(choice),
    ];
    exact.replaceChildren(...parts.filter((part): part is HTMLElement => part !== null));
  };

  /** A scale that begins where the game is. Once something is chosen, there
   *  is a way back to that. Without `said` the number can be typed. */
  const scale = (of: {
    label: string; least: number; most: number; step: number;
    value: number | null; own: number | null;
    said?: (value: number) => string; set: (value: number | null) => void;
  }) => {
    const { least, most, step, own, set } = of;
    const start = of.value ?? own;
    const range = h("input", {
      type: "range",
      min: String(least),
      max: String(most),
      step: String(step),
      "aria-label": of.label,
      on: { input: () => drawn(Number(range.value)), change: () => set(Number(range.value)) },
    }) as HTMLInputElement;
    range.value = String(start ?? (least + most) / 2);
    const output = h("output", {});
    const typed = of.said ? null : number(of.label, start, "", app.text("fine.asGame"), set);
    const field = typed?.querySelector("input");
    const drawn = (value: number | null) => {
      const at = Math.min(Math.max(value ?? (least + most) / 2, least), most);
      range.style.setProperty("--level", `${((at - least) / (most - least)) * 100}%`);
      if (of.said) output.textContent = value === null ? "–" : of.said(value);
      else if (field && value !== null) {
        field.value = value.toLocaleString(app.state.i18n.language, { maximumFractionDigits: 3, useGrouping: false });
      }
    };
    drawn(start);
    return h(
      "div",
      { class: "actions" },
      of.value !== null && button({ label: app.text("fine.asGame"), small: true, onClick: () => set(null) }),
      h("div", { class: "music-volume pad-speed" }, range, of.said ? output : null),
      typed,
    );
  };

  /** The sizes in the shape of the screen, and any other to type. */
  const sizes = (
    screen: [number, number],
    now: [number, number] | null,
    set: (size: [number, number] | null) => void,
  ) => {
    const said = ([width, height]: [number, number]) => `${width} × ${height}`;
    const offered = sizesFor(screen);
    const own = now !== null && !offered.some(([width, height]) => width === now[0] && height === now[1]);
    const typed = h("input", {
      type: "text",
      class: "style-name fine-size",
      maxlength: "13",
      autocomplete: "off",
      spellcheck: "false",
      "aria-label": app.text("fine.sizeOwn"),
      placeholder: "1920 × 1080",
      value: now && own ? said(now) : "",
      hidden: !own,
      on: {
        change: () => {
          const size = readSize(typed.value);
          if (size) set(size);
          else if (typed.value.trim()) toast(app.text("fine.sizeWrong"));
          else set(null);
        },
      },
    }) as HTMLInputElement;
    const select = h(
      "select",
      {
        class: "fine-select",
        "aria-label": app.text("fine.size"),
        on: {
          change: () => {
            typed.hidden = select.value !== "own";
            if (select.value === "own") typed.focus();
            else set(select.value ? readSize(select.value) : null);
          },
        },
      },
      h("option", { value: "" }, app.text("fine.sizeScreen", { size: said(screen) })),
      ...offered.map((size) => h("option", { value: said(size) }, said(size))),
      h("option", { value: "own" }, app.text("fine.sizeOwn")),
    ) as HTMLSelectElement;
    select.value = own ? "own" : now ? said(now) : "";
    return h("div", { class: "actions" }, typed, select);
  };

  /** The name of the player, the same in every game. */
  const called = ({ player: name, now }: FineView) => {
    const input = h("input", {
      type: "text",
      class: "style-name fine-name",
      maxlength: "15",
      autocomplete: "off",
      spellcheck: "false",
      "aria-label": app.text("fine.name"),
      placeholder: now.name ?? "",
      value: name ?? "",
      on: { change: () => void save(() => ({ player: input.value.trim() || null })) },
    });
    return input;
  };

  /** The angle on a scale; its left end is "as in the game". */
  const angle = ([least, most]: [number, number], now: number | null, change: (part: Partial<FineChoice>) => void) => {
    const said = h("output", {});
    const range = h("input", {
      type: "range",
      min: String(least - 1),
      max: String(most),
      step: "1",
      "aria-label": app.text("fine.view"),
      on: {
        input: () => show(),
        change: () => change({ view: Number(range.value) < least ? null : Number(range.value) }),
      },
    }) as HTMLInputElement;
    range.value = String(now ?? least - 1);
    const show = () => {
      const value = Number(range.value);
      said.textContent = value < least ? app.text("fine.asGame") : `${value}°`;
      range.style.setProperty("--level", `${((value - least + 1) / (most - least + 1)) * 100}%`);
    };
    show();
    return h("div", { class: "music-volume pad-speed fine-angle" }, range, said);
  };

  /** Hands the choices on, and takes somebody else's. */
  const share = (choice: FineChoice) => {
    const input = h("input", {
      type: "text",
      class: "style-name fine-code",
      maxlength: "400",
      autocomplete: "off",
      spellcheck: "false",
      "aria-label": app.text("fine.code"),
      placeholder: app.text("fine.code"),
      on: {
        // A whole code, pasted or typed to its end, is looked at at once.
        input: () => {
          if (readFineCode(input.value)) look(input.value);
        },
        change: () => {
          if (input.value.trim()) look(input.value);
        },
      },
    });
    const look = (code: string) => {
      const found = readFineCode(code);
      input.value = "";
      if (!found || !view) toast(app.text("fine.codeWrong"));
      else if (found.game !== game) toast(app.text("fine.codeOther"));
      else preview(found);
    };
    /** Shows what a code would change, and takes it over only then. */
    const preview = ({ mouse, choice: theirs }: SharedFine) => {
      const can = view!.can[game]!;
      const said = (value: string | number | null) => (value ? String(value) : null) ?? app.text("fine.asGame");
      const yes = (on: boolean) => said(on ? app.text("style.on") : null);
      const turn = (cm: number | null) =>
        said(cm && `${cm.toLocaleString(app.state.i18n.language, { maximumFractionDigits: 2 })} cm`);
      const pace = (of: FineChoice["pace"]) =>
        said(of === "free" ? app.text("style.noLimit") : of && app.text("fine.paceScreen", { hertz: String(view!.hertz ?? "?") }));
      const wide = theirs.view && can.view ? Math.min(Math.max(theirs.view, can.view[0]), can.view[1]) : null;
      const now = view!.mouse;
      const lines: [string, string, string][] = [
        [app.text("fine.turn"), turn(now.turn), turn(mouse.turn)],
        [app.text("fine.straight"), yes(now.straight), yes(mouse.straight)],
        [app.text("fine.view"), said(choice.view && `${choice.view}°`), said(wide && `${wide}°`)],
        [app.text("style.limit"), pace(choice.pace), pace(can.pace ? theirs.pace : null)],
        [app.text("style.net"), yes(can.line && !choice.slowLine), yes(can.line && !theirs.slowLine)],
      ];
      if (lines.every(([, before, after]) => before === after)) return toast(app.text("fine.same"));
      const close = openDialog(
        app,
        app.text("fine.preview", { game: app.nameOf(game) }),
        h("p", { class: "lead" }, app.text("fine.previewText")),
        h(
          "table",
          { class: "fine-preview" },
          h("thead", {}, h("tr", {}, h("th", {}), h("th", {}, app.text("fine.now")), h("th", {}, app.text("fine.then")))),
          h(
            "tbody",
            {},
            ...lines.map(([name, before, after]) =>
              h("tr", { class: before === after ? "same" : "new" }, h("th", { scope: "row" }, name), h("td", {}, before), h("td", {}, after)),
            ),
          ),
        ),
        h(
          "div",
          { class: "find-buttons" },
          button({
            label: app.text("fine.take"),
            kind: "primary",
            onClick: async () => {
              const taken = await save((kept) => ({
                ...kept,
                mouse: { ...kept.mouse, ...mouse },
                games: { ...kept.games, [game]: { ...(kept.games[game] ?? PLAIN), ...theirs } },
              }));
              close();
              if (taken) toast(app.text("fine.codeTaken"));
            },
          }),
          button({ label: app.text("install.cancel"), onClick: () => close() }),
        ),
      );
    };
    return row(
      app.text("fine.share"),
      app.text("fine.shareText"),
      h(
        "div",
        { class: "actions" },
        input,
        button({
          label: app.text("fine.copy"),
          small: true,
          onClick: async () => {
            const { turn, straight } = view!.mouse;
            const copied = await copyText(writeFineCode({ game, mouse: { turn, straight }, choice }));
            toast(app.text(copied ? "fine.copied" : "fine.codeWrong"));
          },
        }),
      ),
    );
  };

  draw();
  void commands.fine(game).then(show, (thrown) => toast(app.errorText(thrown)));
  return { blocks: [hand.block, sound.block, player.block, pictures.block], exact };
}
