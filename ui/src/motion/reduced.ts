// SPDX-License-Identifier: GPL-3.0-only

/** Whether the user asked the system for less movement. Can change any time. */
const query = matchMedia("(prefers-reduced-motion: reduce)");

export const reducedMotion = (): boolean => query.matches;
