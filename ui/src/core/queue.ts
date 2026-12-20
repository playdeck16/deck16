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

/** The line with one more game at its end. Whatever is set up `last`, a port
 *  that takes its time, lets all others go first. */
export function inLine(installs: Installs, game: string, last: (game: string) => boolean): Installs {
  const all = Object.entries(installs);
  let place = all.length;
  while (!last(game) && place > 0 && all[place - 1]![1].waiting && last(all[place - 1]![0])) place -= 1;
  return Object.fromEntries([...all.slice(0, place), [game, { waiting: true }], ...all.slice(place)]);
}

/** The game whose turn it is, if there is room for one more. */
export function nextInLine(installs: Installs): string | undefined {
  if (atWork(installs).length >= AT_ONCE) return undefined;
  return Object.keys(installs).find((game) => installs[game]!.waiting);
}

/** The line with one waiting game before all others that wait. */
export function toFront(installs: Installs, game: string): Installs {
  if (!installs[game]?.waiting) return installs;
  const all = Object.entries(installs).filter(([id]) => id !== game);
  return Object.fromEntries([
    ...all.filter(([, install]) => !install.waiting),
    [game, installs[game]],
    ...all.filter(([, install]) => install.waiting),
  ]);
}

/** Whether a waiting game could still go before another. */
export const canMoveUp = (installs: Installs, game: string): boolean => {
  const first = Object.keys(installs).find((id) => installs[id]!.waiting);
  return installs[game]?.waiting === true && first !== game;
};

/** What became of an installation that has ended. */
export interface Finished {
  game: string;
  ok: boolean;
  /** What to say about it: that it is there, or what went wrong. */
  text: string;
  /** The game's own setup is open and waits for the user. */
  setup?: boolean;
}

/** Where the whole line is, for one sign that says it all. */
export interface Line {
  /** The game at work that is furthest; none if all are waiting. */
  game: string | undefined;
  /** Its place in the line, counted from 1, and how long the line was. */
  place: number;
  count: number;
  /** How much of everything is done, out of 1000. */
  overall: number;
}

/** The state of the line. `finished` is how many have ended since it began. */
export function lineOf(installs: Installs, finished: number): Line {
  const part = (game: string) => installs[game]!.overall ?? 0;
  const games = Object.keys(installs);
  const count = finished + games.length;
  const done = finished * 1000 + games.reduce((sum, game) => sum + part(game), 0);
  return {
    game: atWork(installs).sort((a, b) => part(b) - part(a))[0],
    place: Math.min(finished + 1, count),
    count,
    overall: count === 0 ? 0 : Math.floor(done / count),
  };
}

/**
 * The room the chosen finds need together. What several of them need once,
 * a Wine or an emulator, counts once.
 */
export function roomFor(
  finds: readonly { needs: number; copies?: number; with?: { name: string; bytes: number } }[],
  copy = false,
): number {
  const once = new Map<string, number>();
  for (const { with: shared } of finds) if (shared) once.set(shared.name, shared.bytes);
  const own = finds.reduce((sum, find) => sum + find.needs + (copy ? find.copies ?? 0 : 0), 0);
  return own + [...once.values()].reduce((sum, bytes) => sum + bytes, 0);
}

export function without<T>(installs: Readonly<Record<string, T>>, game: string): Readonly<Record<string, T>> {
  return Object.fromEntries(Object.entries(installs).filter(([id]) => id !== game));
}
