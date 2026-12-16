// SPDX-License-Identifier: GPL-3.0-only

import { h } from "../design/dom.ts";
import { icon, type IconName } from "../design/icons.ts";

interface ButtonOptions {
  label: string;
  onClick?: () => void;
  icon?: IconName;
  kind?: "primary" | "secondary" | "danger";
  small?: boolean;
  tip?: string | undefined;
  disabled?: boolean;
}

export function button(options: ButtonOptions): HTMLButtonElement {
  const { label, onClick, kind = "secondary", small = false, tip, disabled = false } = options;
  return h(
    "button",
    {
      type: "button",
      class: `btn ${kind}${small ? " small" : ""}`,
      tip,
      // Not `disabled`: the hint and the focus should still work.
      "aria-disabled": disabled ? "true" : undefined,
      on: { click: () => !disabled && onClick?.() },
    },
    options.icon && icon(options.icon),
    h("span", {}, label),
  );
}

export interface Choice<T extends string> {
  value: T;
  label: string;
  tip?: string;
}

/** A row of buttons of which exactly one is chosen. */
export function segment<T extends string>(
  label: string,
  choices: readonly Choice<T>[],
  chosen: T,
  onChoose: (value: T) => void,
): HTMLElement {
  const buttons = choices.map((choice) =>
    h(
      "button",
      { type: "button", tip: choice.tip, on: { click: () => pick(choice.value, true) } },
      choice.label,
    ),
  );
  const pick = (value: T, tell: boolean) => {
    buttons.forEach((element, i) => {
      element.setAttribute("aria-pressed", String(choices[i]!.value === value));
    });
    if (tell) onChoose(value);
  };
  pick(chosen, false);
  return h("div", { class: "segment", role: "group", "aria-label": label }, ...buttons);
}
