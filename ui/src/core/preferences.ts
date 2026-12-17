// SPDX-License-Identifier: GPL-3.0-only

// The settings as the interface uses them, read from what the core stored.
// Anything unexpected in the file falls back to the default.

import type { Screen, Settings, Start } from "./types.ts";

export type Effects = "full" | "light";
export type StartScreen = "carousel" | "last";

export interface Preferences {
  /** A language tag, or null to follow the system. */
  language: string | null;
  effects: Effects;
  /** How games open, or null to ask each time. */
  screen: Screen | null;
  startScreen: StartScreen;
  lastGame: string | null;
  /** The chosen box edition per game. */
  boxes: Record<string, string>;
  /** Players the user wants to find again, by name. */
  friends: readonly string[];
  /** The games that were in line when Deck16 was closed. */
  interrupted: readonly string[];
}

const names = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((name): name is string => typeof name === "string") : [];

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
    screen: settings.screen ?? null,
    startScreen: stored["start-screen"] === "last" ? "last" : "carousel",
    lastGame: typeof stored["last-game"] === "string" ? stored["last-game"] : null,
    boxes,
    friends: names(stored["friends"]),
    interrupted: names(stored["line"]),
  };
}

export const SETTING = {
  language: "language",
  screen: "screen",
  effects: "interface.effects",
  startScreen: "interface.start-screen",
  lastGame: "interface.last-game",
  friends: "interface.friends",
  line: "interface.line",
  box: (game: string) => `interface.${BOX}${game}`,
} as const;
