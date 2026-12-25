// SPDX-License-Identifier: GPL-3.0-only

/** Whether the user asked the system for less movement. Can change any time. */
const query = matchMedia("(prefers-reduced-motion: reduce)");

export const reducedMotion = (): boolean => query.matches;

/** Calls back when that changes, until `signal` ends it. */
export function onReducedMotion(listener: () => void, signal: AbortSignal): void {
  query.addEventListener("change", listener, { signal });
}
