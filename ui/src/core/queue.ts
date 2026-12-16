// SPDX-License-Identifier: GPL-3.0-only

// Which installation begins when. Two load at once; the others wait in the
// order they were asked for.

import type { InstallProgress } from "./types.ts";

export const AT_ONCE = 2;

export interface Install extends Partial<InstallProgress> {
  /** In line; nothing is loaded yet. */
  waiting?: boolean;
  stopping?: boolean;
}

/** Every installation by game, first come, first served. */
export type Installs = Readonly<Record<string, Install>>;

/** The games being installed right now. */
export const atWork = (installs: Installs): string[] =>
  Object.keys(installs).filter((game) => !installs[game]!.waiting);

/** The game whose turn it is, if there is room for one more. */
export function nextInLine(installs: Installs): string | undefined {
  if (atWork(installs).length >= AT_ONCE) return undefined;
  return Object.keys(installs).find((game) => installs[game]!.waiting);
}

export function without(installs: Installs, game: string): Installs {
  return Object.fromEntries(Object.entries(installs).filter(([id]) => id !== game));
}
