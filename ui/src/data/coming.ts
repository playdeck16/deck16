// SPDX-License-Identifier: GPL-3.0-only

// The versions for consoles, which an emulator runs, and how well each of
// them runs on each system. Sources, all looked up on 16 December 2026: the
// compatibility lists of xemu, RPCS3, Xenia and PCSX2, and our own tries on
// a Mac. On the start they stand behind the game they are a version of, see
// titles.ts.

import type { TextKey } from "../i18n/index.ts";
import { type Edition, type Game, type Look, LOOKS, type Pad } from "./games.ts";

/** How a title runs on a system today, without Deck16. */
export type Level = "good" | "partly" | "open" | "none";

export interface Way {
  level: Level;
  how: TextKey;
  /** The program that does it, if it needs one. */
  with?: string;
}

export interface Coming {
  platform: string;
  text: TextKey;
  ways: { macos: Way; windows: Way; linux: Way };
  /** Needs the user's own disc. */
  ownDisc: boolean;
  look: Look;
}

const emulated = (program: string, windows: Level, macos: Level, linux: Level): Coming["ways"] => {
  const way = (level: Level): Way =>
    level === "none" ? { level, how: "coming.noWay" } : { level, how: "coming.emulator", with: program };
  return { macos: way(macos), windows: way(windows), linux: way(linux) };
};


// The two Championships have no platform of their own in the games: these
// are built for Deck16 from textures of their time (UT2003 for the first,
// Unreal II and UT2003 for the second), in the colours their pads always had.
const CHAMPIONSHIP: Pad = {
  picture: "pad-championship.webp", glow: "pad-championship-glow.webp", centre: 0.4765, ring: 0.1437, ratio: 0.3428, flat: 0.342,
  turn: { atlas: "pad-championship-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
  outline: [[1.263, 0], [0, 1.263], [-1.263, 0], [0, -1.263]],
  light: "255,138,60", hue: "-28deg",
  lamps: [],
};
const CHAMPIONSHIP_2: Pad = {
  picture: "pad-championship-2.webp", glow: "pad-championship-2-glow.webp", centre: 0.4593, ring: 0.1488, ratio: 0.3413, flat: 0.342,
  turn: { atlas: "pad-championship-2-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
  light: "110,232,245", hue: "145deg",
  lamps: [],
};
const RED = LOOKS["ut3"]!.pad;

// In the order they came out.
export const COMING: Record<string, Coming> = {
  ps2: {
    platform: "PlayStation 2", text: "coming.ps2", ownDisc: true,
    ways: emulated("PCSX2", "good", "open", "good"),
    look: {
      name: "Unreal Tournament", year: "2000", logo: "logo/ut99.webp", backdrop: "ps2",
      editions: [{
        id: "us", title: "Unreal Tournament", year: "2000", region: "region.northAmerica",
        front: "box/ps2-f.webp", back: "box/ps2-b.webp", spine: "box/ps2-s.webp",
        width: 0.709, depth: 0.077, colour: "#15132c",
      }, ...(
        // Europe got it a year later, a case for each language. No scan of
        // their spines was found.
        [["uk", "region.uk", 0.71], ["de", "region.germany", 0.697],
          ["fr", "region.france", 0.697], ["es", "region.spain", 0.697]] as const
      ).map(([id, region, width]): Edition => ({
        id, title: "Unreal Tournament", year: "2001", region,
        front: `box/ps2-${id}-f.webp`, back: `box/ps2-${id}-b.webp`, logo: "logo/ut99.webp",
        width, depth: 0.077, colour: "#15132c",
      }))],
      pad: LOOKS["ut99"]!.pad,
    },
  },
  dc: {
    platform: "Dreamcast", text: "coming.dc", ownDisc: true,
    ways: emulated("Flycast", "open", "open", "open"),
    look: {
      name: "Unreal Tournament", year: "2001", logo: "logo/ut99.webp", backdrop: "dc",
      // CD cases: the booklet is square, the hinge beside it makes the case
      // wider than tall. Europe's was twice as thick as America's.
      editions: [{
        id: "eu", title: "Unreal Tournament", year: "2001", region: "region.europe",
        front: "box/dc-eu-f.webp", back: "box/dc-eu-b.webp", spine: "box/dc-eu-s.webp",
        width: 1.136, depth: 0.125, colour: "#1b2320", scale: 0.66, shell: "clear", jewel: true,
      }, {
        id: "us", title: "Unreal Tournament", year: "2001", region: "region.northAmerica",
        front: "box/dc-us-f.webp", back: "box/dc-us-b.webp", spine: "box/dc-us-s.webp",
        width: 1.136, depth: 0.083, colour: "#16181a", scale: 0.66, jewel: true,
      }],
      pad: LOOKS["ut99"]!.pad,
    },
  },
  uc: {
    platform: "Xbox", text: "coming.uc", ownDisc: true,
    // The port of fans, built from the user's disc; tried on a Mac in Wine.
    ways: {
      ...emulated("xemu", "partly", "open", "open"),
      macos: { level: "good", how: "coming.port" },
      windows: { level: "good", how: "coming.port" },
      linux: { level: "good", how: "coming.port" },
    },
    look: {
      name: "Unreal Championship", year: "2002", logo: "logo/uc.webp", backdrop: "uc",
      editions: [{
        id: "us", title: "Unreal Championship", year: "2002", region: "region.northAmerica",
        front: "box/uc-f.webp", back: "box/uc-b.webp", spine: "box/uc-s.webp",
        width: 0.697, depth: 0.075, colour: "#101210", shell: "xbox",
      }, {
        id: "de", title: "Unreal Championship", year: "2002", region: "region.germany",
        front: "box/uc-de-f.webp", back: "box/uc-de-b.webp", logo: "logo/uc.webp",
        width: 0.704, depth: 0.075, colour: "#101210", shell: "xbox",
      }, {
        // The cheaper print of later years; which year, nobody wrote down.
        id: "eucl", title: "Unreal Championship", year: "Classics", region: "region.europe",
        front: "box/uc-eucl-f.webp", back: "box/uc-eucl-b.webp", spine: "box/uc-eucl-s.webp",
        width: 0.718, depth: 0.077, colour: "#101210", shell: "xbox",
      }, {
        id: "decl", title: "Unreal Championship", year: "Classics", region: "region.germany",
        front: "box/uc-decl-f.webp", back: "box/uc-decl-b.webp", logo: "logo/uc.webp",
        width: 0.7, depth: 0.075, colour: "#101210", shell: "xbox",
      }],
      pad: CHAMPIONSHIP,
    },
  },
  u2x: {
    platform: "Xbox", text: "coming.u2x", ownDisc: true,
    ways: emulated("xemu", "open", "open", "partly"),
    look: {
      name: "Unreal II: The Awakening", year: "2004", logo: "logo/unreal2.webp", backdrop: "u2x",
      editions: [{
        id: "us", title: "The Awakening", year: "2004", region: "region.northAmerica",
        front: "box/u2x-f.webp", back: "box/u2x-b.webp", spine: "box/u2x-s.webp",
        width: 0.697, depth: 0.073, colour: "#101210", shell: "xbox",
      }, {
        id: "eu", title: "The Awakening", year: "2004", region: "region.europe",
        front: "box/u2x-eu-f.webp", back: "box/u2x-eu-b.webp", spine: "box/u2x-eu-s.webp",
        width: 0.711, depth: 0.072, colour: "#101210", shell: "xbox",
      }, {
        id: "de", title: "The Awakening", year: "2004", region: "region.germany",
        front: "box/u2x-de-f.webp", back: "box/u2x-de-b.webp", logo: "logo/unreal2.webp",
        width: 0.693, depth: 0.073, colour: "#101210", shell: "xbox",
      }],
      pad: LOOKS["unreal2"]!.pad,
    },
  },
  uc2: {
    platform: "Xbox", text: "coming.uc2", ownDisc: true,
    ways: {
      ...emulated("xemu", "partly", "open", "open"),
      macos: { level: "good", how: "coming.port" },
      windows: { level: "good", how: "coming.port" },
      linux: { level: "good", how: "coming.port" },
    },
    look: {
      name: "Unreal Championship 2", year: "2005", logo: "logo/uc2.webp", backdrop: "uc2",
      editions: [{
        id: "us", title: "The Liandri Conflict", year: "2005", region: "region.northAmerica",
        front: "box/uc2-f.webp", back: "box/uc2-b.webp", spine: "box/uc2-s.webp",
        width: 0.697, depth: 0.077, colour: "#101210", shell: "xbox",
      }, {
        id: "uk", title: "The Liandri Conflict", year: "2005", region: "region.uk",
        front: "box/uc2-uk-f.webp", back: "box/uc2-uk-b.webp", logo: "logo/uc2.webp",
        width: 0.711, depth: 0.077, colour: "#101210", shell: "xbox",
      }],
      pad: CHAMPIONSHIP_2,
    },
  },
  ut3ps3: {
    platform: "PlayStation 3", text: "coming.ut3ps3", ownDisc: true,
    ways: emulated("RPCS3", "good", "open", "good"),
    look: {
      name: "Unreal Tournament 3", year: "2007", logo: "logo/ut3.webp", backdrop: "ut3ps3",
      editions: [{
        id: "us", title: "Unreal Tournament 3", year: "2007", region: "region.northAmerica",
        front: "box/ut3ps3-f.webp", back: "box/ut3ps3-b.webp", spine: "box/ut3ps3-s.webp",
        width: 0.868, depth: 0.0875, colour: "#15171a", scale: 0.9, shell: "clear",
      }, ...(
        [["uk", "region.uk", "2008", 0.864], ["de", "region.germany", "2008", 0.869],
          ["kr", "region.korea", "", 0.872]] as const
      ).map(([id, region, year, width]): Edition => ({
        id, title: "Unreal Tournament 3", year, region,
        front: `box/ut3ps3-${id}-f.webp`, back: `box/ut3ps3-${id}-b.webp`,
        spine: `box/ut3ps3-${id}-s.webp`,
        width, depth: 0.0875, colour: "#15171a", scale: 0.9, shell: "clear",
      }))],
      pad: RED,
    },
  },
  ut3x360: {
    platform: "Xbox 360", text: "coming.ut3x360", ownDisc: true,
    // On a Mac with XeniOS: a match at 30 pictures a second, tried here.
    ways: emulated("Xenia", "partly", "partly", "open"),
    look: {
      name: "Unreal Tournament 3", year: "2008", logo: "logo/ut3.webp", backdrop: "ut3x360",
      editions: [{
        id: "us", title: "Unreal Tournament 3", year: "2008", region: "region.northAmerica",
        front: "box/ut3x360-f.webp", back: "box/ut3x360-b.webp", logo: "logo/ut3.webp",
        width: 0.709, depth: 0.075, colour: "#4d6b1c", shell: "xbox360",
      }, {
        // Only its front was scanned.
        id: "de", title: "Unreal Tournament 3", year: "2008", region: "region.germany",
        front: "box/ut3x360-de-f.webp", logo: "logo/ut3.webp",
        width: 0.707, depth: 0.075, colour: "#4d6b1c", shell: "xbox360",
      }, {
        id: "kr", title: "Unreal Tournament 3", year: "2008", region: "region.korea",
        front: "box/ut3x360-kr-f.webp", back: "box/ut3x360-kr-b.webp", spine: "box/ut3x360-kr-s.webp",
        width: 0.709, depth: 0.072, colour: "#4d6b1c", shell: "xbox360",
      }],
      pad: RED,
    },
  },
};

/** The same titles in the shape in which boxes are shown. */
export const COMING_GAMES: readonly Game[] = Object.entries(COMING).map(([id, { look }]) => ({
  id, name: look.name, look, availability: { kind: "not-in-catalog" },
}));
