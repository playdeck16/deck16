// SPDX-License-Identifier: GPL-3.0-only

// The sparks that rise in the light of a pad. All of them are drawn into
// one picture per layer: as elements of their own, seventy of them cost
// the browser some frames whenever their pad moves or comes on.

import { reducedMotion } from "./reduced.ts";
import { atRest, onRest } from "./rest.ts";

interface Spark {
  /** Where it starts, as a share of the width. */
  x: number;
  /** Its size at the end of the way, in pixels. */
  size: number;
  /** Seconds for one way up. */
  time: number;
  /** Seconds it is ahead at the start. */
  ahead: number;
  /** How far it drifts sideways on the way, in pixels. */
  drift: number;
  /** How bright it gets, 0 to 1. */
  shine: number;
  /** Out of focus. */
  soft: boolean;
}

/** Repeatable "random" numbers: the same sparks every time. */
function* numbers(seed: number): Generator<number, never> {
  for (let value = seed; ; ) {
    value = (value * 9301 + 49297) % 233280;
    yield value / 233280;
  }
}

function sparks(count: number, seed: number): Spark[] {
  const source = numbers(seed);
  const next = () => source.next().value;
  return Array.from({ length: count }, (_, i) => {
    const soft = i % 4 === 3;
    return {
      soft,
      x: 0.1 + next() * 0.8,
      size: soft ? 7 + next() * 7 : 2.4 + next() * 2.8,
      time: soft ? 9 + next() * 6 : 4.5 + next() * 4.5,
      ahead: next() * 12,
      drift: Math.round((next() - 0.5) * (soft ? 60 : 36)),
      shine: soft ? 0.4 + next() * 0.25 : 0.75 + next() * 0.25,
    };
  });
}

/** A spark as a small picture, drawn once and then only stamped. */
function stamp(light: string, soft: boolean, pixels: number): HTMLCanvasElement {
  const picture = document.createElement("canvas");
  picture.width = picture.height = pixels;
  const context = picture.getContext("2d");
  if (!context) return picture;
  const middle = pixels / 2;
  // As in a round gradient of the style sheet: its 100% is the corner.
  const fill = context.createRadialGradient(middle, middle, 0, middle, middle, middle * Math.SQRT2);
  if (soft) {
    fill.addColorStop(0, "rgb(255 248 232 / 0.55)");
    fill.addColorStop(0.45, `rgba(${light}, 0.25)`);
    fill.addColorStop(0.72, `rgba(${light}, 0)`);
  } else {
    fill.addColorStop(0, "rgb(255 252 240)");
    fill.addColorStop(0.35, `rgba(${light}, 0.75)`);
    fill.addColorStop(0.7, `rgba(${light}, 0)`);
  }
  context.fillStyle = fill;
  context.beginPath();
  context.arc(middle, middle, middle, 0, Math.PI * 2);
  context.fill();
  return picture;
}

/** Comes up fast, stays for a while, fades on the last stretch. */
const glowAt = (way: number): number => {
  if (way < 0.1) return way / 0.1;
  if (way < 0.6) return 1 - ((way - 0.1) / 0.5) * 0.2;
  return 0.8 * (1 - (way - 0.6) / 0.4);
};

export interface Sparks {
  /** The two layers: behind the box and in front of it. */
  far: HTMLCanvasElement;
  near: HTMLCanvasElement;
  /** Lets them rise. Draws only while the pad is lit. */
  start: () => void;
  stop: () => void;
}

/**
 * `light` is the colour "red,green,blue", `rise` the width of the light in
 * pixels: the sparks rise 1.7 times as high.
 */
export function createSparks(light: string, rise: number): Sparks {
  const layers = [
    { canvas: document.createElement("canvas"), sparks: sparks(50, 7) },
    { canvas: document.createElement("canvas"), sparks: sparks(22, 23) },
  ] as const;
  layers[0].canvas.className = "sparks";
  layers[1].canvas.className = "sparks near";
  let stamps: { sharp: HTMLCanvasElement; soft: HTMLCanvasElement } | null = null;
  // The graphics card has forgotten them, see `drawKept` in design/dom.ts.
  layers[0].canvas.addEventListener("contextrestored", () => (stamps = null));
  let frame = 0;
  let began = 0;
  let drawn = 0;
  /** When they stood still, to go on from there. */
  let paused = 0;
  let forget: (() => void) | null = null;

  const stop = () => {
    cancelAnimationFrame(frame);
    frame = 0;
    forget?.();
    forget = null;
  };
  const rest = (resting: boolean) => {
    cancelAnimationFrame(frame);
    frame = 0;
    if (resting) {
      paused = performance.now();
    } else {
      if (paused) began += performance.now() - paused;
      paused = 0;
      frame = requestAnimationFrame(draw);
    }
  };
  const draw = (now: number) => {
    // The page they were on is gone: they would go on unseen for ever.
    if (!layers[0].canvas.isConnected) {
      stop();
      return;
    }
    frame = requestAnimationFrame(draw);
    // Sparks drift slowly: 60 pictures a second are plenty for them, also
    // where the display shows 120.
    if (now - drawn < 14) return;
    drawn = now;
    const seconds = (now - began) / 1000;
    for (const { canvas, sparks: all } of layers) {
      const width = canvas.clientWidth;
      const height = canvas.clientHeight;
      if (!width || !height) continue;
      const scale = Math.min(2, devicePixelRatio || 1);
      if (canvas.width !== Math.round(width * scale) || canvas.height !== Math.round(height * scale)) {
        canvas.width = Math.round(width * scale);
        canvas.height = Math.round(height * scale);
      }
      const context = canvas.getContext("2d");
      if (!context) continue;
      stamps ??= { sharp: stamp(light, false, 24), soft: stamp(light, true, 56) };
      context.setTransform(scale, 0, 0, scale, 0, 0);
      context.clearRect(0, 0, width, height);
      const plain = canvas.closest(".light-effects") !== null;
      for (const spark of all) {
        if (spark.soft && plain) continue;
        const way = ((seconds + spark.ahead) % spark.time) / spark.time;
        const size = spark.size * (0.5 + 0.5 * way);
        const x = spark.x * width + spark.size / 2 + spark.drift * way;
        const y = height - spark.size / 2 - rise * 1.7 * way;
        context.globalAlpha = spark.shine * glowAt(way);
        context.drawImage(spark.soft ? stamps.soft : stamps.sharp, x - size / 2, y - size / 2, size, size);
      }
    }
  };

  return {
    far: layers[0].canvas,
    near: layers[1].canvas,
    start: () => {
      if (forget || reducedMotion()) return;
      began ||= performance.now();
      paused = 0;
      forget = onRest(rest);
      if (atRest()) paused = performance.now();
      else frame = requestAnimationFrame(draw);
    },
    stop,
  };
}
