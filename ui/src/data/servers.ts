// SPDX-License-Identifier: GPL-3.0-only

// Choosing and ordering servers, and what their game modes are called.
// Servers name a mode by its class in the game; mods add their own.

import type { Answer, Server } from "../core/types.ts";

/** A server with everything known about it so far. */
export interface Entry {
  server: Server;
  /** The last answer, if it was asked. A null ping means silence. */
  answer?: Answer;
  /** When it was asked, in milliseconds. */
  asked?: number;
  /** The people on it, without bots, as far as they were asked for. */
  people?: readonly string[];
  /** How many bots were on it then. */
  bots?: number;
  /** When they were asked for, in milliseconds. */
  peopleAsked?: number;
}

export type Show = "active" | "all" | "favourites";
export type Order = "players" | "ping" | "name" | "map" | "mode";

export interface Wishes {
  show: Show;
  search: string;
  /** A group from `modeOf`, or empty for all. */
  mode: string;
  /** Only servers with a free place. */
  free: boolean;
  /** Only servers without a password. Known once a server answered. */
  open: boolean;
  /** Only servers without bots. Known once they were asked who is there. */
  real: boolean;
  order: Order;
}

export const DEFAULT_WISHES: Wishes = {
  show: "active", search: "", mode: "", free: false, open: false, real: false, order: "players",
};

// The names the games themselves use. The first pattern that fits counts.
const MODES: [RegExp, string][] = [
  [/bunny/i, "BunnyTrack"],
  [/^ut_?onslaught|warfare/i, "Warfare"],
  [/onslaught|^ons/i, "Onslaught"],
  [/monster ?hunt|_hunt$/i, "Monster Hunt"],
  [/invasion/i, "Invasion"],
  [/jailbreak/i, "Jailbreak"],
  [/siege/i, "Siege"],
  [/^to\d/i, "Tactical Ops"],
  [/bombing/i, "Bombing Run"],
  [/assault|^asgame/i, "Assault"],
  [/dom(ination|$)|doubledom/i, "Domination"],
  [/arenamaster|freon|rocketarena/i, "Team Arena Master"],
  [/lastman/i, "Last Man Standing"],
  [/vehiclectf/i, "Vehicle CTF"],
  [/instagibctf/i, "Instagib CTF"],
  [/ctf|capture/i, "Capture the Flag"],
  [/coop/i, "Coop"],
  [/duel/i, "Duel"],
  [/^x?team|teamgame|teamdeath|tdm/i, "Team Deathmatch"],
  [/death ?match/i, "Deathmatch"],
  [/^conquestgame/i, "Conquest"],
  [/xmpgame$/i, "XMP"],
];

/** The common name of a game mode, or the server's own word for it. */
export function modeOf(mode: string): string {
  return MODES.find(([pattern]) => pattern.test(mode))?.[1] ?? mode;
}

/** All modes in a list with how many servers have them, the most first. */
export function modesOf(entries: Iterable<Entry>): [string, number][] {
  const counts = new Map<string, number>();
  for (const { server } of entries) {
    const mode = modeOf(server.mode);
    if (mode) counts.set(mode, (counts.get(mode) ?? 0) + 1);
  }
  return [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

// What the server said itself is newer than the list.
// Only the list knows what people called their match in a hub.
export const nameOf = ({ server, answer }: Entry) =>
  (server.hosted ? "" : answer?.facts?.name) || server.name;
export const mapOf = (entry: Entry) => entry.answer?.facts?.map || entry.server.map;
export const playersOf = (entry: Entry) => entry.answer?.facts?.players ?? entry.server.players;
export const placesOf = (entry: Entry) => entry.answer?.facts?.max_players ?? entry.server.max_players;
export const pingOf = (entry: Entry) => entry.answer?.ping ?? null;
export const isSilent = (entry: Entry) => entry.answer !== undefined && entry.answer.ping === null;

const COMPARE: Record<Order, (a: Entry, b: Entry) => number> = {
  players: (a, b) => playersOf(b) - playersOf(a),
  ping: (a, b) => (pingOf(a) ?? 1e6) - (pingOf(b) ?? 1e6),
  name: (a, b) => sortable(nameOf(a)).localeCompare(sortable(nameOf(b))),
  map: (a, b) => mapOf(a).localeCompare(mapOf(b)),
  // Grouped as the filter groups them, the games' own names within.
  mode: (a, b) =>
    modeOf(a.server.mode).localeCompare(modeOf(b.server.mode)) || a.server.mode.localeCompare(b.server.mode),
};

/** Server names like to start with "*** [" to be first in a list. */
const sortable = (name: string) => name.replace(/^[^\p{L}\p{N}]+/u, "") || name;

/** The servers that fit the wishes, in the wished order. */
export function choose(
  entries: Iterable<Entry>,
  wishes: Wishes,
  favourites: ReadonlySet<string>,
): Entry[] {
  const words = wishes.search.toLowerCase().split(/\s+/).filter(Boolean);
  const fits = (entry: Entry) => {
    const { server, answer } = entry;
    if (wishes.show === "active" && playersOf(entry) === 0) return false;
    if (wishes.show === "favourites" && !favourites.has(server.address)) return false;
    if (wishes.mode && modeOf(server.mode) !== wishes.mode) return false;
    if (wishes.free && playersOf(entry) >= placesOf(entry)) return false;
    if (wishes.real && playersOf(entry) > 0 && entry.bots !== 0) return false;
    if (wishes.open && answer?.facts?.password === true) return false;
    const text = [
      nameOf(entry), mapOf(entry), server.map_title, server.mode, modeOf(server.mode), server.address,
    ].join(" ").toLowerCase();
    return words.every((word) => text.includes(word)) || peopleFound(entry, wishes.search).length > 0;
  };
  const first = COMPARE[wishes.order];
  return [...entries]
    .filter(fits)
    .sort(
      (a, b) =>
        first(a, b) || COMPARE.players(a, b) || COMPARE.ping(a, b) || COMPARE.name(a, b) ||
        a.server.address.localeCompare(b.server.address),
    );
}

/**
 * Puts the matches of a hub right below it. The hub stands where the first of
 * them or itself would, and comes along if only its matches were chosen.
 */
export function underHubs(chosen: readonly Entry[], all: ReadonlyMap<string, Entry>): Entry[] {
  const groups = new Map<string, Entry[]>();
  for (const entry of chosen) {
    const { address, hosted } = entry.server;
    const hub = hosted && all.get(hosted.hub);
    const key = hub ? hosted.hub : address;
    const group = groups.get(key) ?? [hub ?? entry];
    if (hub) group.push(entry);
    groups.set(key, group);
  }
  return [...groups.values()].flat();
}

/** What the core calls the mode of a hub. */
export const HUB = "Hub";

export const isHub = ({ server }: Entry) => server.mode === HUB;

/**
 * Two kinds of place: servers that lead straight into play, and hubs, where
 * people meet first and choose a match. A match in a hub goes with its hub.
 */
export function byKind(shown: readonly Entry[], all: ReadonlyMap<string, Entry>): { direct: Entry[]; hubs: Entry[] } {
  const ofHub = (entry: Entry) => isHub(entry) || (entry.server.hosted !== undefined && all.has(entry.server.hosted.hub));
  return { direct: shown.filter((entry) => !ofHub(entry)), hubs: shown.filter(ofHub) };
}

/** From here on a search can mean a player. */
export const NAME_LENGTH = 3;

/** The people on a server whose name has the searched text in it. */
export function peopleFound({ people }: Entry, search: string): string[] {
  const text = search.trim().toLowerCase();
  if (text.length < NAME_LENGTH || !people) return [];
  return people.filter((name) => name.toLowerCase().includes(text));
}

/** Where friends are right now: their names with the server they are on. */
export function friendsOnline(
  entries: Iterable<Entry>,
  friends: readonly string[],
): { name: string; entry: Entry }[] {
  const wanted = new Set(friends);
  return [...entries].flatMap((entry) =>
    (entry.people ?? []).filter((name) => wanted.has(name)).map((name) => ({ name, entry })),
  );
}

/** Whether the games can be told a password with these signs. The core has the
 *  last word on it (`Password::fits` in play.rs). */
export const passwordFits = (password: string) => /^[!-~]{0,60}$/.test(password) && !/[?#/:\\"=-]/.test(password);

/** A colour from a server name, light enough to read on a dark ground. */
export function readable(colour: string): string {
  const parts = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(colour)?.slice(1);
  if (!parts) return "";
  const [red, green, blue] = parts.map((part) => parseInt(part, 16)) as [number, number, number];
  const light = (0.299 * red + 0.587 * green + 0.114 * blue) / 255;
  const white = light >= 0.5 ? 0 : (0.5 - light) / (1 - light);
  const mixed = [red, green, blue].map((part) => Math.round(part + (255 - part) * white));
  return `rgb(${mixed.join(" ")})`;
}

/** "DE" as a flag. Systems without flags show the two letters. */
export function flag(country: string): string {
  return /^[A-Z]{2}$/.test(country)
    ? String.fromCodePoint(...[...country].map((letter) => letter.charCodeAt(0) + 0x1f1a5))
    : "";
}
