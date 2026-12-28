// SPDX-License-Identifier: GPL-3.0-only

// Made-up servers for `npm run preview-browser`. Deliberately not a copy of
// the real list: its terms do not allow passing it on. The addresses are
// from the ranges reserved for examples.

import type { Answer, Entered, Facts, SavedServers, Server, ServerList, Visit } from "../src/core/types.ts";

const MODES: Record<string, [mode: string, maps: string[]][]> = {
  ut99: [
    ["DeathMatchPlus", ["DM-Deck16][", "DM-Morpheus", "DM-Turbine"]],
    ["CTFGame", ["CTF-Face", "CTF-Coret", "CTF-November"]],
    ["BunnyTrackGame", ["CTF-BT-Example"]],
    ["MonsterHunt", ["MH-Example"]],
    ["Assault", ["AS-Frigate", "AS-Mazon"]],
  ],
  ut2004: [
    ["xDeathMatch", ["DM-Rankin", "DM-Deck17"]],
    ["ONSOnslaughtGame", ["ONS-Torlan", "ONS-Dawn"]],
    ["xCTFGame", ["CTF-FaceClassic", "CTF-Citadel"]],
    ["Freon", ["DM-Rankin"]],
  ],
  ut3: [["UTDeathmatch", ["DM-Deck"]], ["UTOnslaughtGame_Content", ["WAR-Torlan"]]],
  unreal2: [["XMPGame", ["XMP-Garden", "XMP-Lowlands"]], ["ConquestGame", ["XMP-Archipelago"]]],
  unreal: [["Coop Game", ["Vortex2", "NyLeve"]], ["DeathMatch", ["DmDeck16"]]],
};
const NAMES = [
  "Example Arena", "*** [ Very long example name that does not fit into its column at all ] ***",
  "<b>Not bold</b> & <script>alert(1)</script>", "Instagib Example", "Vielspieler-Beispiel",
  "Serwer przykładowy", "100% Example", "Nobody's Server",
];

export function serverList(game: string): ServerList {
  const modes = MODES[game] ?? [];
  const now = Math.floor(Date.now() / 1000);
  const servers: Server[] = Array.from({ length: modes.length * 40 }, (_, i) => {
    const [mode, maps] = modes[i % modes.length]!;
    return {
      address: `${["192.0.2", "198.51.100", "203.0.113"][i % 3]}.${(i % 250) + 1}:7777`,
      name: `${NAMES[i % NAMES.length]} ${i + 1}`,
      map: maps[i % maps.length]!,
      ...(i % 5 === 0 && { map_title: "An example title" }),
      mode,
      country: ["DE", "US", "PL", "FR", "", "GB"][i % 6]!,
      players: i % 4 === 0 ? (i * 7) % 17 : 0,
      max_players: 16,
    };
  });
  return { game, servers, sources: ["333networks", "Qtracker", "OpnHeat"], fetched: now - 60, next: now + 420 };
}

function facts(server: Server, i: number): Facts {
  return {
    name: server.name,
    name_pieces:
      server.map.startsWith("ONS") || server.mode === "Freon"
        ? [{ text: "[EX] ", colour: "#1010ff" }, { text: server.name, colour: "#ffd040" }]
        : [{ text: server.name }],
    map: server.map, map_title: server.map_title ?? "", mode: server.mode,
    players: server.players, max_players: server.max_players,
    version: "469e", password: i % 9 === 4,
  };
}

const find = (game: string, address: string) => {
  const { servers } = serverList(game);
  const i = servers.findIndex((server) => server.address === address);
  // One that was typed in: it has a password, or says nothing at all.
  if (i < 0) {
    const server: Server = {
      address, name: address, map: "DM-Deck16][", mode: "DeathMatchPlus", country: "", players: 3, max_players: 8,
    };
    return [server, address.startsWith("192.168.") ? 4 : 5] as const;
  }
  return [servers[i]!, i] as const;
};

export function ping(game: string, address: string): Answer {
  const [server, i] = find(game, address);
  if (i % 11 === 5) return { address, ping: null };
  return { address, ping: 12 + ((i * 37) % 190), facts: facts(server, i) };
}

export function visit(game: string, address: string): Visit {
  const [server, i] = find(game, address);
  const teams = !/death/i.test(server.mode);
  if (i % 11 === 5) throw { code: "server-silent", message: "recorded silence" };
  return {
    address,
    ping: 12 + ((i * 37) % 190),
    facts: facts(server, i),
    players: Array.from({ length: server.players }, (_, n) => ({
      name: ["Xan", "Loque", "Player <i>x</i>", "Malcolm"][n % 4]! + (n + 1),
      score: (n * 13) % 40, ping: n % 5 === 4 ? 0 : 20 + n * 9, team: teams ? n % 2 : null,
      bot: n % 5 === 4,
    })),
    mutators: i % 2 ? [] : ["Instagib", "Low Gravity", "Example Mutator"],
    time_limit: 20, score_limit: i % 3 ? 30 : null,
  };
}

const saved: Record<string, SavedServers> = {};

export function savedServers(game: string): SavedServers {
  return (saved[game] ??= { favourites: [], recent: [], typed: [] });
}

export function setFavourite(game: string, address: string, favourite: boolean): SavedServers {
  const { favourites, recent, typed } = savedServers(game);
  const others = favourites.filter((server) => server.address !== address);
  const added = favourite ? [{ address, name: find(game, address)[0].name }] : [];
  return (saved[game] = { favourites: [...others, ...added], recent, typed });
}

export function joined(game: string, address: string): void {
  const { favourites, recent, typed } = savedServers(game);
  const { name } = find(game, address)[0];
  const others = recent.filter((server) => server.address !== address);
  saved[game] = { favourites, recent: [{ address, name }, ...others].slice(0, 8), typed };
}

export function enter(game: string, typed: string): Entered {
  const read = /^(?:\w+:\/\/)?([a-z0-9.-]+)(?::(\d+))?\/?$/i.exec(typed.trim());
  if (!read) throw { code: "server-address-wrong", message: "recorded address" };
  if (read[1]!.endsWith(".invalid")) throw { code: "server-not-found", message: "recorded name" };
  const address = `${read[1]!.toLowerCase()}:${read[2] ?? 7777}`;
  const now = savedServers(game);
  const others = now.typed.filter((server) => server.address !== address);
  const name = address.startsWith("192.168.") ? "At home" : address;
  saved[game] = { ...now, typed: [{ address, name, by_hand: true }, ...others].slice(0, 8) };
  return { address, saved: saved[game] };
}

export function forget(game: string, address: string): SavedServers {
  const now = savedServers(game);
  const others = (all: SavedServers["typed"]) => all.filter((server) => server.address !== address);
  return (saved[game] = { ...now, typed: others(now.typed), recent: others(now.recent) });
}
