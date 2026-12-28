// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import type { Answer, Facts, Server } from "../src/core/types.ts";
import {
  choose, DEFAULT_WISHES, type Entry, flag, friendsOnline, modeOf, modesOf, passwordFits, readable, underHubs,
} from "../src/data/servers.ts";

const server = (address: string, changes: Partial<Server> = {}): Server => ({
  address, name: address, map: "DM-Deck16][", mode: "DeathMatchPlus", country: "DE",
  players: 0, max_players: 16, ...changes,
});
const answer = (address: string, ping: number | null, facts: Partial<Facts> = {}): Answer => ({
  address, ping,
  ...(ping !== null && {
    facts: {
      name: "", name_pieces: [], map: "", map_title: "", mode: "", players: null,
      max_players: null, version: null, password: null, ...facts,
    },
  }),
});
const names = (entries: Entry[]) => entries.map((entry) => entry.server.address).join(" ");
const none: ReadonlySet<string> = new Set();

const LIST: Entry[] = [
  { server: server("a", { players: 4 }), answer: answer("a", 90) },
  { server: server("b", { players: 16, mode: "CTFGame", map: "CTF-Face" }), answer: answer("b", 30) },
  { server: server("c", { name: "*** Quiet place" }), answer: answer("c", null) },
  { server: server("d", { players: 4 }), answer: answer("d", 20, { password: true }) },
  // The list says empty, the server itself knows better.
  { server: server("e"), answer: answer("e", 200, { players: 2, name: "Newer name" }) },
];

test("servers with people come first, the near ones before the far", () => {
  assert.equal(names(choose(LIST, DEFAULT_WISHES, none)), "b d a e");
  assert.equal(names(choose(LIST, { ...DEFAULT_WISHES, show: "all" }, none)), "b d a e c");
  assert.equal(names(choose(LIST, { ...DEFAULT_WISHES, order: "ping" }, none)), "d b a e");
});

test("matches stand below their hub, which comes along for them", () => {
  const hosted = { hub: "h", state: "running" as const, score: "", netcode_plus: false };
  const list: Entry[] = [
    { server: server("a", { players: 5 }) },
    { server: server("h") },
    { server: server("m", { players: 8, hosted }) },
    { server: server("n", { players: 2, hosted }) },
    { server: server("o", { players: 1, hosted: { ...hosted, hub: "gone" } }) },
  ];
  const all = new Map(list.map((entry) => [entry.server.address, entry]));
  assert.equal(names(underHubs(choose(list, DEFAULT_WISHES, none), all)), "h m n a o");
  const everything = choose(list, { ...DEFAULT_WISHES, show: "all" }, none);
  assert.equal(names(underHubs(everything, all)), "h m n a o");
});

test("filters and search work together", () => {
  const all = { ...DEFAULT_WISHES, show: "all" as const };
  assert.equal(names(choose(LIST, { ...all, free: true }, none)), "d a e c");
  assert.equal(names(choose(LIST, { ...all, open: true }, none)), "b a e c");
  assert.equal(names(choose(LIST, { ...all, mode: "Capture the Flag" }, none)), "b");
  assert.equal(names(choose(LIST, { ...all, search: "  FACE ctf " }, none)), "b");
  assert.equal(names(choose(LIST, { ...all, search: "newer" }, none)), "e");
  assert.equal(names(choose(LIST, { ...all, search: "(" }, none)), "");
  assert.equal(names(choose(LIST, { ...all, show: "favourites" }, new Set(["c"]))), "c");
});

test("modes have the names players know", () => {
  const known: [string, string][] = [
    ["DeathMatchPlus", "Deathmatch"], ["xDeathMatch", "Deathmatch"], ["DeathMatch", "Deathmatch"],
    ["TeamGamePlus", "Team Deathmatch"], ["xTeamGame", "Team Deathmatch"], ["NewTDM", "Team Deathmatch"],
    ["CTFGame", "Capture the Flag"], ["xCTFGame", "Capture the Flag"], ["InstagibCTF", "Instagib CTF"],
    ["xVehicleCTFGame", "Vehicle CTF"], ["BunnyTrackGame", "BunnyTrack"], ["MonsterHunt", "Monster Hunt"],
    ["ONSOnslaughtGame", "Onslaught"], ["ASGameInfo", "Assault"], ["LeagueAssault", "Assault"],
    ["TO340", "Tactical Ops"], ["xBombingRun", "Bombing Run"], ["xDoubleDom", "Domination"],
    ["LastManStanding", "Last Man Standing"], ["Coop Game", "Coop"], ["Freon", "Team Arena Master"],
    ["TeamArenaMaster", "Team Arena Master"], ["MushMatch", "MushMatch"], ["", ""],
  ];
  for (const [raw, name] of known) assert.equal(modeOf(raw), name, raw);
  assert.deepEqual(modesOf(LIST), [["Deathmatch", 4], ["Capture the Flag", 1]]);
});

test("colours stay readable and nothing else gets through", () => {
  assert.equal(readable("#ffffff"), "rgb(255 255 255)");
  assert.equal(readable("#000000"), "rgb(128 128 128)");
  assert.match(readable("#0000ff"), /^rgb\(\d+ \d+ 255\)$/);
  for (const bad of ["red", "#fff", "#12345g", "url(x)", ""]) assert.equal(readable(bad), "");
});

test("countries become flags", () => {
  assert.equal(flag("DE"), "🇩🇪");
  assert.equal(flag(""), "");
  assert.equal(flag("<b"), "");
});

test("a search finds players, and friends are found without one", () => {
  const list: Entry[] = [
    { server: server("a", { players: 2 }), people: ["Xan", "[EX]Loque"] },
    { server: server("b", { players: 1 }) },
  ];
  assert.equal(names(choose(list, { ...DEFAULT_WISHES, search: "loque" }, none)), "a");
  // Two letters are in too many names.
  assert.equal(names(choose(list, { ...DEFAULT_WISHES, search: "xa" }, none)), "");
  assert.deepEqual(friendsOnline(list, ["Xan", "Malcolm"]).map(({ name }) => name), ["Xan"]);
});

test("only passwords the games can be told are taken", () => {
  for (const word of ["", "geheim", "100%", "A1!$&'()*+,.;<>@[]^_`{|}~"]) assert.ok(passwordFits(word), word);
  for (const word of ["a b", "a?b", "a#b", "a/b", "a:b", "a\\b", 'a"b', "a\tb", "a\n", "ä", "x,LOG=Engine.u", "x-log", "a".repeat(61)]) {
    assert.ok(!passwordFits(word), word);
  }
});
