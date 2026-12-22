// SPDX-License-Identifier: GPL-3.0-only

// Which systems the interface speaks of.

import type { Os } from "./types.ts";

/** The systems of a list that are named here. Deck16 comes out for the Mac
 * first, and there it names no other system: what it can do elsewhere rests
 * until it comes out there too. Elsewhere the list stays whole. */
export function named<T extends string>(systems: readonly T[], here: Os): T[] {
  return here === "macos" ? systems.filter((os) => os === "macos") : [...systems];
}
