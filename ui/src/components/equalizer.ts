// SPDX-License-Identifier: GPL-3.0-only

// A few small bars that move with the music that plays: with what is really
// heard, not in a loop. They stand still while nothing is heard, while nobody
// can see them, while a game runs, and for whoever wants less movement. However
// many of them a page shows, they are moved by one and the same measure.

import type { App } from "../app.ts";
import { BARS, Beat } from "../core/beat.ts";
import { h } from "../design/dom.ts";
import { onReducedMotion, reducedMotion } from "../motion/reduced.ts";
import type { View } from "../views/view.ts";

/** A bar that is down can still be seen. */
const LEAST = 0.14;
/** How they stand at rest: like the sign of an equalizer. */
const REST = [0.4, 0.85, 0.6, 0.25];

interface Bars {
  element: HTMLElement;
  bars: HTMLElement[];
  /** How many heights a bar can have: half a pixel apart, so that its upper
   *  edge is sharp where a display draws two for one. */
  steps: number;
}

interface Mover {
  add(some: Bars): void;
  remove(some: Bars): void;
}

/** What moves the bars of an app, made for the first of them. */
const movers = new WeakMap<App, Mover>();

function mover(app: App): Mover {
  const { music } = app;
  const shown = new Set<Bars>();
  let listeners = new AbortController();
  let beat = new Beat();
  let spectrum = new Float32Array(0);
  let frame = 0;
  let drawn = 0;

  const stand = ({ bars, steps }: Bars, heights: readonly number[] = beat.bars) =>
    bars.forEach((bar, i) => {
      bar.style.transform = `scaleY(${Math.round(Math.max(LEAST, heights[i]!) * steps) / steps})`;
    });

  const draw = (now: number) => {
    frame = requestAnimationFrame(draw);
    // 60 pictures a second are plenty, also where the display shows 120.
    if (now - drawn < 14) return;
    const seconds = Math.min(0.1, (now - drawn) / 1000);
    drawn = now;
    const sound = music.sound;
    if (!sound) return;
    if (spectrum.length !== sound.frequencyBinCount) spectrum = new Float32Array(sound.frequencyBinCount);
    sound.getFloatFrequencyData(spectrum);
    beat.hear(spectrum, sound.context.sampleRate / sound.fftSize, seconds);
    shown.forEach((some) => stand(some));
  };

  const mark = (some: Bars) => {
    some.element.toggleAttribute("data-moving", frame > 0);
    if (frame === 0) stand(some, REST);
  };

  const update = () => {
    const { playing, muted, volume } = music.state;
    const moves =
      shown.size > 0 && playing && !muted && volume > 0 && !document.hidden && app.state.playing === null && !reducedMotion();
    if (moves === frame > 0) return;
    if (moves) {
      beat = new Beat();
      drawn = performance.now();
      frame = requestAnimationFrame(draw);
    } else {
      cancelAnimationFrame(frame);
      frame = 0;
    }
    shown.forEach(mark);
  };

  const listen = () => {
    const { signal } = (listeners = new AbortController());
    document.addEventListener("visibilitychange", update, { signal });
    onReducedMotion(update, signal);
    const stops = [music.subscribe(update), app.store.subscribe((_, changed) => changed.has("playing") && update())];
    signal.addEventListener("abort", () => stops.forEach((stop) => stop()));
  };

  return {
    add: (some) => {
      if (shown.size === 0) listen();
      shown.add(some);
      update();
      mark(some);
    },
    remove: (some) => {
      shown.delete(some);
      if (shown.size > 0) return;
      update();
      listeners.abort();
    },
  };
}

/** The bars, `height` pixels high when one is all the way up. */
export function equalizer(app: App, height = 13): View {
  const bars = Array.from({ length: BARS }, () => h("i", {}));
  const element = h("span", { class: "equalizer", "aria-hidden": "true", style: { height: `${height}px` } }, ...bars);
  const some = { element, bars, steps: height * 2 };
  const moved = movers.get(app) ?? mover(app);
  movers.set(app, moved);
  moved.add(some);
  return { element, destroy: () => moved.remove(some) };
}
