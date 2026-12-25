// SPDX-License-Identifier: GPL-3.0-only

// The platform under a box, with its light. All light effects sit inside
// one element, so that a resting pad can switch them off in one go.

import type { App } from "../app.ts";
import type { Pad } from "../data/games.ts";
import { css, h, svg } from "../design/dom.ts";
import { createSteps } from "../motion/pad-steps.ts";
import { createSparks, type Sparks } from "../motion/sparks.ts";
import { padPicture } from "./pictures.ts";

function lamps(pad: Pad): HTMLElement[] {
  return pad.lamps.map(([x, y, big], i) => {
    const delay = big ? ((i * 1.37) % 1) * 8 : (i / pad.lamps.length) * 7;
    return h("i", {
      class: big ? "big" : "",
      style: {
        left: `${(x * 100).toFixed(1)}%`,
        top: `${(y * 100).toFixed(1)}%`,
        "animation-delay": `${(-delay).toFixed(2)}s`,
      },
    });
  });
}

/** The lit parts of the picture, breathing over it, if it has them. */
function sheen(app: App, pad: Pad): HTMLElement[] {
  const address = pad.picture && pad.glow ? app.picture(pad.glow) : null;
  const picture = address && h("img", { src: address, alt: "", draggable: "false" });
  return picture ? [h("span", { class: "sheen" }, picture)] : [];
}

/**
 * The light on the top: a soft pulse and a wave that runs out now and then.
 * Round for a round top; a pad of another shape gives its outline, and the
 * light takes that shape instead of a circle.
 */
function ring(pad: Pad): HTMLElement {
  if (!pad.outline) {
    return h(
      "div",
      { class: "ring" },
      h("i", { class: "pulse" }),
      h("i", { class: "wave" }),
      h("i", { class: "wave later" }),
    );
  }
  // Top view, in radii of the ring, y away from the viewer; the box of the
  // ring squeezes it to the flat look of the top.
  const points = pad.outline.map(([x, y]) => `${x},${-y}`).join(" ");
  const shape = (kind: string) =>
    svg(
      "svg",
      { class: kind, viewBox: "-1 -1 2 2", preserveAspectRatio: "none", "aria-hidden": "true" },
      ...(kind.startsWith("wave")
        ? [
            svg("polygon", { points, class: "halo", "vector-effect": "non-scaling-stroke" }),
            svg("polygon", { points, class: "line", "vector-effect": "non-scaling-stroke" }),
          ]
        : [
            svg("polygon", { points, class: "fill" }),
            svg("polygon", { points, class: "core", transform: "scale(0.6)" }),
          ]),
    );
  const element = h("div", { class: "ring shaped" });
  element.append(shape("pulse"), shape("wave"), shape("wave later"));
  return element;
}

/** Stands in where there is no picture: a plain disc with a ring of light. */
function drawnPad(pad: Pad): SVGElement {
  const width = 400;
  const height = width * pad.ratio;
  const y = height * pad.centre;
  const oval = (rx: number, ry: number, kind: string, cy = y) =>
    svg("ellipse", { cx: width / 2, cy, rx, ry, class: kind });
  const ring = width * pad.ring;
  return svg(
    "svg",
    { class: "pad-picture", viewBox: `0 0 ${width} ${height}`, "aria-hidden": "true" },
    oval(190, 36, "pad-foot", y + 20),
    oval(186, 34, "pad-top"),
    oval(ring * 1.9, ring * 0.38, "pad-groove"),
    oval(ring, ring * 0.2, "pad-ring"),
  );
}

/** The parts of the light, in the order they come on (see pad.css). */
const PARTS = ["part-1", "part-2", "part-3"] as const;

/** The sparks of each pad, to let them rise and rest with its light. */
const sparksOf = new WeakMap<HTMLElement, Sparks>();

/**
 * Switches the light of a pad on: a part per frame, then all of it fades
 * in. Returns the function that stops it halfway.
 */
export function light(pad: HTMLElement): () => void {
  let part = 0;
  let frame = requestAnimationFrame(function next() {
    const name = PARTS[part++];
    pad.classList.add(name ?? "lit");
    if (!name) sparksOf.get(pad)?.start();
    frame = name ? requestAnimationFrame(next) : 0;
  });
  return () => cancelAnimationFrame(frame);
}

/** Switches the light off, and lets all of it rest. */
export function dark(pad: HTMLElement): void {
  pad.classList.remove("lit", ...PARTS);
  sparksOf.get(pad)?.stop();
}

/**
 * A pad is dark until `light` switches it on.
 *
 * `width` is the width of the light, about four fifths of the box width.
 */
export function createPad(app: App, pad: Pad, width: number): HTMLElement {
  const sparks = createSparks(pad.light, width);
  const element = h(
    "div",
    { class: "pad", "aria-hidden": "true" },
    padPicture(app, pad.picture) ?? drawnPad(pad),
    ...[createSteps(app, pad)].filter((steps) => steps !== null),
    h(
      "div",
      { class: "glow" },
      ...sheen(app, pad),
      ring(pad),
      h("div", { class: "lamps" }, ...lamps(pad)),
      h("div", { class: "beam" }, h("i", { class: "haze" })),
      sparks.far,
      h("div", { class: "mist" }, h("i"), h("i")),
    ),
    sparks.near,
  );
  sparksOf.set(element, sparks);
  css(element, {
    "--light-width": `${width}px`,
    "--light": pad.light,
    "--hue": pad.hue,
    "--centre": String(pad.centre),
    "--ring": String(pad.ring),
    "--flat": String(pad.flat ?? 0.2),
    "--ratio": String(pad.ratio),
  });
  return element;
}
