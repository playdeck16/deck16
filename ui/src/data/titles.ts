// SPDX-License-Identifier: GPL-3.0-only

// One game, however many systems it came out for. The start shows one box
// per game; the versions for the single systems are found on its page.

import { COMING, COMING_GAMES } from "./coming.ts";
import type { Game } from "./games.ts";

/**
 * The versions of each game, the one that runs best first: that one stands
 * for the game wherever there is only room for one box. The games are in the
 * order they came out.
 */
const VERSIONS: readonly (readonly string[])[] = [
  ["unreal"],
  ["ut99", "ps2", "dc"],
  ["uc"],
  ["ut2003"],
  ["unreal2", "u2x"],
  ["ut2004"],
  ["uc2"],
  ["ut3", "ut3x360", "ut3ps3"],
  ["ut4"],
];

export interface Title {
  /** The id of the version that stands for it. */
  id: string;
  name: string;
  versions: readonly [Game, ...Game[]];
}

/** The system a version is for. These names are the same everywhere. */
export const systemOf = (game: Game): string => COMING[game.id]?.platform ?? "PC";

/** A port made from the user's own disc. Setting one up takes long. */
export const isPort = (game: string): boolean =>
  Object.values(COMING[game]?.ways ?? {}).some(({ how }) => how === "coming.port");

/** The known games with their versions, then whatever else the catalog has. */
export function listTitles(catalog: readonly Game[]): Title[] {
  const all = new Map([...catalog, ...COMING_GAMES].map((game) => [game.id, game]));
  const title = (versions: Game[]): Title[] => {
    const [first, ...rest] = versions;
    return first ? [{ id: first.id, name: first.name, versions: [first, ...rest] }] : [];
  };
  const grouped = new Set(VERSIONS.flat());
  return [
    ...VERSIONS.flatMap((ids) => title(ids.flatMap((id) => all.get(id) ?? []))),
    ...catalog.filter((game) => !grouped.has(game.id)).flatMap((game) => title([game])),
  ];
}
