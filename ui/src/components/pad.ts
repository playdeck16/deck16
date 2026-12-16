// SPDX-License-Identifier: GPL-3.0-only

// The platform under a box, with its light. All light effects sit inside
// one element, so that a resting pad can switch them off in one go.

import type { App } from "../app.ts";
import type { Pad } from "../data/games.ts";
import { css, h, svg } from "../design/dom.ts";

/** Repeatable "random" numbers: the same sparks every time. */
function* numbers(seed: number): Generator<number, never> {
  for (let value = seed; ; ) {
    value = (value * 9301 + 49297) % 233280;
    yield value / 233280;
  }
}

function sparks(count: number, seed: number): HTMLElement[] {
  const source = numbers(seed);
  const next = () => source.next().value;
  return Array.from({ length: count }, (_, i) => {
    const soft = i % 4 === 3;
    const spark = h("i", { class: soft ? "soft" : "" });
    css(spark, {
      "--x": `${(10 + next() * 80).toFixed(1)}%`,
      "--size": `${(soft ? 7 + next() * 7 : 2.4 + next() * 2.8).toFixed(1)}px`,
      "--time": `${(soft ? 9 + next() * 6 : 4.5 + next() * 4.5).toFixed(1)}s`,
      "--delay": `${(-next() * 12).toFixed(1)}s`,
      "--drift": `${((next() - 0.5) * (soft ? 60 : 36)).toFixed(0)}px`,
      "--shine": (soft ? 0.4 + next() * 0.25 : 0.75 + next() * 0.25).toFixed(2),
    });
    return spark;
  });
}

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

/**
 * `width` is the width of the light, about four fifths of the box width.
 * `sparkles` is off for the resting copy in a list.
 */
export function createPad(app: App, pad: Pad, width: number): HTMLElement {
  const picture = app.picture(pad.picture);
  const element = h(
    "div",
    { class: "pad", "aria-hidden": "true" },
    picture
      ? h("img", { class: "pad-picture", src: picture, alt: "", draggable: "false" })
      : drawnPad(pad),
    h(
      "div",
      { class: "glow" },
      h(
        "div",
        { class: "ring" },
        h("i", { class: "pulse" }),
        h("i", { class: "sweep" }),
        h("i", { class: "dashes" }),
        h("i", { class: "dashes inner" }),
      ),
      h("div", { class: "lamps" }, ...lamps(pad)),
      h("div", { class: "beam" }, h("i", { class: "haze" })),
      h("div", { class: "sparks" }, ...sparks(50, 7)),
      h("div", { class: "mist" }, h("i"), h("i")),
    ),
    h("div", { class: "sparks near" }, ...sparks(22, 23)),
  );
  css(element, {
    "--light-width": `${width}px`,
    "--light": pad.light,
    "--hue": pad.hue,
    "--centre": String(pad.centre),
    "--ring": String(pad.ring),
    "--ratio": String(pad.ratio),
  });
  return element;
}
