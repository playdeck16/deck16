// SPDX-License-Identifier: GPL-3.0-only

import paths from "./logo-paths.json" with { type: "json" };
import { svg } from "./dom.ts";

type Shape = [tag: string, attributes: Record<string, string | number>];

const line = (d: string, width = 1.6): Shape => [
  "path",
  { d, stroke: "currentColor", "stroke-width": width, fill: "none" },
];
const area = (d: string): Shape => ["path", { d, fill: "currentColor" }];
const faint = (d: string): Shape => ["path", { d, fill: "currentColor", "fill-opacity": 0.4 }];

const ICONS = {
  // Rounded by its own outline, and as far from the middle as its weight asks.
  play: [
    [
      "path",
      {
        d: "M5.4 3.6v12.8L16.2 10z",
        fill: "currentColor",
        stroke: "currentColor",
        "stroke-width": 1.8,
        "stroke-linejoin": "round",
      },
    ],
  ],
  download: [
    line("M10 2.5v8.5"),
    line("M5.5 8.5 10 13l4.5-4.5"),
    line("M3 13.5v3.5h14v-3.5"),
  ],
  tune: [line("M3 5h14M3 10h14M3 15h14", 1.4), area("M11 3h3v4h-3zM5 8h3v4H5zM12 13h3v4h-3z")],
  again: [line("M16 10a6 6 0 1 1-1.9-4.4", 1.8), area("M16.8 2.6v5.2h-5.2z")],
  ok: [line("M4 10.5 8 14.5 16 6", 2.2)],
  heart: [area("M10 17 3.2 10.2A4 4 0 0 1 10 5a4 4 0 0 1 6.8 5.2z")],
  globe: [
    line("M10 3a7 7 0 1 0 0 14a7 7 0 1 0 0-14z", 1.5),
    line("M10 3c-4 3.6-4 10.4 0 14c4-3.6 4-10.4 0-14zM3.2 10h13.6", 1.3),
  ],
  trash: [line("M4 5.5h12M8 5.5V3.5h4v2M5.5 5.5l.8 11h7.4l.8-11M8.4 8.5v5M11.6 8.5v5", 1.4)],
  close: [line("M5 5l10 10M15 5 5 15", 1.8)],
  copy: [line("M7 7h10v10H7z", 1.5), line("M13 7V3H3v10h4", 1.5)],
  star: [line("M10 2.8 12.2 7.6l5.2.6-3.9 3.5 1.1 5.1L10 14.2l-4.6 2.6 1.1-5.1L2.6 8.2l5.2-.6z", 1.4)],
  starred: [area("M10 2.2 12.4 7.4l5.7.7-4.2 3.8 1.1 5.6-5-2.8-5 2.8 1.1-5.6L1.9 8.1l5.7-.7z")],
  bell: [line("M5 14V9a5 5 0 0 1 10 0v5l1.5 1.5h-13z", 1.5), area("M8 16.5h4l-2 2z")],
  lock: [line("M6.5 9V6.5a3.5 3.5 0 0 1 7 0V9", 1.6), area("M4.5 9h11v8h-11z")],
  search: [line("M13 8.5a4.5 4.5 0 1 1-9 0 4.5 4.5 0 0 1 9 0z", 1.7), line("M12 12l5 5", 1.9)],
  quick: [area("M11.5 2 4 11.5h4.8L7.8 18 16 8.2h-5z")],
  eye: [line("M2.5 10S5.5 5 10 5s7.5 5 7.5 5-3 5-7.5 5-7.5-5-7.5-5z", 1.5), area("M10 7.8a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 0 0 0-4.4z")],
  grow: [line("M3.5 8V3.5H8M12 3.5h4.5V8M16.5 12v4.5H12M8 16.5H3.5V12", 1.6)],
  shrink: [line("M8 3.5V8H3.5M16.5 8H12V3.5M12 16.5V12h4.5M3.5 12H8v4.5", 1.6)],
  gear: [
    line("M10 2.6v2.6M10 14.8v2.6M2.6 10h2.6M14.8 10h2.6M4.8 4.8l1.8 1.8M13.4 13.4l1.8 1.8M4.8 15.2l1.8-1.8M13.4 6.6l1.8-1.8", 1.7),
    line("M14.2 10a4.2 4.2 0 1 1-8.4 0 4.2 4.2 0 0 1 8.4 0z", 1.6),
    line("M11.6 10a1.6 1.6 0 1 1-3.2 0 1.6 1.6 0 0 1 3.2 0z", 1.4),
  ],
  minimize: [line("M5 10.5h10", 1.6)],
  windowed: [line("M4 7h9v9H4z", 1.5), line("M7 7V4h9v9h-3", 1.5)],
  left: [line("M12.5 4 6.5 10l6 6", 2)],
  right: [line("M7.5 4l6 6-6 6", 2)],
  // Two blades, the one behind like an echo of the first.
  before: [area("M13.4 3h-3.6L4.2 10l5.6 7h3.6L7.8 10z"), faint("M17.2 5.8h-2.4L11.4 10l3.4 4.2h2.4L13.8 10z")],
  after: [area("M6.6 3h3.6l5.6 7-5.6 7H6.6l5.6-7z"), faint("M2.8 5.8h2.4L8.6 10l-3.4 4.2H2.8L6.2 10z")],
  // To stop a stage and let it go on, with the cut corners of everything here.
  hold: [area("M6.6 3.5h2v11l-2 2h-2v-11zM13.4 3.5h2v11l-2 2h-2v-11z")],
  roll: [area("M5 3h2.4L16.8 8.9v2.2L7.4 17H5z")],
  pause: [area("M5.5 4h3.2v12H5.5zM11.3 4h3.2v12h-3.2z")],
  previous: [area("M4.5 4h2.2v12H4.5z"), area("M16 4.2v11.6L7.6 10z")],
  next: [area("M13.3 4h2.2v12h-2.2z"), area("M4 4.2v11.6L12.4 10z")],
  sound: [area("M3 7.5h3.2L10.5 4v12l-4.3-3.5H3z"), line("M13 7.2a4 4 0 0 1 0 5.6M15.2 5a7 7 0 0 1 0 10", 1.5)],
  muted: [area("M3 7.5h3.2L10.5 4v12l-4.3-3.5H3z"), line("M13 7.5l4.5 5M17.5 7.5l-4.5 5", 1.6)],
  music: [area("M8 14.5a2.5 2.2 0 1 1-1.6-2.05V4.6L16.5 3v9.5a2.5 2.2 0 1 1-1.6-2.05V6.2L8 7.3z")],
} satisfies Record<string, Shape[]>;

export type IconName = keyof typeof ICONS;

export function icon(name: IconName, size = 18): SVGElement {
  return svg(
    "svg",
    { class: "i", viewBox: "0 0 20 20", width: size, height: size, "aria-hidden": "true" },
    ...ICONS[name].map(([tag, attributes]) => svg(tag, attributes)),
  );
}

/** The symbol: the cut form with a D and the raised 16. */
export function symbol(size: number): SVGElement {
  return svg(
    "svg",
    { class: "symbol", viewBox: "0 0 40 40", width: size, height: size, "aria-hidden": "true" },
    svg("path", { d: paths.form, class: "sy-form" }),
    svg("path", { d: paths.letter, class: "sy-letter" }),
    svg("path", { d: paths.number, class: "sy-number" }),
  );
}

/** The word mark: DECK in white, 16 in the accent colour. */
export function wordmark(height: number): SVGElement {
  return svg(
    "svg",
    {
      class: "wordmark",
      viewBox: "0 20 212 52",
      width: Math.round((height * 212) / 52),
      height,
      "aria-hidden": "true",
    },
    svg("path", { d: paths.deck, class: "wm-deck" }),
    svg("path", { d: paths.sixteen, class: "wm-sixteen" }),
  );
}

// The apple is from Simple Icons (CC0). The penguin is our own: a filled
// shape like the other two, so that it has the same weight in small sizes.
const SYSTEM_MARKS = {
  macos: "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701",
  windows: "M1 1h10.4v10.4H1zM12.6 1H23v10.4H12.6zM1 12.6h10.4V23H1zM12.6 12.6H23V23H12.6z",
  linux: "M12 .5C9.2.5 7.5 2.5 7.5 5.3c0 1.6.1 2.7-.5 3.9C6.3 10.6 4.2 12.3 2.9 15.1c-.5 1.1-.9 2.2-.6 2.8.3.6 1.2.3 2.1-.6.1.8.3 1.5.6 2.1C6 18.6 8.6 18.7 9.6 20.2c.3.5.5 1 .5 1.6.6.1 1.2.2 1.9.2s1.3-.1 1.9-.2c0-.6.2-1.1.5-1.6 1-1.5 3.6-1.6 4.6-.8.3-.6.5-1.3.6-2.1.9.9 1.8 1.2 2.1.6.3-.6-.1-1.7-.6-2.8-1.3-2.8-3.4-4.5-4.1-5.9-.6-1.2-.5-2.3-.5-3.9C16.5 2.5 14.8.5 12 .5zM10.3 4.1c.6 0 1 .6 1 1.3s-.4 1.3-1 1.3-1-.6-1-1.3.4-1.3 1-1.3zm3.4 0c.6 0 1 .6 1 1.3s-.4 1.3-1 1.3-1-.6-1-1.3.4-1.3 1-1.3zM12 7.2c.9 0 2.5.5 2.5 1 0 .6-1.7 1.9-2.5 1.9s-2.5-1.3-2.5-1.9c0-.5 1.6-1 2.5-1zM6.7 19.5c1.2 0 2.4.8 2.4 2.1 0 1.4-1.5 1.9-3.2 1.9-1.8 0-3.4-.4-3.4-1.4 0-1.3 2.4-2.6 4.2-2.6zm10.6 0c1.8 0 4.2 1.3 4.2 2.6 0 1-1.6 1.4-3.4 1.4-1.7 0-3.2-.5-3.2-1.9 0-1.3 1.2-2.1 2.4-2.1z",
} as const;

/** The mark of an operating system, in the colour of the text beside it. */
export function systemMark(os: keyof typeof SYSTEM_MARKS, size = 14): SVGElement {
  return svg(
    "svg",
    { class: "i", viewBox: "0 0 24 24", width: size, height: size, "aria-hidden": "true" },
    svg("path", { d: SYSTEM_MARKS[os], fill: "currentColor", "fill-rule": "evenodd" }),
  );
}
