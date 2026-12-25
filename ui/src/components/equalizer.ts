// SPDX-License-Identifier: GPL-3.0-only

// A few small bars that move with the music that plays: with what is really
// heard, not in a loop. They stand still while nothing is heard, while nobody
// can see them, while a game runs, and for whoever wants less movement.

import type { App } from "../app.ts";
import { BARS, Beat } from "../core/beat.ts";
import { h } from "../design/dom.ts";
import { onReducedMotion, reducedMotion } from "../motion/reduced.ts";
import type { View } from "../views/view.ts";

/** A bar that is down can still be seen. */
const LEAST = 0.14;

export function equalizer(app: App): View {
  const { music } = app;
  const bars = Array.from({ length: BARS }, () => h("i", {}));
  const element = h("span", { class: "equalizer", "aria-hidden": "true" }, ...bars);
  const listeners = new AbortController();
  let beat = new Beat();
  let spectrum = new Float32Array(0);
  let frame = 0;
  let drawn = 0;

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
    bars.forEach((bar, i) => (bar.style.transform = `scaleY(${Math.max(LEAST, beat.bars[i]!).toFixed(3)})`));
  };

  const update = () => {
    const { playing, muted, volume } = music.state;
    const moves = playing && !muted && volume > 0 && !document.hidden && app.state.playing === null && !reducedMotion();
    if (moves === frame > 0) return;
    element.toggleAttribute("data-moving", moves);
    if (moves) {
      beat = new Beat();
      drawn = performance.now();
      frame = requestAnimationFrame(draw);
    } else {
      cancelAnimationFrame(frame);
      frame = 0;
      for (const bar of bars) bar.style.transform = "";
    }
  };
  document.addEventListener("visibilitychange", update, { signal: listeners.signal });
  onReducedMotion(update, listeners.signal);
  const stops = [music.subscribe(update), app.store.subscribe((_, changed) => changed.has("playing") && update())];
  update();

  return {
    element,
    destroy: () => {
      for (const stop of stops) stop();
      listeners.abort();
      cancelAnimationFrame(frame);
    },
  };
}
