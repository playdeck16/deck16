// SPDX-License-Identifier: GPL-3.0-only

// The mods Deck16 recommends, the best first. Every one of them has been
// started on a Mac out of Deck16's library before it came onto this list.
// Pages, names and authors are those of the Unreal Archive.

import type { Mod, ModEntry } from "../core/types.ts";
import type { TextKey } from "../i18n/index.ts";
import type { ModGame } from "./mods.ts";

export interface Pick {
  entry: ModEntry;
  text: TextKey;
  /** The map it begins on, where that is not the first of them. */
  begins?: string;
}

const pick = (
  page: string, name: string, author: string, date: string, picture: string | null, text: TextKey,
  begins?: string,
): Pick => ({
  entry: {
    page: `${page}/index.html`, name, kind: "gametype", author, date, description: "",
    ...(picture && { picture: `s/${page}/${picture}` }),
  },
  text,
  ...(begins && { begins }),
});

export const PICKS: Record<ModGame, readonly Pick[]> = {
  unreal: [
    pick("unreal/gametypes/U/unreal4ever", "Unreal4Ever", "Unreal4Ever Team",
      "1999-09-01", "title.png", "pick.u4e"),
    pick("unreal/gametypes/R/realctf", "RealCTF", "RealCTF Team",
      "1999-09", "title.png", "pick.realCtf"),
    pick("unreal/gametypes/S/snipers-paradise-monster-hunt", "Sniper's Paradise Monster Hunt", "Sniper's Paradise",
      "2008-09", "banner.jpg", "pick.spHunt"),
    pick("unreal/gametypes/C/crystal-castles", "Crystal Castles", "Crystal Castles Team",
      "2005-03-24", "title.png", "pick.crystal"),
  ],
  ut99: [
    pick("unreal-tournament/gametypes/O/operation-na-pali", "Operation Na Pali", "Team Vortex",
      "2002-06-30", "title.png", "pick.naPali"),
    pick("unreal-tournament/gametypes/M/monster-hunt", "Monster Hunt", "Kenneth \"Shrimp\" Watson",
      "07-2022", "title.png", "pick.monsterHunt"),
    pick("unreal-tournament/gametypes/C/chaosut", "ChaosUT", "Chaotic Dreams",
      "2002-09", "title.png", "pick.chaos99"),
    pick("unreal-tournament/gametypes/M/marathon-resurrection", "Marathon Resurrection", "Team Unpfhorgiven",
      "2021-07-07", "title.jpg", "pick.marathon", "SPMR-Intro"),
    pick("unreal-tournament/gametypes/R/rocket-arena-ut", "Rocket Arena: UT", "Rocket Arena: UT Team",
      "2000-10", "title.png", "pick.rocketArena"),
    pick("unreal-tournament/gametypes/J/jailbreak-iii", "Jailbreak III", "Team Jailbreak",
      "2002-09-01", "title.png", "pick.jailbreak"),
    pick("unreal-tournament/gametypes/A/airfightut", "AirFightUT", "AirFightUT Team",
      "2002-03", "title.jpeg", "pick.airFight"),
    pick("unreal-tournament/gametypes/T/tetris", "Tetris!", "JbP",
      "2000-03-05", "title.png", "pick.tetris"),
  ],
  ut2003: [],
  ut2004: [
    pick("unreal-tournament-2004/gametypes/K/killing-floor", "Killing Floor", "ShatterLine Productions",
      "2010-05", "title.png", "pick.killingFloor"),
    pick("unreal-tournament-2004/gametypes/A/alien-swarm", "Alien Swarm", "Alien Swarm Team",
      "2005-12-16", "title.png", "pick.alienSwarm"),
    pick("unreal-tournament-2004/gametypes/C/carball", "Carball", "Carball Dev Team",
      "2006-06-14", "title.png", "pick.carball"),
    pick("unreal-tournament-2004/gametypes/U/unwheel", "UnWheel", "UnWheel Team",
      "2006-06", "title.png", "pick.unwheel"),
    pick("unreal-tournament-2004/gametypes/D/deathball", "DeathBall", "Team Vortex",
      "2007-09-23", "title.png", "pick.deathball"),
    pick("unreal-tournament-2004/gametypes/J/jailbreak-2004", "Jailbreak 2004", "Team Jailbreak",
      "2013-07-07", "banner.png", "pick.jailbreak"),
    pick("unreal-tournament-2004/gametypes/F/fraghouse-invasion", "Fraghouse Invasion", "Fraghouse Invasion Team",
      "2007-09-22", "banner.jpg", "pick.fraghouse"),
    pick("unreal-tournament-2004/gametypes/C/chaosut2-evolution", "ChaosUT2: Evolution", "Chaotic Dreams",
      "2007-10-09", "title.png", "pick.chaos2004"),
    pick("unreal-tournament-2004/gametypes/U/utxmp", "UTXMP", "Free Monkey Interactive",
      "2007-05", "title.png", "pick.xmp"),
    pick("unreal-tournament-2004/gametypes/B/ballistic-weapons", "Ballistic Weapons", "RuneStorm",
      "2011-03-14", "title.jpg", "pick.ballistic"),
  ],
};

/** The maps of a mod, the one it begins on first. */
export function mapsOf({ page, maps }: Mod): string[] {
  const begins = Object.values(PICKS).flat().find(({ entry }) => entry.page === page)?.begins;
  return begins && maps.includes(begins) ? [begins, ...maps.filter((map) => map !== begins)] : [...maps];
}
