// SPDX-License-Identifier: GPL-3.0-only

// The mods Deck16 recommends: one list for every system, with how far each
// one is tried where. Pages, names, authors and pictures are those of the
// Unreal Archive.

import type { Mod, ModEntry, ModKind } from "../core/types.ts";
import type { TextKey } from "../i18n/index.ts";
import type { ModGame } from "./mods.ts";

/** How a pick stands on one system. */
export type Way = "tested" | "community" | "untested";
export type Ways = Record<"macos" | "windows" | "linux", Way>;

export interface Pick {
  entry: ModEntry;
  text: TextKey;
  /** The map it begins on, where that is not the first of them. */
  begins?: string;
  /** A large original picture from its own gallery, if it has one. */
  cover?: string;
  ways: Ways;
}

/** Started out of Deck16's library on a Mac; on Windows, where these mods
 *  come from, the community plays them. Linux is not tried yet. */
const MAC: Ways = { macos: "tested", windows: "community", linux: "untested" };

const pick = (
  page: string, name: string, author: string, date: string, picture: string | null, text: TextKey,
  { begins, cover, from, kind = "gametype", ways = MAC }:
    { begins?: string; cover?: string; from?: string; kind?: ModKind; ways?: Ways } = {},
): Pick => ({
  entry: {
    page: page.endsWith(".html") ? page : `${page}/index.html`, name, kind, author, date, description: "",
    ...((cover ?? picture) && { picture: `s/${page}/${cover ?? picture}` }),
  },
  text,
  ways,
  ...(begins && { begins }),
  ...(cover && { cover: `s/${page}/${cover}` }),
  // One that comes with Deck16, where the archive has none.
  ...(from && { cover: from }),
});

const U = "unreal/gametypes";
const UT = "unreal-tournament/gametypes";
const UT3 = "unreal-tournament-2003/gametypes";
/** What the makers gave out for free themselves. */
const BONUS = "unreal-tournament-2003/patches-updates/bonus-packs";
const U4 = "unreal-tournament-2004/gametypes";

/**
 * The best a game has, for every system alike: what each one is good for,
 * and how far it is tried where. Those with a large original picture from
 * their own gallery come first.
 */
export const PICKS: Record<ModGame, readonly Pick[]> = {
  unreal: [
    pick(`${U}/U/unreal4ever`, "Unreal4Ever", "Unreal4Ever Team", "1999-09-01", "title.png", "pick.u4e",
      { from: "m/unreal4ever-shot.jpg" }),
    pick(`${U}/R/realctf`, "RealCTF", "RealCTF Team", "1999-09", "title.png", "pick.realCtf",
      { from: "m/realctf-shot.jpg" }),
    pick(`${U}/S/snipers-paradise-monster-hunt`, "Sniper's Paradise Monster Hunt", "Sniper's Paradise",
      "2008-09", "banner.jpg", "pick.spHunt", { from: "m/monster-hunt-sp-shot.jpg" }),
    pick(`${U}/C/crystal-castles`, "Crystal Castles", "Crystal Castles Team", "2005-03-24", "title.png", "pick.crystal",
      { from: "m/crystal-castles-shot.jpg" }),
    pick(`${U}/I/infiltration`, "Infiltration", "Infiltration Team", "2007-01-04", "title.png", "pick.infiltration",
      { from: "m/infiltration-unreal-shot.jpg" }),
  ],
  ut99: [
    pick(`${UT}/O/operation-na-pali`, "Operation Na Pali", "Team Vortex", "2002-06-30", "title.png", "pick.naPali",
      { cover: "gallery/01.jpg" }),
    pick(`${UT}/M/monster-hunt`, "Monster Hunt", "Kenneth \"Shrimp\" Watson", "07-2022", "title.png", "pick.monsterHunt",
      { cover: "gallery/Shot00026.png" }),
    pick(`${UT}/C/chaosut`, "ChaosUT", "Chaotic Dreams", "2002-09", "title.png", "pick.chaos99",
      { cover: "gallery/cut_lavabridge.jpeg" }),
    pick(`${UT}/T/tactical-ops-assault-on-terror`, "Tactical Ops: Assault on Terror", "Kamehan Studios",
      "2000-06-17", "title.png", "pick.tacticalOps", { cover: "gallery/dragon1.jpg" }),
    pick(`${UT}/I/infiltration`, "Infiltration", "Sentry Studios", "2003-12-03", "inf.png", "pick.infiltration",
      { cover: "gallery/Shot0092.JPG" }),
    pick(`${UT}/M/marathon-resurrection`, "Marathon Resurrection", "Team Unpfhorgiven", "2021-07-07", "title.jpg",
      "pick.marathon", { begins: "SPMR-Intro", cover: "gallery/revolution5.jpg" }),
    pick(`${UT}/R/rocket-arena-ut`, "Rocket Arena: UT", "Rocket Arena: UT Team", "2000-10", "title.png",
      "pick.rocketArena", { cover: "gallery/ra-akuma2-1.jpeg" }),
    pick(`${UT}/S/soccer-tournament`, "Soccer Tournament", "Kenneth \"Shrimp\" Watson", "2002-06", "title.png",
      "pick.soccer", { cover: "gallery/Shot00048.png" }),
    pick(`${UT}/A/airfightut`, "AirFightUT", "AirFightUT Team", "2002-03", "title.jpeg", "pick.airFight",
      { cover: "gallery/00AirFight_beta3pimp.jpeg" }),
    pick(`${UT}/J/jailbreak-iii`, "Jailbreak III", "Team Jailbreak", "2002-09-01", "title.png", "pick.jailbreak"),
    pick(`${UT}/U/unreal-fortress`, "Unreal Fortress", "Unreal Fortress Team", "2002-07", null, "pick.fortress",
      { from: "m/unreal-fortress.jpg" }),
    pick(`${UT}/T/tetris`, "Tetris!", "JbP", "2000-03-05", "title.png", "pick.tetris"),
  ],
  ut2003: [
    pick(`${UT3}/T/team-freeze-2003`, "Team Freeze 2003", "Gerard Ryan", "2003-01-07", "title.png", "pick.freeze",
      { cover: "gallery/tf1.jpg" }),
    pick(`${UT3}/M/marble-mania-2003`, "Marble Mania 2003", "Lost Marbles Team", "2003-10", "title.png",
      "pick.marbles", { begins: "MMS-Level01", cover: "gallery/mm3.jpg" }),
    pick(`${UT3}/C/chaosut2`, "ChaosUT2", "Chaotic Dreams", "2003-11-29", "title.png", "pick.chaos2003",
      { from: "m/ut2003-chaos-shot.jpg" }),
    pick(`${BONUS}/epic-bonus-pack`, "Epic Bonus Pack", "Epic Games", "2003-03-11", null, "pick.bonusEpic",
      { from: "m/ut2003-epic-pack-shot.jpg" }),
    pick(`${BONUS}/digital-extremes-bonus-pack`, "Digital Extremes Bonus Pack", "Digital Extremes", "2003-01-31", null,
      "pick.bonusDe", { begins: "DM-DE-Ironic", kind: "pack", from: "m/ut2003-de-pack-shot.jpg" }),
    pick("unreal-tournament-2003/mutators/T/ttm-2003-v30_5c4d3f2b.html", "TTM 2003 v3.0", "SchmaKK", "2003-05", null, "pick.ttm",
      { kind: "mutator", from: "m/ut2003-ttm-shot.jpg" }),
  ],
  ut2004: [
    pick(`${U4}/K/killing-floor`, "Killing Floor", "ShatterLine Productions", "2010-05", "title.png",
      "pick.killingFloor", { cover: "gallery/specimen-horde.jpg" }),
    pick(`${U4}/A/alien-swarm`, "Alien Swarm", "Alien Swarm Team", "2005-12-16", "title.png", "pick.alienSwarm",
      { cover: "gallery/AlienSwarmFaith1024.jpg" }),
    pick(`${U4}/D/deathball`, "DeathBall", "Team Vortex", "2007-09-23", "title.png", "pick.deathball",
      { cover: "gallery/1.jpg" }),
    pick(`${U4}/M/mars-wars`, "Mars Wars", "Mars Wars Team", "2009-12-24", "title.png", "pick.marsWars",
      { cover: "gallery/MWDustAction.jpg" }),
    pick(`${U4}/U/unwheel`, "UnWheel", "UnWheel Team", "2006-06", "title.png", "pick.unwheel",
      { cover: "gallery/00.jpg" }),
    pick(`${U4}/B/ballistic-weapons`, "Ballistic Weapons", "RuneStorm", "2011-03-14", "title.jpg", "pick.ballistic",
      { cover: "gallery/bw-2010-02.jpg" }),
    pick(`${U4}/C/chaosut2-evolution`, "ChaosUT2: Evolution", "Chaotic Dreams", "2007-10-09", "title.png",
      "pick.chaos2004", { cover: "gallery/shield4.jpg" }),
    pick(`${U4}/U/utxmp`, "UTXMP", "Free Monkey Interactive", "2007-05", "title.png", "pick.xmp",
      { cover: "gallery/ranger-and-raptor-at-the-artifacts.jpg" }),
    pick(`${U4}/U/unreal4ever-ut2004`, "Unreal4Ever UT2004", "Unreal4Ever Team", "2004-06-07", "title.png",
      "pick.u4e2004", { cover: "gallery/the-iam.jpg" }),
    pick(`${U4}/J/jailbreak-2004`, "Jailbreak 2004", "Team Jailbreak", "2013-07-07", "banner.png", "pick.jailbreak",
      { cover: "gallery/Babylontemple-hires.jpeg" }),
    pick(`${U4}/F/fraghouse-invasion`, "Fraghouse Invasion", "Fraghouse Invasion Team", "2007-09-22", "banner.jpg",
      "pick.fraghouse", { cover: "gallery/34754.jpg" }),
    pick(`${U4}/C/carball`, "Carball", "Carball Dev Team", "2006-06-14", "title.png", "pick.carball",
      { cover: "gallery/cb27734.jpg" }),
  ],
  // None yet: only what ran on a Mac out of Deck16 comes here.
  ut3: [],
  ut4: [],
};

/** The maps of a mod, the one it begins on first. */
export function mapsOf({ page, maps, begins: said }: Mod): string[] {
  const begins = Object.values(PICKS).flat().find(({ entry }) => entry.page === page)?.begins ?? said;
  return begins && maps.includes(begins) ? [begins, ...maps.filter((map) => map !== begins)] : [...maps];
}
