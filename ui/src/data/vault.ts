// SPDX-License-Identifier: GPL-3.0-only

// What stands in The Vault: one room for each game. The pictures come with
// the app where it has them; the others come from the Internet Archive when
// they are looked at, by their names in crates/core/src/vault.json. What was
// cut out of larger scans (scripts/build-vault-art.py) is only there with
// the app: `isHere` in components/exhibit.ts asks for it. What is told here
// has been read at the source named beside it.

import type { TextKey } from "../i18n/index.ts";
import type { Edition } from "./games.ts";

/** A name that is the same everywhere, or one that is translated. */
type Name = string | { text: TextKey };

export type Piece =
  /** A case or a carton, built like the boxes of the games. */
  | { kind: "case"; edition: Edition }
  | { kind: "box"; sides: Record<Side, string>; width: number; depth: number }
  | { kind: "disc"; picture: string }
  | { kind: "sheet"; picture: string };

export type Side = "front" | "back" | "left" | "right" | "top" | "bottom";

export interface Look {
  piece: Piece;
  /** What is to be seen on it, if that is not plain. */
  note?: TextKey;
}

export interface Exhibit {
  id: string;
  name: Name;
  origin: TextKey;
  text: TextKey;
  source: { link: string };
  looks: readonly [Look, ...Look[]];
}

/**
 * One side of a sheet of paper. A scan shows one page or both of an open
 * booklet. Nothing: there is no scan of it, or it is empty.
 */
export type Paper = {
  page: number;
  part: "whole" | "left" | "right";
  /** The book the scan is found in, if not in this one. */
  of?: string;
} | null;

export interface Book {
  id: string;
  name: string;
  about: TextKey;
  source: { link: string };
  /** Width of one page as a share of its height. */
  ratio: number;
  /** In the order they are read, the outside of the cover first. Two
   *  after each other are the front and the back of one sheet. */
  papers: readonly Paper[];
  /** Only there where its pages come with the app. */
  own?: true;
}

export interface Story {
  when: Name;
  title: TextKey;
  text: TextKey;
  source: { link: string; name: string };
}

/** The story of a whole game, told at length before a picture of it. */
export interface Saga {
  title: TextKey;
  text: TextKey;
  /** The scene and the logo its cover is made of. */
  scene: string;
  logo: string;
  sources: readonly Story["source"][];
}

/** Something from the making of a game: pictures to go through, or a film, a
 *  talk or an article to be found at its source. */
export interface Extra {
  id: string;
  kind: "gallery" | "video" | "talk" | "article";
  name: Name;
  origin: TextKey;
  text: TextKey;
  source: { link: string };
  /** Its picture on the card; without one, a cover is made like a saga's. */
  cover?: string;
  scene: string;
  logo: string;
  /** What a gallery shows, with what each picture is called. */
  pictures?: readonly { picture: string; name?: string }[];
}

export interface Room {
  sagas: readonly Saga[];
  extras: readonly Extra[];
  exhibits: readonly Exhibit[];
  books: readonly Book[];
  stories: readonly Story[];
}

const range = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => from + i);
const pages = (from: number, to = from): Paper[] =>
  range(from, to).map((page) => ({ page, part: "whole" }));
const spreads = (from: number, to: number): Paper[] =>
  range(from, to).flatMap((page): Paper[] => [
    { page, part: "left" },
    { page, part: "right" },
  ]);

const sheet = (picture: string, note?: TextKey): Look => ({
  piece: { kind: "sheet", picture },
  ...(note && { note }),
});
const disc = (picture: string, note?: TextKey): Look => ({
  piece: { kind: "disc", picture },
  ...(note && { note }),
});

/** A side of a case that was cut out of a scan. */
const side = (name: string) => `vault/case-${name}_show.webp`;
/** What stands on a side nobody has scanned: the logo, on this green. */
const GREEN = "#143532";
const numbered = (name: string, count: number, names: readonly string[] = []) =>
  range(1, count).map((number) => {
    const called = names[number - 1];
    return { picture: `${name}-${number}`, ...(called && { name: called }) };
  });
/** A cover: the scene of a game with its logo before it. */
const cover = (scene: string, logo = scene) => ({ scene: `bgb/${scene}.jpg`, logo: `logo/${logo}.webp` });

const UNREAL = { link: "wikipedia-unreal", name: "Wikipedia" };
const UT = { link: "wikipedia-ut99", name: "Wikipedia" };
const UC = { link: "wikipedia-uc", name: "Wikipedia" };
const UT2003 = { link: "wikipedia-ut2003", name: "Wikipedia" };
const UNREAL2 = { link: "wikipedia-unreal2", name: "Wikipedia" };
const LEGEND = { link: "wikipedia-legend", name: "Wikipedia" };
const UT2004 = { link: "wikipedia-ut2004", name: "Wikipedia" };
const UC2 = { link: "wikipedia-uc2", name: "Wikipedia" };
const UT3 = { link: "wikipedia-ut3", name: "Wikipedia" };
const UT4 = { link: "wikipedia-ut4", name: "Wikipedia" };
const LIANDRI = { link: "liandri-deck16", name: "Liandri Archives" };

const ANTHOLOGY: Exhibit = {
  id: "anthology",
  name: "Unreal Anthology",
  origin: "vault.anthologyOrigin",
  text: "vault.anthology",
  source: { link: "vault-anthology" },
  looks: [
    {
      piece: {
        kind: "box",
        sides: {
          front: "anthology-front",
          back: "anthology-back",
          left: "anthology-left",
          right: "anthology-right",
          top: "anthology-top",
          bottom: "anthology-bottom",
        },
        width: 1.4,
        depth: 0.15,
      },
      note: "vault.anthologyBox",
    },
    {
      piece: {
        kind: "case",
        edition: {
          id: "vault-anthology", title: "Unreal Anthology", year: "2006", region: "region.northAmerica",
          front: side("anthology-front"), back: side("anthology-back"), spine: side("anthology-spine"),
          width: 0.711, depth: 0.077, colour: "#0c0d10",
        },
      },
      note: "vault.anthologyCase",
    },
  ],
};

/** By the id of the title, see titles.ts. */
export const ROOMS: Readonly<Record<string, Room>> = {
  unreal: {
    sagas: [
      {
        title: "vault.saga.unreal", text: "vault.saga.unrealText", ...cover("unreal"),
        sources: [{ link: "music-unreal", name: "Liandri Archives" }],
      },
    ],
    extras: [
      {
        id: "prototypes", kind: "gallery",
        name: { text: "vault.proto" }, origin: "vault.protoOrigin", text: "vault.protoText",
        source: { link: "vault-prototypes" }, cover: "proto-6", ...cover("unreal"),
        pictures: numbered("proto", 11, [
          "Tech demo · 9/1995", "Tech demo · 12/1995", "Unreal 0.83 · 1996", "Unreal 0.864v", "Unreal 0.867z",
          "Unreal 0.874d", "Unreal 0.88", "Unreal 0.99", "Unreal · PlayStation", "Unreal II · Build 411",
          "Unreal II · Build 697",
        ]),
      },
      {
        id: "splash", kind: "gallery",
        name: { text: "vault.splash" }, origin: "vault.splashOrigin", text: "vault.splashText",
        source: { link: "vault-splash" }, cover: "splash-12", ...cover("unreal"),
        pictures: numbered("splash", 25),
      },
    ],
    exhibits: [
      {
        id: "max",
        name: "Unreal Gold · Serie MAX",
        origin: "vault.maxOrigin",
        text: "vault.max",
        source: { link: "vault-max" },
        looks: [
          {
            piece: {
              kind: "case",
              edition: {
                id: "vault-max", title: "Unreal Gold", year: "2001",
                front: side("max-front"), back: side("max-back"), spine: side("max-spine"),
                width: 1.136, depth: 0.083, colour: "#16181a", jewel: true,
              },
            },
            note: "vault.maxBox",
          },
          disc("max-disc", "vault.maxDisc"),
        ],
      },
      {
        id: "images",
        name: { text: "vault.images" },
        origin: "vault.imagesOrigin",
        text: "vault.imagesText",
        source: { link: "vault-disc-images" },
        looks: [disc("disc-images")],
      },
    ],
    books: [
      {
        id: "unreal-en",
        name: "Unreal",
        about: "vault.bookEnglish98",
        source: { link: "vault-book-unreal-en" },
        ratio: 0.707,
        papers: [...pages(0), null, ...pages(1), ...spreads(2, 16), ...pages(17)],
      },
      {
        id: "unreal-de",
        name: "Unreal",
        about: "vault.bookGerman98",
        source: { link: "vault-book-unreal-de" },
        ratio: 0.707,
        // The loose sheet that lay in it, open before the back cover.
        papers: [
          ...pages(0), null, ...pages(2, 30),
          { page: 0, part: "left", of: "unreal-de-extra" },
          { page: 0, part: "right", of: "unreal-de-extra" },
          ...pages(31),
        ],
      },
      {
        id: "unreal-it",
        name: "Unreal",
        about: "vault.bookItalian98",
        source: { link: "vault-book-unreal-it" },
        ratio: 0.7,
        papers: [...pages(0), ...spreads(1, 15), ...pages(16)],
      },
      {
        id: "unreal-1990",
        name: "Unreal",
        about: "vault.book1990",
        source: { link: "vault-book-unreal-1990" },
        ratio: 0.645,
        papers: [...pages(0), ...spreads(1, 5), ...pages(6)],
      },
    ],
    stories: [
      { when: "1990", title: "vault.other", text: "vault.otherText", source: { link: "wikipedia-unreal-1990", name: "Wikipedia" } },
      { when: { text: "vault.early" }, title: "vault.pinball", text: "vault.pinballText", source: UNREAL },
      { when: { text: "vault.early" }, title: "vault.dragon", text: "vault.dragonText", source: UNREAL },
      { when: { text: "vault.early" }, title: "vault.intel", text: "vault.intelText", source: UNREAL },
      { when: "1998", title: "vault.charts", text: "vault.chartsText", source: UNREAL },
      { when: "1998", title: "vault.quadshot", text: "vault.quadshotText", source: UNREAL },
      { when: "1998", title: "vault.deck16", text: "vault.deck16Text", source: LIANDRI },
      { when: "2008", title: "vault.oldunreal", text: "vault.oldunrealText", source: UNREAL },
    ],
  },
  ut99: {
    sagas: [
      {
        title: "vault.saga.ut99", text: "vault.saga.ut99Text", ...cover("ut99"),
        sources: [
          { link: "vault-postmortem", name: "Game Developer" },
          { link: "music-ut99", name: "Liandri Archives" },
        ],
      },
    ],
    extras: [
      {
        id: "postmortem", kind: "article",
        name: { text: "vault.postmortem" }, origin: "vault.postmortemOrigin", text: "vault.postmortemText",
        source: { link: "vault-postmortem" }, ...cover("ut99-goty-f", "ut99"),
      },
    ],
    exhibits: [
      {
        id: "studio",
        name: { text: "vault.studio" },
        origin: "vault.studioOrigin",
        text: "vault.studioText",
        source: { link: "vault-disc-te" },
        looks: [
          disc("disc-te", "vault.studioTe"),
          disc("disc-manuals", "vault.studioManuals"),
          disc("disc-english", "vault.studioEnglish"),
          disc("disc-layout", "vault.studioLayout"),
        ],
      },
      ANTHOLOGY,
      {
        id: "ps2",
        name: "Unreal Tournament · PlayStation 2",
        origin: "vault.ps2Origin",
        text: "vault.ps2",
        source: { link: "vault-ps2" },
        looks: [
          {
            piece: {
              kind: "case",
              edition: {
                id: "vault-ps2", title: "Unreal Tournament", year: "2000", region: "region.northAmerica",
                front: side("ps2-front"), back: side("ps2-back"), spine: side("ps2-spine"),
                width: 0.71, depth: 0.077, colour: "#15132c",
              },
            },
          },
        ],
      },
      {
        id: "player",
        name: { text: "vault.player" },
        origin: "vault.playerOrigin",
        text: "vault.playerText",
        source: { link: "vault-player" },
        looks: [sheet("dreamcast-preview")],
      },
    ],
    books: [
      {
        id: "ut99-goty",
        name: "Unreal Tournament",
        about: "vault.bookGoty",
        source: { link: "vault-book-ut99" },
        ratio: 0.66,
        papers: [null, null, ...pages(0, 40), null],
      },
      {
        id: "ut99-ps2",
        name: "Unreal Tournament",
        about: "vault.bookPs2",
        source: { link: "vault-book-ut99-ps2" },
        ratio: 0.63,
        papers: pages(0, 23),
      },
      {
        id: "ut99-guide",
        name: "GameSpot Game Guide",
        about: "vault.bookGuide",
        source: { link: "vault-book-ut99-guide" },
        ratio: 0.773,
        papers: [...pages(0, 126), null],
      },
    ],
    stories: [
      { when: "1999", title: "vault.porter", text: "vault.porterText", source: UT },
      { when: "1999", title: "vault.numbers", text: "vault.numbersText", source: UT },
      { when: "1999", title: "vault.brackets", text: "vault.bracketsText", source: LIANDRI },
      { when: "2000", title: "vault.goty", text: "vault.gotyText", source: UT },
      { when: "2001", title: "vault.secret", text: "vault.secretText", source: UT },
    ],
  },
  uc: {
    sagas: [
      {
        title: "vault.saga.uc", text: "vault.saga.ucText", ...cover("uc"),
        sources: [UC, { link: "music-uc", name: "Liandri Archives" }],
      },
    ],
    extras: [],
    exhibits: [],
    books: [
      {
        id: "uc",
        name: "Unreal Championship",
        about: "vault.bookXbox",
        source: { link: "vault-book-uc" },
        ratio: 0.634,
        papers: [{ page: 0, part: "right" }, ...spreads(1, 17), { page: 0, part: "left" }],
      },
    ],
    stories: [
      { when: "2010", title: "vault.live", text: "vault.liveText", source: UC },
    ],
  },
  ut2003: {
    sagas: [
      {
        title: "vault.saga.ut2003", text: "vault.saga.ut2003Text", ...cover("ut2003"),
        sources: [{ link: "liandri-ut2003", name: "Liandri Archives" }],
      },
    ],
    extras: [
      {
        id: "cliffyb", kind: "video",
        name: { text: "vault.cliffy" }, origin: "vault.cliffyOrigin", text: "vault.cliffyText",
        source: { link: "vault-cliffyb" }, cover: "cliffyb", ...cover("ut2003"),
      },
    ],
    exhibits: [],
    books: [
      {
        id: "ut2003",
        name: "Unreal Tournament 2003",
        about: "vault.book2003",
        source: { link: "vault-book-ut2003" },
        ratio: 1.008,
        papers: [null, ...spreads(1, 15), null],
      },
    ],
    stories: [
      { when: "2002", title: "vault.demo", text: "vault.demoText", source: UT2003 },
      { when: "2002", title: "vault.engine", text: "vault.engineText", source: UT2003 },
    ],
  },
  unreal2: {
    sagas: [
      {
        title: "vault.saga.unreal2", text: "vault.saga.unreal2Text", ...cover("unreal2"),
        sources: [
          { link: "pcgamer-unreal2", name: "PC Gamer" },
          { link: "liandri-unreal2", name: "Liandri Archives" },
        ],
      },
      {
        title: "vault.saga.xmp", text: "vault.saga.xmpText", ...cover("u2x", "unreal2"),
        sources: [{ link: "liandri-xmp", name: "Liandri Archives" }, UNREAL2],
      },
    ],
    extras: [],
    exhibits: [
      {
        id: "nbox",
        name: "Unreal II · MSI NBox",
        origin: "vault.nboxOrigin",
        text: "vault.nbox",
        source: { link: "vault-nbox" },
        looks: [
          {
            piece: {
              kind: "case",
              edition: {
                id: "vault-nbox", title: "Unreal II", year: "2003",
                front: side("nbox-front"), logo: "logo/unreal2.webp",
                width: 1.136, depth: 0.083, colour: GREEN, jewel: true,
              },
            },
          },
        ],
      },
    ],
    books: [
      {
        id: "unreal2",
        name: "Unreal II: The Awakening",
        about: "vault.bookUnreal2",
        source: { link: "vault-book-unreal2-shop" },
        ratio: 1.007,
        papers: [null, ...spreads(1, 17), null],
      },
      {
        id: "unreal2-oem",
        name: "Unreal II: The Awakening",
        about: "vault.bookOem",
        source: { link: "vault-book-unreal2" },
        ratio: 0.637,
        papers: [...pages(0), null, ...pages(2, 17), null, ...pages(19)],
      },
    ],
    stories: [
      { when: "1989", title: "vault.legend", text: "vault.legendText", source: LEGEND },
      { when: "2003", title: "vault.britain", text: "vault.britainText", source: UNREAL2 },
    ],
  },
  ut2004: {
    sagas: [
      {
        title: "vault.saga.ut2004", text: "vault.saga.ut2004Text", ...cover("ut2004"),
        sources: [UT2004, { link: "music-ut2004", name: "Liandri Archives" }],
      },
    ],
    extras: [
      {
        id: "kit", kind: "gallery",
        name: "UT2004 Fansite Kit", origin: "vault.kitOrigin", text: "vault.kit",
        source: { link: "vault-kit" }, cover: "kit-cover", ...cover("ut2004-2", "ut2004"),
        pictures: [
          { picture: "kit-cover" },
          { picture: "kit-flap" },
          ...numbered("kit", 8, [
            "Aryss · Tamika", "Jakob · Othello", "Kane · Rae", "Axon", "Enigma", "Cathode", "Xan Kriegor",
            "Skaarj Guardian",
          ]),
        ],
      },
      {
        id: "bonus-dvd", kind: "video",
        name: { text: "vault.dvd" }, origin: "vault.dvdOrigin", text: "vault.dvdText",
        source: { link: "vault-bonus-dvd" }, cover: "bonus-dvd", ...cover("ut2004-3", "ut2004"),
      },
    ],
    exhibits: [
      ANTHOLOGY,
      {
        id: "art",
        name: { text: "vault.art" },
        origin: "vault.artOrigin",
        text: "vault.artText",
        source: { link: "vault-art" },
        looks: [sheet("ut2004-art-1"), sheet("ut2004-art-2")],
      },
    ],
    books: [],
    stories: [
      { when: "2004", title: "vault.contest", text: "vault.contestText", source: { link: "wikipedia-contest", name: "Wikipedia" } },
    ],
  },
  uc2: {
    sagas: [
      {
        title: "vault.saga.uc2", text: "vault.saga.uc2Text", ...cover("uc2"),
        sources: [UC2],
      },
    ],
    extras: [],
    exhibits: [],
    books: [],
    stories: [
      { when: "2021", title: "vault.windows", text: "vault.windowsText", source: UC2 },
    ],
  },
  ut3: {
    sagas: [
      {
        title: "vault.saga.ut3", text: "vault.saga.ut3Text", ...cover("ut3"),
        sources: [{ link: "music-ut3", name: "Liandri Archives" }, UT3],
      },
    ],
    extras: [
      {
        id: "gdc", kind: "talk",
        name: { text: "vault.gdc" }, origin: "vault.gdcOrigin", text: "vault.gdcText",
        source: { link: "vault-gdc" }, ...cover("ut3ps3", "ut3"),
      },
    ],
    exhibits: [
      {
        id: "ut3-korea",
        name: "Unreal Tournament 3 · Xbox 360",
        origin: "vault.ut3KoreaOrigin",
        text: "vault.ut3Korea",
        source: { link: "vault-ut3-korea" },
        looks: [
          {
            piece: {
              kind: "case",
              edition: {
                id: "vault-ut3-korea", title: "Unreal Tournament 3", year: "2008", region: "region.korea",
                front: side("ut3-korea-front"), back: side("ut3-korea-back"), spine: side("ut3-korea-spine"),
                width: 0.71, depth: 0.077, colour: "#8dba49", shell: "xbox360",
              },
            },
            note: "vault.maxBox",
          },
          disc("ut3-korea", "vault.ut3KoreaDisc"),
        ],
      },
    ],
    books: [
      {
        id: "ut3-korea-manual",
        name: "Unreal Tournament 3",
        about: "vault.bookKorea360",
        source: { link: "vault-ut3-korea" },
        ratio: 0.637,
        papers: [...pages(0), ...spreads(1, 19), ...pages(20)],
        own: true,
      },
      {
        id: "ut3-ps3-korea",
        name: "Unreal Tournament 3",
        about: "vault.bookKoreaPs3",
        source: { link: "vault-book-ut3-ps3" },
        ratio: 0.74,
        papers: [...pages(1, 43), ...pages(0)],
        own: true,
      },
    ],
    stories: [
      { when: "2007", title: "vault.ps3", text: "vault.ps3Text", source: UT3 },
      { when: "2008", title: "vault.linux", text: "vault.linuxText", source: UT3 },
    ],
  },
  ut4: {
    sagas: [
      {
        title: "vault.saga.ut4", text: "vault.saga.ut4Text", ...cover("ut4"),
        sources: [UT4],
      },
    ],
    extras: [
      {
        id: "concept", kind: "gallery",
        name: { text: "vault.concept" }, origin: "vault.conceptOrigin", text: "vault.conceptText",
        source: { link: "vault-concept" }, cover: "concept-2", ...cover("ut4"),
        pictures: numbered("concept", 12),
      },
    ],
    exhibits: [],
    books: [],
    stories: [],
  },
};
