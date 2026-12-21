// SPDX-License-Identifier: GPL-3.0-only

// A stage that goes through what it has to show by itself, with small quiet
// dots below it. It waits while somebody looks closer, and stands still where
// few effects are wanted.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { reducedMotion } from "../motion/reduced.ts";

/** How long each one stays. */
const EACH = 9000;

export interface Slides {
  /** The dots, to go below the stage. */
  readonly element: HTMLElement;
  /** Shows this one, as if its dot had been clicked. */
  go(index: number): void;
}

/** `put` shows the one with this number. The first is shown right away. */
export function slides(
  app: App, stage: HTMLElement, names: readonly string[], put: (index: number) => void,
): Slides {
  let now = 0;
  let timer = 0;
  let held = false;
  const dots = names.map((name, index) =>
    h("button", { type: "button", "aria-label": name, tip: name, on: { click: () => go(index) } }),
  );
  const wait = () => {
    clearTimeout(timer);
    if (names.length < 2) return;
    timer = window.setTimeout(() => {
      // Taken off the page: that was the last one.
      if (!stage.isConnected) return;
      const busy = held || reducedMotion() || document.hidden || document.querySelector("dialog[open]");
      // Nor does it go on where nobody sees it.
      const { bottom } = stage.getBoundingClientRect();
      if (!busy && bottom > 0) show((now + 1) % names.length);
      wait();
    }, EACH);
  };
  const show = (index: number) => {
    now = index;
    dots.forEach((dot, i) => dot.setAttribute("aria-pressed", String(i === index)));
    put(index);
  };
  const go = (index: number) => {
    show(index);
    wait();
  };
  const hold = (on: boolean) => () => {
    held = on;
  };
  stage.addEventListener("pointerenter", hold(true));
  stage.addEventListener("pointerleave", hold(false));
  stage.addEventListener("focusin", hold(true));
  stage.addEventListener("focusout", hold(false));
  go(0);
  const element = h("div", { class: "dots", role: "group", "aria-label": app.text("slides.label"), hidden: names.length < 2 }, ...dots);
  return { element, go };
}
