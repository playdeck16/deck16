// SPDX-License-Identifier: GPL-3.0-only

// When nothing has to move: nobody looks at the window, or a game needs the
// computer. What moves by itself stands still then, and goes on from where
// it stood.

let now = false;
const listeners = new Set<(resting: boolean) => void>();

export const atRest = (): boolean => now;

export function setRest(resting: boolean): void {
  if (resting === now) return;
  now = resting;
  for (const listener of [...listeners]) listener(now);
}

/** Returns the function that ends it. */
export function onRest(listener: (resting: boolean) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
