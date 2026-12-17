// SPDX-License-Identifier: GPL-3.0-only

// What stands in The Vault: one room for each game. The pictures come from
// the Internet Archive when they are looked at; their names are those of
// crates/core/src/vault.json. What is told here has been read at the source
// named beside it.

import type { TextKey } from "../i18n/index.ts";

/** A name that is the same everywhere, or one that is translated. */
type Name = string | { text: TextKey };

export type Piece =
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
export type Paper = { page: number; part: "whole" | "left" | "right" } | null;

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
}

export interface Story {
  when: Name;
  title: TextKey;
  text: TextKey;
  source: { link: string; name: string };
}

export interface Room {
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
    sheet("anthology-case", "vault.anthologyCase"),
  ],
};

/** By the id of the title, see titles.ts. */
export const ROOMS: Readonly<Record<string, Room>> = {
  unreal: {
    exhibits: [
      {
        id: "max",
        name: "Unreal Gold · Serie MAX",
        origin: "vault.maxOrigin",
        text: "vault.max",
        source: { link: "vault-max" },
        looks: [
          sheet("max-front", "vault.maxFront"),
          sheet("max-back", "vault.maxBack"),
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
        papers: pages(0, 31),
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
        looks: [sheet("ps2-wrap")],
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
    ],
    stories: [
      { when: "1998", title: "vault.addon", text: "vault.addonText", source: UT },
      { when: "1999", title: "vault.porter", text: "vault.porterText", source: UT },
      { when: "1999", title: "vault.numbers", text: "vault.numbersText", source: UT },
      { when: "1999", title: "vault.brackets", text: "vault.bracketsText", source: LIANDRI },
      { when: "2000", title: "vault.goty", text: "vault.gotyText", source: UT },
      { when: "2001", title: "vault.secret", text: "vault.secretText", source: UT },
    ],
  },
  uc: {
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
      { when: "2002", title: "vault.patch", text: "vault.patchText", source: UC },
      { when: "2010", title: "vault.live", text: "vault.liveText", source: UC },
    ],
  },
  ut2003: {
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
      { when: "2002", title: "vault.twin", text: "vault.twinText", source: UC },
    ],
  },
  unreal2: {
    exhibits: [
      {
        id: "korea",
        name: "Unreal II · Special Edition",
        origin: "vault.koreaOrigin",
        text: "vault.korea",
        source: { link: "vault-korea" },
        looks: [sheet("unreal2-korea")],
      },
    ],
    books: [
      {
        id: "unreal2-oem",
        name: "Unreal II: The Awakening",
        about: "vault.bookOem",
        source: { link: "vault-book-unreal2" },
        ratio: 0.637,
        papers: pages(0, 19),
      },
    ],
    stories: [
      { when: "1989", title: "vault.legend", text: "vault.legendText", source: LEGEND },
      { when: "2003", title: "vault.britain", text: "vault.britainText", source: UNREAL2 },
      { when: "2003", title: "vault.xmp", text: "vault.xmpText", source: UNREAL2 },
    ],
  },
  ut2004: {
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
      {
        id: "kit",
        name: "UT2004 Fansite Kit",
        origin: "vault.kitOrigin",
        text: "vault.kit",
        source: { link: "vault-kit" },
        looks: [sheet("fansite-kit")],
      },
    ],
    books: [],
    stories: [
      { when: "2004", title: "vault.psyonix", text: "vault.psyonixText", source: UT2004 },
      { when: "2004", title: "vault.headset", text: "vault.headsetText", source: UT2004 },
      { when: "2004", title: "vault.contest", text: "vault.contestText", source: { link: "wikipedia-contest", name: "Wikipedia" } },
    ],
  },
  uc2: {
    exhibits: [],
    books: [],
    stories: [
      { when: "2005", title: "vault.raiden", text: "vault.raidenText", source: UC2 },
      { when: "2005", title: "vault.engine2x", text: "vault.engine2xText", source: UC2 },
      { when: "2021", title: "vault.windows", text: "vault.windowsText", source: UC2 },
    ],
  },
  ut3: {
    exhibits: [
      {
        id: "ut3-korea",
        name: "Unreal Tournament 3 · Xbox 360",
        origin: "vault.ut3KoreaOrigin",
        text: "vault.ut3Korea",
        source: { link: "vault-ut3-korea" },
        looks: [disc("ut3-korea")],
      },
    ],
    books: [],
    stories: [
      { when: "2005", title: "vault.renamed", text: "vault.renamedText", source: UT3 },
      { when: "2007", title: "vault.tin", text: "vault.tinText", source: UT3 },
      { when: "2007", title: "vault.ps3", text: "vault.ps3Text", source: UT3 },
      { when: "2008", title: "vault.linux", text: "vault.linuxText", source: UT3 },
    ],
  },
  ut4: {
    exhibits: [],
    books: [],
    stories: [
      { when: "2014", title: "vault.stream", text: "vault.streamText", source: UT4 },
      { when: "2017", title: "vault.lastPatch", text: "vault.lastPatchText", source: UT4 },
      { when: "2023", title: "vault.lights", text: "vault.lightsText", source: UT4 },
    ],
  },
};
