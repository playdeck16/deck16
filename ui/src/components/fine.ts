// SPDX-License-Identifier: GPL-3.0-only

// The exact choices for those who know how they want to play: the way of
// the mouse for a full turn, the angle of view, the pictures per second and
// the line to the servers. The mouse is the same in every game. What is
// chosen for a game can be handed on as a short code.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { Fine, FineChoice, FineView } from "../core/commands.ts";
import { readFineCode, type SharedFine, writeFineCode } from "../core/fine-code.ts";
import { h } from "../design/dom.ts";
import { copyText } from "./clipboard.ts";
import { button, segment } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

export const PLAIN: FineChoice = { view: null, pace: null, slowLine: false, record: false };

/** Whether there is anything to choose for a game. */
export const FINE_GAMES: readonly string[] = ["unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4"];

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/** The rows for one game. They load themselves. */
export function fineRows(app: App, game: string): HTMLElement {
  const rows = h("div", { class: "glass rows fine" }, h("p", { class: "note" }, "…"));
  let view: FineView | null = null;

  /** Changes what is remembered now: the list of recordings sets some too. */
  const save = async (change: (now: Fine) => Partial<Fine>): Promise<boolean> => {
    if (!view) return false;
    let kept = true;
    try {
      const { mouse, games } = await commands.fine();
      view = { ...view, ...(await commands.setFine({ mouse, games, ...change({ mouse, games }) })) };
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
      void save(({ games }) => ({ games: { ...games, [game]: { ...(games[game] ?? PLAIN), ...part } } }));
    const move = (part: Partial<Fine["mouse"]>) => void save(({ mouse }) => ({ mouse: { ...mouse, ...part } }));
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
      can.straight && !(can.turn && mouse.turn)
        ? row(
            app.text("fine.straight"),
            app.text("fine.straightText"),
            onOff(app.text("fine.straight"), mouse.straight, (straight) => move({ straight })),
          )
        : null,
      can.view ? row(app.text("fine.view"), app.text("fine.viewText"), angle(can.view, choice.view, change)) : null,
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
            onOff(app.text("style.net"), !choice.slowLine, (on) => change({ slowLine: !on })),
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

  void commands.fine().then(
    (found) => {
      view = found;
      draw();
    },
    (thrown) => toast(app.errorText(thrown)),
  );
  return rows;
}
