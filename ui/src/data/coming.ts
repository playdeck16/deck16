// SPDX-License-Identifier: GPL-3.0-only

// The versions for consoles, which an emulator runs, and how well each of
// them runs on each system. Sources, all looked up on 16 December 2026: the
// compatibility lists of xemu, RPCS3, Xenia and PCSX2, and our own tries on
// a Mac. On the start they stand behind the game they are a version of, see
// titles.ts.

import type { TextKey } from "../i18n/index.ts";
import { type Game, type Look, LOOKS, type Pad } from "./games.ts";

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


const pad = (from: string, picture: string, light: string, hue: string): Pad => ({
  ...LOOKS[from]!.pad, picture, light, hue,
});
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
        front: "box/ps2-f.jpg", back: "box/ps2-b.jpg", spine: "box/ps2-s.jpg",
        width: 0.709, depth: 0.077, colour: "#15132c",
      }],
      pad: LOOKS["ut99"]!.pad,
    },
  },
  dc: {
    platform: "Dreamcast", text: "coming.dc", ownDisc: true,
    ways: emulated("Flycast", "open", "open", "open"),
    look: {
      name: "Unreal Tournament", year: "2001", logo: "logo/ut99.webp", backdrop: "dc",
      editions: [{
        id: "eu", title: "Unreal Tournament", year: "2001", region: "region.europe",
        front: "box/dc-f.jpg", logo: "logo/ut99.webp",
        width: 1.012, depth: 0.085, colour: "#1b2320", scale: 0.66, shell: "clear",
      }],
      pad: LOOKS["ut99"]!.pad,
    },
  },
  uc: {
    platform: "Xbox", text: "coming.uc", ownDisc: true,
    ways: emulated("xemu", "partly", "open", "open"),
    look: {
      name: "Unreal Championship", year: "2002", logo: "logo/uc.webp", backdrop: "uc",
      editions: [{
        id: "us", title: "Unreal Championship", year: "2002", region: "region.northAmerica",
        front: "box/uc-f.jpg", back: "box/uc-b.jpg", spine: "box/uc-s.jpg",
        width: 0.697, depth: 0.075, colour: "#101210", shell: "xbox",
      }],
      pad: LOOKS["unreal2"]!.pad,
    },
  },
  u2x: {
    platform: "Xbox", text: "coming.u2x", ownDisc: true,
    ways: emulated("xemu", "open", "open", "partly"),
    look: {
      name: "Unreal II: The Awakening", year: "2004", logo: "logo/unreal2.webp", backdrop: "u2x",
      editions: [{
        id: "us", title: "The Awakening", year: "2004", region: "region.northAmerica",
        front: "box/u2x-f.jpg", back: "box/u2x-b.jpg", spine: "box/u2x-s.jpg",
        width: 0.697, depth: 0.073, colour: "#101210", shell: "xbox",
      }],
      pad: LOOKS["unreal2"]!.pad,
    },
  },
  uc2: {
    platform: "Xbox", text: "coming.uc2", ownDisc: true,
    ways: emulated("xemu", "partly", "open", "open"),
    look: {
      name: "Unreal Championship 2", year: "2005", logo: "logo/uc2.webp", backdrop: "uc2",
      editions: [{
        id: "us", title: "The Liandri Conflict", year: "2005", region: "region.northAmerica",
        front: "box/uc2-f.jpg", back: "box/uc2-b.jpg", spine: "box/uc2-s.jpg",
        width: 0.697, depth: 0.077, colour: "#101210", shell: "xbox",
      }],
      pad: pad("unreal", "pad-uc2.webp", "110,232,245", "145deg"),
    },
  },
  ut3ps3: {
    platform: "PlayStation 3", text: "coming.ut3ps3", ownDisc: true,
    ways: emulated("RPCS3", "good", "open", "good"),
    look: {
      name: "Unreal Tournament 3", year: "2007", logo: "logo/ut3.webp", backdrop: "ut3ps3",
      editions: [{
        id: "us", title: "Unreal Tournament 3", year: "2007", region: "region.northAmerica",
        front: "box/ut3ps3-f.jpg", back: "box/ut3ps3-b.jpg", spine: "box/ut3ps3-s.jpg",
        width: 0.868, depth: 0.0875, colour: "#15171a", scale: 0.9, shell: "clear",
      }],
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
        front: "box/ut3x360-f.jpg", back: "box/ut3x360-b.jpg", logo: "logo/ut3.webp",
        width: 0.709, depth: 0.075, colour: "#4d6b1c", shell: "xbox360",
      }],
      pad: RED,
    },
  },
};

/** The same titles in the shape in which boxes are shown. */
export const COMING_GAMES: readonly Game[] = Object.entries(COMING).map(([id, { look }]) => ({
  id, name: look.name, look, availability: { kind: "not-in-catalog" },
}));
