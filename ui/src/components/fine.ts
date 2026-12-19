// SPDX-License-Identifier: GPL-3.0-only

// The exact choices for those who know how they want to play: the way of
// the mouse for a full turn, the angle of view, the pictures per second and
// the line to the servers. The mouse is the same in every game. What is
// chosen for a game can be handed on as a short code.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Fine, FineChoice, FineView } from "../core/commands.ts";
import { readFineCode, writeFineCode } from "../core/fine-code.ts";
import { h } from "../design/dom.ts";
import { copyText } from "./clipboard.ts";
import { button, segment } from "./controls.ts";
import { toast } from "./toast.ts";

const PLAIN: FineChoice = { view: null, pace: null, line: false };

/** Whether there is anything to choose for a game. */
export const FINE_GAMES: readonly string[] = ["unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4"];

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/** The rows for one game. They load themselves. */
export function fineRows(app: App, game: string): HTMLElement {
  const rows = h("div", { class: "glass rows fine" }, h("p", { class: "note" }, "…"));
  let view: FineView | null = null;

  const save = async (change: Partial<Fine>): Promise<boolean> => {
    if (!view) return false;
    let kept = true;
    try {
      view = { ...view, ...(await commands.setFine({ mouse: view.mouse, games: view.games, ...change })) };
    } catch (thrown) {
      kept = false;
      toast(app.errorText(thrown));
    }
    draw();
    return kept;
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
    return h("label", { class: "fine-unit" }, input, h("span", {}, unit));
  };

  const draw = () => {
    if (!view) return;
    const { mouse, can: all, hertz } = view;
    const can = all[game];
    if (!can) return;
    const choice = view.games[game] ?? PLAIN;
    const change = (part: Partial<FineChoice>) =>
      void save({ games: { ...view!.games, [game]: { ...choice, ...part } } });
    const onOff = (label: string, on: boolean, set: (on: boolean) => void) =>
      segment<"off" | "on">(
        label,
        [
          { value: "off", label: app.text("fine.asGame") },
          { value: "on", label: app.text("style.on") },
        ],
        on ? "on" : "off",
        (value) => set(value === "on"),
      );
    const parts: (HTMLElement | null)[] = [
      can.turn
        ? row(
            app.text("fine.turn"),
            app.text(app.start.build.os === "macos" ? "fine.turnTextMac" : "fine.turnText"),
            h(
              "div",
              { class: "actions" },
              number(app.text("fine.turn"), mouse.turn, "cm", app.text("fine.asGame"), (turn) =>
                void save({ mouse: { ...mouse, turn } }),
              ),
              number("DPI", mouse.dpi, "DPI", "800", (dpi) =>
                void save({ mouse: { ...mouse, dpi: Math.round(dpi ?? 800) } }),
              ),
            ),
          )
        : null,
      // A chosen way of the mouse is only exact without smoothing: no choice.
      can.straight && !(can.turn && mouse.turn)
        ? row(
            app.text("fine.straight"),
            app.text("fine.straightText"),
            onOff(app.text("fine.straight"), mouse.straight, (straight) => void save({ mouse: { ...mouse, straight } })),
          )
        : null,
      can.view ? row(app.text("fine.view"), app.text("fine.viewText"), angle(can.view, choice.view, change)) : null,
      can.pace
        ? row(
            app.text("style.limit"),
            app.text("fine.paceText"),
            segment<"" | "screen" | "free">(
              app.text("style.limit"),
              [
                { value: "", label: app.text("fine.asGame") },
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
      can.line
        ? row(
            app.text("style.net"),
            app.text("style.netText"),
            onOff(app.text("style.net"), choice.line, (line) => change({ line })),
          )
        : null,
      share(choice),
    ];
    rows.replaceChildren(...parts.filter((part): part is HTMLElement => part !== null));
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
        input: () => {
          const code = input.value.trim();
          if (code) void take(code);
        },
      },
    });
    const take = async (code: string) => {
      const found = readFineCode(code);
      if (!found || !view) {
        toast(app.text("fine.codeWrong"));
        return;
      }
      if (found.game !== game) {
        toast(app.text("fine.codeOther"));
        return;
      }
      const { turn, straight } = found.mouse;
      const taken = await save({
        mouse: { ...view.mouse, turn, straight },
        games: { ...view.games, [game]: found.choice },
      });
      if (taken) toast(app.text("fine.codeTaken"));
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

  void commands.fine().then(
    (found) => {
      view = found;
      draw();
    },
    (thrown) => toast(app.errorText(thrown)),
  );
  return rows;
}
