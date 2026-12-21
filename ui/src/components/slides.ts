// SPDX-License-Identifier: GPL-3.0-only

// A stage that goes through what it has to show by itself, and everything to
// steer it with: a blade at either side, the arrow keys, a swipe, and below
// it a button that stops it and one mark for each. Whoever clicks on it wants
// to read: then it stands still until it is told to go on. It also waits
// while somebody looks closer, and starts out still where few effects are
// wanted.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { reducedMotion } from "../motion/reduced.ts";
import { atRest } from "../motion/rest.ts";

/** How long each one stays. */
const EACH = 9000;
/** How often it looks whether it may go on. */
const LOOK = 200;
/** How far a pull has to go to count as a swipe. */
const PULL = 60;
/** The wheel has to be quiet this long before it counts as a new swipe:
 *  a touchpad goes on rolling for a while after the fingers left it. */
const QUIET = 120;

export interface Slides {
  /** The stage with all that belongs to it. */
  readonly element: HTMLElement;
  /** Shows this one and stays there, as if its mark had been clicked. */
  go(index: number): void;
  /** Stands still until it is told to go on. */
  stop(): void;
}

/** A blade at the side of a stage, to the one before or the one after. */
export const blade = (label: string, step: -1 | 1, click: () => void): HTMLButtonElement =>
  h(
    "button",
    { type: "button", class: `blade ${step < 0 ? "left" : "right"}`, "aria-label": label, on: { click } },
    icon(step < 0 ? "before" : "after", 28),
  );

/** Calls `turn` when the element is swiped, by touchpad, finger or mouse.
 *  What has its own use for a pull is left alone. */
export function swipes(element: HTMLElement, turn: (step: -1 | 1) => void): void {
  let rolled = -Infinity;
  let done = false;
  element.addEventListener(
    "wheel",
    ({ deltaX, deltaY, timeStamp }) => {
      if (Math.abs(deltaX) <= Math.abs(deltaY)) return;
      if (timeStamp - rolled > QUIET) done = false;
      rolled = timeStamp;
      if (done || Math.abs(deltaX) < 8) return;
      done = true;
      turn(deltaX > 0 ? 1 : -1);
    },
    { passive: true },
  );
  let from: { id: number; x: number; y: number } | null = null;
  element.addEventListener("pointerdown", ({ button, target, pointerId, clientX, clientY }) => {
    const taken = (target as Element).closest("button,a,input,select,.float");
    from = button === 0 && !taken ? { id: pointerId, x: clientX, y: clientY } : null;
  });
  element.addEventListener("pointerup", ({ pointerId, clientX, clientY }) => {
    if (from?.id !== pointerId) return;
    const x = clientX - from.x;
    const y = clientY - from.y;
    from = null;
    if (Math.abs(x) > PULL && Math.abs(x) > Math.abs(y) * 1.5) turn(x < 0 ? 1 : -1);
  });
  element.addEventListener("pointercancel", () => (from = null));
}

/** Keys for a window inside the window, as long as it is the one in front.
 *  Heard everywhere: after a click WebKit gives the focus to nobody. */
export function dialogKeys(dialog: HTMLDialogElement, keys: Record<string, () => void>): void {
  const listen = (event: KeyboardEvent) => {
    if (!dialog.isConnected) return removeEventListener("keydown", listen);
    const act = Object.hasOwn(keys, event.key) && keys[event.key];
    if (!act || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    if ([...document.querySelectorAll("dialog[open]")].at(-1) !== dialog) return;
    if ((event.target as Element).closest?.("input,select,textarea")) return;
    event.preventDefault();
    act();
  };
  addEventListener("keydown", listen);
}

/** `put` shows the one with this number. The first is shown right away. */
export function slides(
  app: App, stage: HTMLElement, names: readonly string[], put: (index: number) => void,
): Slides {
  if (names.length < 2) {
    put(0);
    return { element: stage, go: put, stop: () => {} };
  }

  let now = 0;
  let playing = !reducedMotion();
  let pointed = false;
  let focused = false;
  /** Fills the mark of the one that is shown; when it is full, on it goes. */
  let clock: Animation | null = null;

  const marks = names.map((name, index) =>
    h("button", { type: "button", "aria-label": name, tip: name, on: { click: () => go(index) } }, h("i", {}, h("b", {}))),
  );
  const toggle = h("button", { type: "button", class: "slides-toggle", on: { click: () => play(!playing) } });
  const frame = h(
    "div",
    { class: "slides-frame" },
    stage,
    blade(app.text("slides.previous"), -1, () => step(-1)),
    blade(app.text("slides.next"), 1, () => step(1)),
  );
  const element = h(
    "div",
    { class: "slides" },
    frame,
    h("div", { class: "slides-bar", role: "group", "aria-label": app.text("slides.label") },
      toggle, h("div", { class: "dots" }, ...marks)),
  );

  /** Nobody reads, nothing lies over it, and somebody can see it. */
  const free = () => {
    if (!playing || pointed || focused || atRest() || document.hidden) return false;
    if (document.querySelector("dialog[open]")) return false;
    const { top, bottom } = stage.getBoundingClientRect();
    return bottom > 0 && top < innerHeight;
  };
  const run = () => {
    if (!clock) return;
    if (!free()) clock.pause();
    else if (clock.playState === "paused") clock.play();
  };
  const play = (on: boolean) => {
    playing = on;
    element.toggleAttribute("data-stopped", !on);
    const label = app.text(on ? "slides.pause" : "slides.play");
    toggle.replaceChildren(icon(on ? "hold" : "roll", 16));
    toggle.setAttribute("aria-label", label);
    toggle.setAttribute("data-tip", label);
    run();
  };
  const show = (index: number, from: number) => {
    now = index;
    marks.forEach((mark, i) => mark.setAttribute("aria-pressed", String(i === index)));
    put(index);
    if (from !== 0 && !reducedMotion()) {
      for (const part of stage.children) {
        part.animate(
          [{ opacity: 0, transform: `translateX(${from * 28}px)` }, { opacity: 1, transform: "none" }],
          { duration: 320, easing: "cubic-bezier(0.2, 0.7, 0.2, 1)" },
        );
      }
    }
    clock?.cancel();
    clock = marks[index]!.querySelector("b")!.animate([{ transform: "scaleX(0)" }, { transform: "scaleX(1)" }], EACH);
    clock.onfinish = () => show((now + 1) % names.length, 1);
    run();
  };
  const go = (index: number) => {
    play(false);
    if (index !== now) show(index, Math.sign(index - now));
  };
  const step = (by: -1 | 1) => {
    play(false);
    show((now + by + names.length) % names.length, by);
  };

  frame.addEventListener("pointerenter", () => (pointed = true));
  frame.addEventListener("pointerleave", () => (pointed = false));
  frame.addEventListener("focusin", () => (focused = true));
  frame.addEventListener("focusout", () => (focused = false));
  // First of all, because what is shown may keep the click to itself.
  frame.addEventListener("pointerdown", () => play(false), true);
  swipes(frame, step);

  const keys = (event: KeyboardEvent) => {
    const by = event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
    if (!by || event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    if ((event.target as Element).closest?.("input,select,textarea,[contenteditable]")) return;
    if (document.querySelector("dialog[open]")) return;
    // Only while most of the stage is there to be seen.
    const { top, bottom, height } = stage.getBoundingClientRect();
    if (Math.min(bottom, innerHeight) - Math.max(top, 0) < height / 2) return;
    event.preventDefault();
    step(by);
  };
  addEventListener("keydown", keys);

  let looks = 0;
  let there = false;
  const looking = window.setInterval(() => {
    there ||= stage.isConnected;
    looks += 1;
    // Taken off the page, or never put there: that was it.
    if (!stage.isConnected && (there || looks > 50)) {
      clearInterval(looking);
      removeEventListener("keydown", keys);
      clock?.cancel();
      return;
    }
    run();
  }, LOOK);

  play(playing);
  show(0, 0);
  return { element, go, stop: () => play(false) };
}
