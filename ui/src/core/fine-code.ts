// SPDX-License-Identifier: GPL-3.0-only

// The exact choices for a game as one short line of text, to hand on in a
// chat. It holds nothing about the computer or the player: no paths, no
// names, no keys. A line from somebody else is taken apart here with care,
// and the core holds every number to what makes sense.

import type { Fine, FineChoice } from "./commands.ts";

export interface SharedFine {
  game: string;
  mouse: Pick<Fine["mouse"], "turn" | "straight">;
  /** How loud it is or whether matches are recorded is nobody else's. */
  choice: Pick<FineChoice, "view" | "pace" | "slowLine">;
}

const START = "D16";
/** `D16-<game>-<mouse turn>-<angle>-<pictures>-<flags>`, 0 for "as in the game". */
const SHAPE = /^D16-([a-z0-9]{1,16})-(\d{1,3}(?:\.\d{1,2})?)-(\d{1,3})-([xsf])-([0-3])$/i;
const PACES = { x: null, s: "screen", f: "free" } as const;

export function writeFineCode({ game, mouse, choice }: SharedFine): string {
  const turn = mouse.turn ? String(Math.round(mouse.turn * 100) / 100) : "0";
  const pace = choice.pace === null ? "x" : choice.pace === "screen" ? "s" : "f";
  const flags = Number(mouse.straight) + 2 * Number(!choice.slowLine);
  return [START, game, turn, choice.view ?? 0, pace, flags].join("-");
}

export function readFineCode(text: string): SharedFine | null {
  const found = SHAPE.exec(text.trim());
  if (!found) return null;
  const [, game, turn, view, pace, flags] = found as unknown as [string, string, string, string, string, string];
  return {
    game: game.toLowerCase(),
    mouse: { turn: Number(turn) || null, straight: (Number(flags) & 1) === 1 },
    choice: {
      view: Number(view) || null,
      pace: PACES[pace.toLowerCase() as keyof typeof PACES],
      slowLine: (Number(flags) & 2) === 0,
    },
  };
}
