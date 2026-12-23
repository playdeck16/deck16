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
  /** Whether Deck16 asks its own page once a day for newer versions. */
  dailyVersions: boolean;
  lastGame: string | null;
  /** The chosen box edition per game. */
  boxes: Record<string, string>;
  /** How each game opens, where it differs from `screen`. */
  gameScreens: Record<string, Screen>;
  /** The games that may read mouse and keyboard past the system. */
  rawInput: Record<string, boolean>;
  /** The games that may open the microphone for their voice chat. */
  voiceChat: Record<string, boolean>;
  /** Players the user wants to find again, by name. */
  friends: readonly string[];
  /** The games that were in line when Deck16 was closed. */
  interrupted: readonly string[];
}

const names = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((name): name is string => typeof name === "string") : [];

const BOX = "box.";
const SCREEN = "screen.";
const RAW = "raw-input.";
const VOICE = "voice-chat.";

/** Every stored value whose name begins with `prefix`, by the rest of it. */
function byGame<T>(stored: Record<string, unknown>, prefix: string, take: (value: unknown) => T | undefined) {
  const found: Record<string, T> = {};
  for (const [name, value] of Object.entries(stored)) {
    const wanted = name.startsWith(prefix) ? take(value) : undefined;
    if (wanted !== undefined) found[name.slice(prefix.length)] = wanted;
  }
  return found;
}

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
    dailyVersions: settings.daily_versions !== false,
    lastGame: typeof stored["last-game"] === "string" ? stored["last-game"] : null,
    boxes,
    gameScreens: byGame(stored, SCREEN, (value) =>
      value === "fullscreen" || value === "window" ? (value as Screen) : undefined),
    rawInput: byGame(stored, RAW, (value) => (value === true || value === "true" ? true : undefined)),
    voiceChat: byGame(stored, VOICE, (value) => (value === true || value === "true" ? true : undefined)),
    friends: names(stored["friends"]),
    interrupted: names(stored["line"]),
  };
}

export const SETTING = {
  language: "language",
  screen: "screen",
  effects: "interface.effects",
  startScreen: "interface.start-screen",
  dailyVersions: "daily-versions",
  lastGame: "interface.last-game",
  firstStart: "interface.first-start",
  /** How often the way out of a game has been told. */
  wayOut: "interface.way-out",
  hint: (game: string) => `interface.hint-${game}`,
  friends: "interface.friends",
  line: "interface.line",
  box: (game: string) => `interface.${BOX}${game}`,
  gameScreen: (game: string) => `interface.${SCREEN}${game}`,
  rawInput: (game: string) => `interface.${RAW}${game}`,
  voiceChat: (game: string) => `interface.${VOICE}${game}`,
} as const;
