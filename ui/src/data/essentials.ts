// SPDX-License-Identifier: GPL-3.0-only

// What nearly everybody who plays a game has on top of it: the free packs of
// its makers that the installers do not bring, the packs the community made
// together, and what most servers run. What a game has already is not here,
// nor what a server hands out by itself when somebody joins.

import type { Mod, ModEntry, ModKind } from "../core/types.ts";
import type { TextKey } from "../i18n/index.ts";
import type { ModGame } from "./mods.ts";
import { PICKS } from "./picks.ts";

export interface Essential {
  entry: ModEntry;
  text: TextKey;
  /** Bytes to load. */
  size: number;
  /** Large and only for those who want more: not ticked. */
  extra?: boolean;
}

const MB = 1024 * 1024;

const one = (
  page: string, name: string, kind: ModKind, author: string, date: string, size: number, text: TextKey,
  { picture, extra }: { picture?: string; extra?: boolean } = {},
): Essential => ({
  entry: { page, name, kind, author, date, description: "", ...(picture && { picture }) },
  text,
  size,
  ...(extra && { extra }),
});

const PACKS = "patches-updates/bonus-packs";
const cbp3 = (volume: number, sum: string, date: string, megabytes: number, shot?: number) =>
  one(`unreal-tournament-3/mappacks/mixed/C/community-bonus-pack-3-volume-${volume}_${sum}.html`,
    `Community Bonus Pack 3, Vol. ${volume}`, "pack", "", date, megabytes * MB, "essential.cbp3", {
      ...(shot && {
        picture: `i/Unreal%20Tournament%203/MapPacks/C/${sum[0]}/${sum[1]}/${sum.slice(2)}/community-bonus-pack-3-volume-${volume}_shot_${sum}_${shot}.png`,
      }),
      extra: volume > 1,
    });
const cbp2 = (volume: number, sum: string, megabytes: number, shot: number) =>
  one(`unreal-tournament-2004/mappacks/mixed/C/cbp2-community-bonus-pack-2-volume-${volume}_${sum}.html`,
    `Community Bonus Pack 2, Vol. ${volume}`, "pack", "", "2004-05", megabytes * MB, "essential.cbp2", {
      picture: `i/Unreal%20Tournament%202004/MapPacks/C/${sum[0]}/${sum[1]}/${sum.slice(2)}/cbp2-community-bonus-pack-2-volume-${volume}_shot_${sum}_${shot}.png`,
    });

export const ESSENTIALS: Record<ModGame, readonly Essential[]> = {
  unreal: [],
  ut99: [
    one(`unreal-tournament/${PACKS}/bonus-pack-4/index.html`, "Bonus Pack 4", "pack", "Epic Games", "2000-12-22", 14_017_081,
      "essential.bonus4", { picture: "m/ut99-bonus-pack-4-shot.jpg" }),
    one("unreal-tournament/gametypes/M/monster-hunt/index.html", "Monster Hunt", "gametype", "Kenneth \"Shrimp\" Watson",
      "07-2022", 6_373_257, "pick.monsterHunt", { picture: "s/unreal-tournament/gametypes/M/monster-hunt/title.png" }),
  ],
  ut2003: [
    one(`unreal-tournament-2003/${PACKS}/epic-bonus-pack/index.html`, "Epic Bonus Pack", "gametype", "Epic Games",
      "2003-03-11", 156_119_550, "pick.bonusEpic", { picture: "m/ut2003-epic-pack-shot.jpg" }),
    one(`unreal-tournament-2003/${PACKS}/digital-extremes-bonus-pack/index.html`, "Digital Extremes Bonus Pack", "pack",
      "Digital Extremes", "2003-01-31", 76_915_910, "pick.bonusDe", { picture: "m/ut2003-de-pack-shot.jpg" }),
    one("unreal-tournament-2003/mappacks/mixed/C/community-bonus-pack-2003_7c1f1ae2.html", "Community Bonus Pack 2003", "pack",
      "", "2003-10", 142.3 * MB, "essential.cbp2003",
      { picture: "i/Unreal%20Tournament%202003/MapPacks/C/7/c/1f1ae2/community-bonus-pack-2003_shot_7c1f1ae2_19.png" }),
  ],
  ut2004: [
    one(`unreal-tournament-2004/${PACKS}/xp-bonus-maps/index.html`, "Onslaught Bonus Maps", "pack", "Epic Games", "2004-04-03",
      11_018_471, "essential.onslaught", { picture: "m/ut2004-onslaught-bonus-shot.jpg" }),
    one("unreal-tournament-2004/mutators/U/utcompv17a-116_641c30db.html", "UTComp 1.7a", "mutator", "", "2007-03", 0.35 * MB,
      "essential.utcomp"),
    one("unreal-tournament-2004/gametypes/T/team-arenamaster/index.html", "Team ArenaMaster", "gametype", "3SPN", "2006-10-29",
      571_307, "essential.tam", { picture: "m/ut2004-arenamaster-shot.jpg" }),
    one("unreal-tournament-2004/mappacks/mixed/C/cbp-community-bonus-pack-1-zip_1881706f.html", "Community Bonus Pack 1", "pack",
      "", "2004-10", 137.5 * MB, "essential.cbp1",
      { picture: "i/Unreal%20Tournament%202004/MapPacks/C/1/8/81706f/cbp-community-bonus-pack-1-zip_shot_1881706f_20.png" }),
    cbp2(1, "719095f0", 194.3, 22),
    cbp2(2, "dc6a08b5", 191.2, 21),
  ],
  ut3: [
    one(`unreal-tournament-3/${PACKS}/titan-pack/index.html`, "Titan Pack", "pack", "Epic Games", "2009-03-19", 960_600_988,
      "essential.titan", { picture: "m/ut3-titan-pack-shot.jpg" }),
    cbp3(1, "fb16542e", "2008-06", 311.4, 6),
    cbp3(2, "b23cc320", "2008-10", 480.1, 6),
    cbp3(3, "d2fe0e56", "2009-05", 525.3, 9),
    cbp3(4, "75114b97", "2009-10", 581.9),
  ],
  // These are programs: the core knows both and holds them to a signed sum.
  ut4: [
    one("gh/netcodeplus", "NetcodePlus", "mutator", "jmortley", "2026", 37_283_013, "essential.netcodePlus"),
    one("gh/ulticross", "UltiCross", "mutator", "aldehir", "2021", 1_423_166, "essential.ultiCross"),
  ],
};

/** The picture of a mod that is there: the large one it is recommended with,
 *  before the small one of its page, which is often only its name. */
export function pictureOf({ page, picture }: ModEntry): string | undefined {
  const picked = Object.values(PICKS).flat().find(({ entry }) => entry.page === page);
  const basic = Object.values(ESSENTIALS).flat().find(({ entry }) => entry.page === page);
  return picked?.cover ?? basic?.entry.picture ?? picture;
}

/** Whether a mod is one Deck16 recommends because it ran, without the
 *  programs that are left out. */
export const ranWell = ({ page }: ModEntry): boolean =>
  Object.values(PICKS).flat().some(({ entry, ways }) => entry.page === page && ways.macos === "tested");

/** Packages a mod names but runs without. */
const NOT_MISSED = ["ttm2003_healthtex"];
export const missedBy = ({ needs }: Pick<Mod, "needs">): string[] => needs.filter((name) => !NOT_MISSED.includes(name.toLowerCase()));
