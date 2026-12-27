// SPDX-License-Identifier: GPL-3.0-only

// Which systems the interface speaks of.

import type { Os } from "./types.ts";

/** The systems of a list that are named here: on a Mac and on Windows only the
 * one it runs on. What Deck16 can do elsewhere is of no use to its user, and
 * it is not out everywhere. Linux names them all. */
export function named<T extends string>(systems: readonly T[], here: Os): T[] {
  return here === "macos" || here === "windows" ? systems.filter((os) => os === here) : [...systems];
}
