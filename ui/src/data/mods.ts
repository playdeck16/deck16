// SPDX-License-Identifier: GPL-3.0-only

// What the page of mods knows by itself: for which games there are any, what
// the kinds are called, and the ones Deck16 recommends. All others come from
// the Unreal Archive and UT Custom Content when somebody looks for them.

import type { Mod, ModEntry, ModKind, ModProgress, Server } from "../core/types.ts";
import type { TextKey } from "../i18n/index.ts";
import type { Title } from "./titles.ts";

/** The games the core can put mods into, see crates/core/src/mods. */
export const MOD_GAMES = ["unreal", "ut99", "ut2003", "ut2004", "ut3", "ut4"] as const;
export type ModGame = (typeof MOD_GAMES)[number];

export const modGameOf = (title: Title): ModGame | null =>
  MOD_GAMES.find((id) => title.versions.some((game) => game.id === id)) ?? null;

export const KINDS: Record<ModKind, { one: TextKey; many: TextKey }> = {
  map: { one: "mods.map", many: "mods.maps" },
  pack: { one: "mods.pack", many: "mods.packs" },
  gametype: { one: "mods.gametype", many: "mods.gametypes" },
  mutator: { one: "mods.mutator", many: "mods.mutators" },
  skin: { one: "mods.skin", many: "mods.skins" },
  model: { one: "mods.model", many: "mods.models" },
  voice: { one: "mods.voice", many: "mods.voices" },
};

/** What the way to the page of a mod is called. */
export const siteOf = (page: string): TextKey =>
  page.startsWith("gb/") ? "mods.atGameBanana" : page.startsWith("md/") ? "mods.atModdb" : page.startsWith("cc/") ? "mods.atUtcc" : page.startsWith("gh/") ? "mods.atMakers" : "mods.atArchive";

/** `2002-09-01` and `09-2002` are both found in the archive. */
export const yearOf = ({ date }: ModEntry): string => /(?:19|20)\d\d/.exec(date)?.[0] ?? "";

// ------------------------------------------------------------ the library

const FOLDERS: [RegExp, TextKey][] = [
  [/(^|\/)(Custom)?Maps(\/|$)/i, "mods.inMaps"],
  [/(^|\/)Music(\/|$)/i, "mods.inMusic"],
  [/(^|\/)Textures(\/|$)/i, "mods.inTextures"],
  [/(^|\/)(Sounds|Speech)(\/|$)/i, "mods.inSounds"],
  [/(^|\/)(StaticMeshes|Animations|Meshes|KarmaData)(\/|$)/i, "mods.inModels"],
  [/(^|\/)(System|Script)(\/|$)/i, "mods.inCode"],
  // The later games: one package can hold all of that.
  [/^(Published\/CookedPC|DownloadedPaks)(\/(?!Localization)|$)/i, "mods.inPackages"],
];

/** How many files of which sort a mod brings, the most telling first. */
export function contentsOf(mod: Pick<Mod, "folders">): [TextKey, number][] {
  const counts = new Map<TextKey, number>();
  for (const [folder, count] of Object.entries(mod.folders)) {
    const sort = FOLDERS.find(([pattern]) => pattern.test(folder));
    if (sort) counts.set(sort[1], (counts.get(sort[1]) ?? 0) + count);
  }
  return FOLDERS.flatMap(([, key]) => (counts.has(key) ? [[key, counts.get(key)!]] : []));
}

/** The mod to name when a start lacks these packages: the one that is started
 *  or brings the map, if it needs them itself, or else another that does, such
 *  as one with a mutator of the match. A game of its own has no part in the
 *  start of anything else. */
export function lackingMod<M extends Pick<Mod, "id" | "maps" | "needs" | "own_start">>(
  on: readonly M[], missing: readonly string[], { own, map }: { own?: string; map?: { map: string } },
): M | undefined {
  const started = on.find(({ id, maps }) => id === own || (map && maps.includes(map.map)));
  const needing = on.filter((mod) => mod.needs.some((need) => missing.includes(need)));
  if (started && needing.includes(started)) return started;
  return needing.find((mod) => !mod.own_start) ?? started;
}

/** The missing packages in words. Those of UT4 are whole paths, and there
 *  can be hundreds: the last part of each says enough, and so do a few. */
export function partNames(missing: readonly string[], most = 8): string {
  const names = [...new Set(missing.map((name) => name.slice(name.lastIndexOf("/") + 1)))];
  const more = names.length - most;
  return names.slice(0, most).join(", ") + (more > 0 ? ` (+${more})` : "");
}

/** The missing packages no mod brings, and those the user did not want. */
export function nobodyBrings(
  missing: readonly string[], from: readonly { sha1: string; packages: string[] }[], fine: ReadonlySet<string>,
): string[] {
  const covered = from.filter(({ sha1 }) => fine.has(sha1)).flatMap(({ packages }) => packages);
  const small = new Set(covered.map((name) => name.toLowerCase()));
  return missing.filter((name) => !small.has(name.toLowerCase()));
}

/** How far it is, out of 100; null while that cannot be told. */
export function percentOf({ step, done, total }: ModProgress): number | null {
  if (total <= 0 || (step !== "load" && step !== "unpack")) return null;
  return Math.min(99, Math.floor((done / total) * 100));
}

// ---------------------------------------------------------- what is played

/** The maps with the most people on them, and on how many servers. */
export function playedMaps(servers: readonly Server[], most: number): { map: string; servers: number }[] {
  const maps = new Map<string, { map: string; servers: number; players: number }>();
  for (const { map, players } of servers) {
    // Some servers write the ending along.
    const name = map.replace(/\.(unr|ut2|ut3)$/i, "");
    if (players === 0 || name.length < 3) continue;
    const before = maps.get(name.toLowerCase()) ?? { map: name, servers: 0, players: 0 };
    before.servers += 1;
    before.players += players;
    maps.set(name.toLowerCase(), before);
  }
  return [...maps.values()]
    .sort((a, b) => b.players - a.players || a.map.localeCompare(b.map))
    .slice(0, most)
    .map(({ map, servers }) => ({ map, servers }));
}
