// SPDX-License-Identifier: GPL-3.0-only

// How the known games look. Which games exist, where they run and what can
// be downloaded comes from the catalog alone; this file only adds pictures,
// colours and measures. A game in the catalog that is missing here still
// shows up, with a plain box.

import type { Extra } from "../core/types.ts";
import type { TextKey } from "../i18n/index.ts";
import type { GameBuild, GameOverview, Start } from "../core/types.ts";

/** One edition of a box. Widths and depths are shares of the height. */
export interface Edition {
  id: string;
  title: string | { text: TextKey };
  year: string;
  region?: TextKey;
  front?: string;
  back?: string;
  /** The back is shown whole, on black, instead of filling the side. */
  backWhole?: boolean;
  spine?: string;
  logo?: string;
  width: number;
  depth: number;
  colour: string;
  /** How tall it is beside a DVD case, if not as tall: a case of the
   *  PlayStation 3 is lower, that of the Dreamcast lower still. */
  scale?: number;
  /** The plastic of its case, if it is not the black of a DVD case. */
  shell?: "xbox" | "xbox360" | "clear";
  /** There never was such a box; it only stands for the game. */
  madeUp?: boolean;
  /** A case as around a CD, as the Dreamcast has it: wider than tall, with
   *  the hinge left of the booklet. Its back is the card under the tray. */
  jewel?: boolean;
}

/** The platform a box floats over. */
export interface Pad {
  picture?: string;
  /** Centre of the light ring, as a share of the picture's height. */
  centre: number;
  /** Radius of the ring, as a share of the width. */
  ring: number;
  /** Height of the picture as a share of its width. */
  ratio: number;
  /**
   * The solid in the picture: how many sides it has (0 if it is round), half
   * its width on top and below, and its height, as shares of the width.
   */
  shape?: [number, number, number, number];
  /** Colour of the light, "red,green,blue". */
  light: string;
  /** Turns the sand-coloured mist into that colour. */
  hue: string;
  /** The lit parts of the picture alone, drawn over it to breathe. */
  glow?: string;
  /**
   * The platform rendered turning, as steps in one picture with room around
   * each (see motion/pad-turn.ts): how many, in how many columns, the angle
   * of the first and between two in degrees, and after how many degrees it
   * looks the same again, if it does.
   */
  turn?: { atlas: string; frames: number; columns: number; start: number; step: number; repeat?: number };
  /**
   * The outline of a top that is not round: corners in radii of the ring
   * around its middle, y away from the viewer and drawn as flat as the ring.
   * The light on the top follows it instead of a circle.
   */
  outline?: [number, number][];
  /** How flat a circle on the top looks: its height by its width. */
  flat?: number;
  /** Little lamps: x, y, and 1 for the bigger ones at the side. */
  lamps: [number, number, number][];
}

export interface Look {
  name: string;
  year: string;
  tagline?: TextKey;
  logo?: string;
  backdrop?: string;
  windowsOnly?: boolean;
  /** Why, if there is more to it than that. */
  windowsOnlyText?: TextKey;
  /** Nobody may offer it: its own disc installs it. The link has the patch. */
  ownDisc?: { link: string };
  /** Deck16 fetches it as a whole from the players who keep it: how many
   *  bytes, their name, and the link to their page. */
  fetched?: { size: number; by: string; link: string };
  /** What to know about playing it online, with a link to the service. */
  online?: { text: TextKey; link: string; linkText: TextKey };
  /** Something that belongs to it and has to be fetched elsewhere. */
  extraLink?: { text: TextKey; link: string };
  editions: [Edition, ...Edition[]];
  pad: Pad;
}

/** Their names are the same in every language. */
export const EXTRAS: Record<Extra, string> = {
  napali: "Return to Na Pali",
  xmp: "Unreal II XMP",
};

const PLAIN_PAD: Pad = {
  centre: 0.35,
  ring: 0.15,
  ratio: 0.283,
  light: "90,214,236",
  hue: "150deg",
  lamps: [],
};

// In the order they came out, which is their order in the app.
export const LOOKS: Record<string, Look> = {
  unreal: {
    name: "Unreal Gold",
    year: "1998",
    tagline: "tagline.unreal",
    logo: "logo/unrealgold.webp",
    backdrop: "unreal",
    editions: [
      {
        id: "us", title: "Unreal", year: "1998", region: "region.northAmerica",
        front: "box/unreal-us-f.webp", back: "box/unreal-us-b.webp", spine: "box/unreal-us-s.webp",
        logo: "logo/unreal.webp", width: 0.815, depth: 0.166, colour: "#14131c",
      },
      {
        id: "de", title: { text: "edition.uncut" }, year: "1998", region: "region.germany",
        front: "box/unreal-de-f.webp", back: "box/unreal-de-b.webp",
        logo: "logo/unreal.webp", width: 0.768, depth: 0.2, colour: "#0c0b0f",
      },
      {
        id: "eu", title: "Unreal", year: "1998", region: "region.europe",
        front: "box/unreal-eu-f.webp", back: "box/unreal-eu-b.webp",
        logo: "logo/unreal.webp", width: 0.786, depth: 0.2, colour: "#0c0b0f",
      },
      {
        id: "gold", title: "Unreal Gold", year: "2000", region: "region.northAmerica",
        front: "box/gold-f.webp", back: "box/gold-b.webp",
        logo: "logo/unrealgold.webp", width: 0.8, depth: 0.2, colour: "#1d2620",
      },
    ],
    pad: {
      picture: "pad-unreal.webp", glow: "pad-unreal-glow.webp", centre: 0.4288, ring: 0.1349, ratio: 0.3119, flat: 0.344,
      turn: { atlas: "pad-unreal-turn.webp", frames: 24, columns: 6, start: 0, step: 2.5, repeat: 60 },
      light: "176,136,255", hue: "215deg",
      lamps: [],
    },
  },
  ut99: {
    name: "Unreal Tournament",
    year: "1999",
    tagline: "tagline.ut99",
    logo: "logo/ut99.webp",
    backdrop: "ut99",
    editions: [
      {
        id: "orig", title: { text: "edition.original" }, year: "1999", region: "region.world",
        front: "box/ut99-orig-f.webp", back: "box/ut99-orig-b.webp", backWhole: true,
        logo: "logo/ut99.webp", width: 0.795, depth: 0.2, colour: "#1b1636",
      },
      {
        id: "goty", title: { text: "edition.goty" }, year: "2000", region: "region.northAmerica",
        front: "box/ut99-goty-f.webp", back: "box/ut99-goty-b.webp",
        logo: "logo/ut99-goty.webp", width: 0.826, depth: 0.2, colour: "#3b0e09",
      },
    ],
    pad: {
      picture: "pad-ut99.webp", glow: "pad-ut99-glow.webp", centre: 0.4604, ring: 0.1337, ratio: 0.3226, flat: 0.346,
      turn: { atlas: "pad-ut99-turn.webp", frames: 24, columns: 6, start: 0, step: 1.875, repeat: 45 },
      light: "255,206,112", hue: "-8deg",
      lamps: [],
    },
  },
  ut2003: {
    name: "Unreal Tournament 2003",
    year: "2002",
    tagline: "tagline.ut2003",
    logo: "logo/ut2003.webp",
    backdrop: "ut2003",
    windowsOnly: true,
    windowsOnlyText: "game.ut2003Elsewhere",
    ownDisc: { link: "ut2003-patch" },
    editions: [
      {
        id: "eu", title: { text: "edition.original" }, year: "2002", region: "region.europe",
        front: "box/ut2003-f.webp", back: "box/ut2003-b.webp",
        logo: "logo/ut2003.webp", width: 0.709, depth: 0.075, colour: "#14161c",
      },
    ],
    pad: {
      picture: "pad-ut2003.webp", centre: 0.4597, ring: 0.12, ratio: 0.3267, flat: 0.34,
      turn: { atlas: "pad-ut2003-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
      outline: [[0, 1.22], [-1.06, -0.42], [1.06, -0.42]],
      light: "120,190,255", hue: "165deg",
      lamps: [],
    },
  },
  unreal2: {
    name: "Unreal II",
    year: "2003",
    tagline: "tagline.unreal2",
    logo: "logo/unreal2.webp",
    backdrop: "unreal2",
    windowsOnly: true,
    ownDisc: { link: "unreal2-patch" },
    extraLink: { text: "xmp.text", link: "unreal2-xmp" },
    editions: [
      {
        id: "eu", title: "The Awakening", year: "2003", region: "region.europe",
        front: "box/u2-eu-f.webp", back: "box/u2-eu-b.webp", spine: "box/u2-eu-s.webp",
        logo: "logo/unreal2.webp", width: 0.713, depth: 0.075, colour: "#4e0902",
      },
      {
        id: "us", title: "The Awakening", year: "2003", region: "region.northAmerica",
        front: "box/u2-us-f.webp", back: "box/u2-us-b.webp", spine: "box/u2-us-s.webp",
        logo: "logo/unreal2.webp", width: 0.697, depth: 0.2, colour: "#43170f",
      },
      {
        id: "kr", title: { text: "edition.special" }, year: "2004", region: "region.korea",
        front: "box/u2-kr-f.webp", back: "box/u2x-b.webp",
        logo: "logo/unreal2.webp", width: 0.796, depth: 0.2, colour: "#111111",
      },
    ],
    pad: {
      picture: "pad-unreal2.webp", glow: "pad-unreal2-glow.webp", centre: 0.4876, ring: 0.1457, ratio: 0.3354, flat: 0.342,
      turn: { atlas: "pad-unreal2-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
      outline: [[0.993, 0.411], [0.411, 0.993], [-0.411, 0.993], [-0.993, 0.411], [-0.993, -0.411], [-0.411, -0.993], [0.411, -0.993], [0.993, -0.411]],
      light: "255,70,50", hue: "-48deg",
      lamps: [],
    },
  },
  ut2004: {
    name: "Unreal Tournament 2004",
    year: "2004",
    tagline: "tagline.ut2004",
    logo: "logo/ut2004.webp",
    backdrop: "ut2004",
    editions: [
      {
        id: "std", title: { text: "edition.dvd" }, year: "2004", region: "region.europe",
        front: "box/ut2004-std-f.webp", back: "box/ut2004-std-b.webp",
        logo: "logo/ut2004.webp", width: 0.709, depth: 0.075, colour: "#101119",
      },
      {
        id: "ece", title: { text: "edition.ece" }, year: "2004", region: "region.northAmerica",
        front: "box/ut2004-ece-f.webp", spine: "box/ut2004-ece-s.webp",
        logo: "logo/ut2004.webp", width: 0.667, depth: 0.075, colour: "#0c1140",
      },
    ],
    pad: {
      picture: "pad-ut2004.webp", centre: 0.4164, ring: 0.156, ratio: 0.3636, flat: 0.34,
      turn: { atlas: "pad-ut2004-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
      // Taken from the picture: the front arms lie lower than the ones behind.
      outline: [[-0.52, 1.39], [-1.27, 1.98], [-1.47, 1.71], [-0.76, 0.9], [-0.76, -1.24], [-1.47, -2.25], [-1.27, -2.46], [-0.39, -1.58], [0.39, -1.58], [1.27, -2.46], [1.47, -2.25], [0.76, -1.24], [0.76, 0.9], [1.47, 1.71], [1.27, 1.98], [0.52, 1.39]],
      light: "255,200,120", hue: "-12deg",
      lamps: [],
    },
  },
};

// The two that came after: the third engine and the fourth.
const RED_PAD: Pad = {
  picture: "pad-ut3.webp", glow: "pad-ut3-glow.webp", centre: 0.3647, ring: 0.1498, ratio: 0.3729, flat: 0.147,
  turn: { atlas: "pad-ut3-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
  light: "255,96,72", hue: "-45deg", lamps: [],
};
LOOKS["ut3"] = {
  name: "Unreal Tournament 3",
  year: "2007",
  tagline: "tagline.ut3",
  logo: "logo/ut3.webp",
  backdrop: "ut3",
  windowsOnly: true,
  ownDisc: { link: "ut3sk" },
  online: { text: "online.ut3", link: "ut3sk-master", linkText: "online.ut3Link" },
  editions: [{
    id: "eu", title: "Unreal Tournament 3", year: "2007", region: "region.europe",
    front: "box/ut3-f.webp", back: "box/ut3-b.webp", logo: "logo/ut3.webp",
    width: 0.709, depth: 0.075, colour: "#2a0b09",
  }],
  pad: RED_PAD,
};
LOOKS["ut4"] = {
  name: "Unreal Tournament Pre-Alpha",
  year: "2014",
  tagline: "tagline.ut4",
  logo: "logo/ut4.webp",
  backdrop: "ut4",
  windowsOnly: true,
  fetched: { size: 10_321_694_322, by: "UT4ever", link: "ut4ever" },
  online: { text: "online.ut4", link: "ut4-account", linkText: "online.ut4Link" },
  editions: [{
    id: "pre", title: "Pre-Alpha", year: "2014",
    front: "box/ut4-f.webp", logo: "logo/ut4.webp", madeUp: true,
    width: 0.737, depth: 0.075, colour: "#20262c",
  }],
  pad: {
    picture: "pad-ut4.webp", glow: "pad-ut4-glow.webp", centre: 0.4178, ring: 0.2149, ratio: 0.3421, flat: 0.357,
    turn: { atlas: "pad-ut4-turn.webp", frames: 37, columns: 7, start: -90, step: 5 },
    light: "120,190,255", hue: "165deg", lamps: [],
  },
};

/** What can be said about a game on this computer. */
export type Availability =
  | { kind: "available"; build: GameBuild }
  | { kind: "unavailable"; reason: string }
  | { kind: "not-in-catalog" };

export interface Game {
  id: string;
  name: string;
  look: Look;
  availability: Availability;
  entry?: GameOverview;
}

function availability(
  entry: GameOverview | undefined,
  look: Look | undefined,
  os: string,
): Availability {
  if (entry) {
    if (entry.available && entry.build) return { kind: "available", build: entry.build };
    return { kind: "unavailable", reason: entry.reason ?? "not-offered" };
  }
  // Known for certain even without the catalog. A Mac runs them with Wine.
  if (look?.windowsOnly && os !== "windows" && os !== "macos") return { kind: "unavailable", reason: "windows-only" };
  return { kind: "not-in-catalog" };
}

function plainLook(entry: GameOverview): Look {
  return {
    name: entry.name,
    year: "",
    editions: [{ id: "plain", title: entry.name, year: "", width: 0.75, depth: 0.15, colour: "#16202a" }],
    pad: PLAIN_PAD,
  };
}

/** The known games first, in their order, then whatever else the catalog has. */
export function listGames(machine: Start["machine"]): Game[] {
  const entries = new Map(machine.games.map((entry) => [entry.id, entry]));
  const known = Object.entries(LOOKS).map(([id, look]): Game => {
    const entry = entries.get(id);
    return {
      id,
      name: look.name,
      look,
      availability: availability(entry, look, machine.os),
      ...(entry && { entry }),
    };
  });
  const others = machine.games
    .filter((entry) => !Object.hasOwn(LOOKS, entry.id))
    .map(
      (entry): Game => ({
        id: entry.id,
        name: entry.name,
        look: plainLook(entry),
        availability: availability(entry, undefined, machine.os),
        entry,
      }),
    );
  return [...known, ...others];
}
