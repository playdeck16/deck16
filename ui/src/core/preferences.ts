// SPDX-License-Identifier: GPL-3.0-only

// The settings as the interface uses them, read from what the core stored.
// Anything unexpected in the file falls back to the default.

import type { Settings, Start } from "./types.ts";

export type Effects = "full" | "light";
export type StartScreen = "carousel" | "last";

export interface Preferences {
  /** A language tag, or null to follow the system. */
  language: string | null;
  effects: Effects;
  startScreen: StartScreen;
  lastGame: string | null;
  /** The chosen box edition per game. */
  boxes: Record<string, string>;
}

const BOX = "box.";

export function readPreferences(settings: Settings, os: Start["build"]["os"]): Preferences {
  const stored = settings.interface;
  const boxes: Record<string, string> = {};
  for (const [name, value] of Object.entries(stored)) {
    if (name.startsWith(BOX) && typeof value === "string") boxes[name.slice(BOX.length)] = value;
  }
  // Blurred glass costs the most exactly where graphics drivers are the
  // least predictable, so Linux starts without it.
  const effects = os === "linux" ? "light" : "full";
  return {
    language: settings.language,
    effects: stored["effects"] === "full" || stored["effects"] === "light" ? stored["effects"] : effects,
    startScreen: stored["start-screen"] === "last" ? "last" : "carousel",
    lastGame: typeof stored["last-game"] === "string" ? stored["last-game"] : null,
    boxes,
  };
}

export const SETTING = {
  language: "language",
  effects: "interface.effects",
  startScreen: "interface.start-screen",
  lastGame: "interface.last-game",
  box: (game: string) => `interface.${BOX}${game}`,
} as const;
