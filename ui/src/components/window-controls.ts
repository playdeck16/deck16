// SPDX-License-Identifier: GPL-3.0-only

// When Deck16 covers the whole screen it has no title bar and no buttons of
// the system. Then these three stand in the upper right corner, always
// visible and quiet: out of sight, back to a window, and close.

import type { App } from "../app.ts";
import { setFullscreen, windowAction } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { icon, type IconName } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";

export function windowControls(app: App): HTMLElement {
  const controls: [IconName, TextKey, () => void, string][] = [
    ["minimize", "nav.minimize", () => void windowAction("minimize"), ""],
    ["windowed", "nav.window", () => void setFullscreen(false), ""],
    ["close", "nav.quit", () => void windowAction("close"), "quit"],
  ];
  const buttons = controls.map(([name, , act, kind]) =>
    h("button", { type: "button", class: `window-control ${kind}`, on: { click: act } }, icon(name, 16)));
  const element = h("div", { class: "window-controls", role: "group" }, ...buttons);
  const name = () =>
    buttons.forEach((button, i) => {
      const label = app.text(controls[i]![1]);
      button.setAttribute("aria-label", label);
      button.setAttribute("data-tip", label);
    });
  name();
  const draw = () => {
    element.hidden = !app.state.fullscreen;
    document.documentElement.classList.toggle("covers-screen", app.state.fullscreen);
  };
  draw();
  app.store.subscribe((_, changed) => {
    if (changed.has("fullscreen")) draw();
    if (changed.has("i18n")) name();
  });
  return element;
}
