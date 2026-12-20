// SPDX-License-Identifier: GPL-3.0-only

// The steps of a platform that was rendered turning, shown without drawing:
// the picture with all steps lies on the graphics card once, and a turn only
// moves it behind a window, one step to the next, blending the two nearest.
// Moving and fading are all the card has to do, so nothing waits for paint.

import type { App } from "../app.ts";
import type { Pad } from "../data/games.ts";
import { h } from "../design/dom.ts";

/** Room around the picture for corners that stick out on the way. */
export const MARGIN = 0.12;

/** The pictures with the steps, unpacked once, ready to be shown at once. */
const pictures = new Map<string, Promise<string | null>>();

/** Unpacks the steps of the platforms in the background, one after another. */
export async function holdSteps(app: App, pads: readonly Pad[]): Promise<void> {
  for (const pad of pads) await stepsOf(app, pad);
}

function stepsOf(app: App, pad: Pad): Promise<string | null> {
  const name = pad.turn?.atlas;
  if (!name) return Promise.resolve(null);
  let known = pictures.get(name);
  if (!known) {
    const address = app.picture(name);
    known = address
      ? (async () => {
          const image = new Image();
          image.src = address;
          try {
            await image.decode();
            held.push(image);
            return address;
          } catch {
            return null;
          }
        })()
      : Promise.resolve(null);
    pictures.set(name, known);
  }
  return known;
}

/** Held, so that the browser keeps them unpacked. */
const held: HTMLImageElement[] = [];

/** The window with the two nearest steps, made with the platform. */
export function createSteps(app: App, pad: Pad): HTMLElement | null {
  const { turn } = pad;
  const address = turn && app.picture(turn.atlas);
  if (!turn || !address) return null;
  const rows = Math.ceil(turn.frames / turn.columns);
  const step = () =>
    h(
      "div",
      { class: "step" },
      h("img", {
        src: address,
        alt: "",
        draggable: "false",
        decoding: "sync",
        style: { width: `${turn.columns * 100}%`, height: `${rows * 100}%` },
      }),
    );
  return h("div", { class: "pad-steps", "aria-hidden": "true" }, step(), step());
}

/** Shows the steps for this angle, in radians, as the box is turned. */
export function showSteps(steps: HTMLElement, pad: Pad, turned: number): void {
  const { turn } = pad;
  if (!turn) return;
  const rows = Math.ceil(turn.frames / turn.columns);
  let at = (-(turned * 180) / Math.PI - turn.start) / turn.step;
  let next: number;
  if (turn.repeat) {
    at = ((at % turn.frames) + turn.frames) % turn.frames;
    next = (Math.floor(at) + 1) % turn.frames;
  } else {
    at = Math.min(Math.max(at, 0), turn.frames - 1);
    next = Math.min(Math.floor(at) + 1, turn.frames - 1);
  }
  const first = Math.floor(at);
  const [one, two] = steps.querySelectorAll<HTMLElement>(".step img");
  const place = (image: HTMLElement | undefined, index: number) => {
    if (!image) return;
    const x = ((index % turn.columns) * 100) / turn.columns;
    const y = (Math.floor(index / turn.columns) * 100) / rows;
    image.style.transform = `translate3d(${-x}%, ${-y}%, 0)`;
  };
  place(one, first);
  place(two, next);
  if (two) two.parentElement!.style.opacity = (at - first).toFixed(3);
}
