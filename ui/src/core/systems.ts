// SPDX-License-Identifier: GPL-3.0-only

// Which systems the interface speaks of.

import type { Os } from "./types.ts";

/** The systems of a list that are named here. Deck16 comes out for the Mac
 * first, and there it names no other system: what it can do elsewhere rests
 * until it comes out there too. Windows is next. Linux is not spoken of, except
 * on Linux itself. */
export function named<T extends string>(systems: readonly T[], here: Os): T[] {
  if (here === "macos") return systems.filter((os) => os === "macos");
  return here === "linux" ? [...systems] : systems.filter((os) => os !== "linux");
}
