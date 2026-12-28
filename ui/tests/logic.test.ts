// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { readPreferences } from "../src/core/preferences.ts";
import { atWork, canMoveUp, inLine, type Installs, lineOf, nextInLine, roomFor, toFront, without } from "../src/core/queue.ts";
import { Store } from "../src/core/store.ts";
import { named } from "../src/core/systems.ts";
import type { GameOverview, Mod, Server, Settings } from "../src/core/types.ts";
import { COMING } from "../src/data/coming.ts";
import { picturesOf } from "../src/components/exhibit.ts";
import { listGames, LOOKS } from "../src/data/games.ts";
import { contentsOf, lackingMod, nobodyBrings, partNames, percentOf, playedMaps, yearOf } from "../src/data/mods.ts";
import { mapsOf, PICKS } from "../src/data/picks.ts";
import { isPort, listTitles } from "../src/data/titles.ts";
import { ROOMS } from "../src/data/vault.ts";
import { loadLanguage, pickLanguage } from "../src/i18n/index.ts";
import { anglesOf,
  approach, carouselPlace, nearestTurn, nearness, shortestTo, springStep, swipeTarget, Temper,
} from "../src/motion/physics.ts";

const entry = (id: string, changes: Partial<GameOverview> = {}): GameOverview => ({
  id, name: id, maintainer: "someone", stability: "stable", available: false, systems: [], ...changes,
});
const build = {
  version: "1", version_name: "v1", released: "2025-11-11", size: 98947266, emulated: false, tested: false,
};

test("the known games are always there, in the order they came out", () => {
  const games = listGames({ os: "macos", arch: "arm64", games: [] });
  assert.deepEqual(games.map((game) => game.id), ["unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4"]);
  const years = games.map((game) => Number(game.look.year));
  assert.deepEqual(years, [...years].sort());
});

test("a game missing from the catalog is never shown as available", () => {
  for (const game of listGames({ os: "windows", arch: "x64", games: [] })) {
    assert.equal(game.availability.kind, "not-in-catalog");
  }
});

test("the titles to come are in the order they came out too", () => {
  const years = Object.values(COMING).map(({ look }) => Number(look.year));
  assert.deepEqual(years, [...years].sort());
});

test("Unreal II is for Windows, and a Mac and Linux run it with Wine", () => {
  const of = (os: "macos" | "linux" | "unknown") =>
    listGames({ os, arch: "x64", games: [] }).find(({ id }) => id === "unreal2")!.availability;
  assert.deepEqual(of("unknown"), { kind: "unavailable", reason: "windows-only" });
  assert.deepEqual(of("linux"), { kind: "not-in-catalog" });
  assert.deepEqual(of("macos"), { kind: "not-in-catalog" });
});

test("what the catalog says wins", () => {
  const games = listGames({
    os: "macos", arch: "arm64",
    games: [entry("ut99", { available: true, build }), entry("unreal2", { available: true, build }), entry("new-game")],
  });
  const kinds = Object.fromEntries(games.map(({ id, availability }) => [id, availability.kind]));
  assert.deepEqual(kinds, {
    unreal: "not-in-catalog", ut99: "available", ut2003: "not-in-catalog",
    unreal2: "available", ut2004: "not-in-catalog", ut3: "not-in-catalog", ut4: "not-in-catalog",
    "new-game": "unavailable",
  });
  assert.equal(games.at(-1)!.look.editions.length, 1);
});

test("every edition has its own name and fits in the space of a box", () => {
  const coming = Object.entries(COMING).map(([id, { look }]) => [id, look] as const);
  assert.ok(coming.every(([id]) => !Object.hasOwn(LOOKS, id)));
  for (const [id, look] of [...Object.entries(LOOKS), ...coming]) {
    assert.match(id, /^[a-z0-9]+$/);
    assert.equal(new Set(look.editions.map((e) => e.id)).size, look.editions.length);
    for (const edition of look.editions) {
      assert.match(edition.id, /^[a-z0-9]+$/);
      // A CD case with its hinge is the only one wider than tall.
      const widest = edition.jewel ? 1.2 : 1.1;
      assert.ok(edition.width > 0.5 && edition.width < widest && edition.depth < 0.3);
    }
  }
});

const settings = (stored: Record<string, unknown>): Settings => ({
  version: 1, language: null, interface: stored,
});

test("nonsense in the settings falls back to the defaults", () => {
  const read = readPreferences(
    settings({ effects: "sparkly", "start-screen": 7, "last-game": null, "box.ut99": {}, friends: "Xan" }), "macos",
  );
  assert.deepEqual(read, {
    language: null, effects: "full", startScreen: "carousel", dailyVersions: true, screen: null,
    lastGame: null, boxes: {}, friends: [], interrupted: [], gameScreens: {}, rawInput: {}, voiceChat: {},
  });
  assert.deepEqual(readPreferences(settings({ line: ["ut99", 3, "ut2004"] }), "macos").interrupted, ["ut99", "ut2004"]);
  // The daily look for versions is on until somebody turns it off.
  assert.equal(readPreferences({ ...settings({}), daily_versions: false }, "macos").dailyVersions, false);
  assert.equal(readPreferences({ ...settings({}), daily_versions: true }, "macos").dailyVersions, true);
});

test("Linux starts with light effects, but a choice counts", () => {
  assert.equal(readPreferences(settings({}), "linux").effects, "light");
  assert.equal(readPreferences(settings({ effects: "full" }), "linux").effects, "full");
  const read = readPreferences(settings({ "box.ut99": "goty" }), "linux");
  assert.deepEqual(read.boxes, { ut99: "goty" });
});

test("every system names only itself, and Linux is spoken of on Linux alone", () => {
  const all = ["macos", "windows", "linux"] as const;
  assert.deepEqual(named(all, "macos"), ["macos"]);
  assert.deepEqual(named(all, "windows"), ["windows"]);
  assert.deepEqual(named(all, "linux"), ["linux"]);
  assert.deepEqual(named(all, "unknown"), [...all]);
  for (const language of ["de", "en", "es", "fr", "it", "pl"]) {
    const texts: Record<string, string> = JSON.parse(
      readFileSync(new URL(`../src/i18n/${language}.json`, import.meta.url), "utf8"),
    );
    const told = Object.entries(texts).filter(([, text]) => /linu[xk]/i.test(text)).map(([key]) => key);
    assert.deepEqual(told, [], language);
  }
});

test("screen and mouse are kept per game, nonsense is left out", () => {
  const read = readPreferences(
    settings({ "screen.ut2004": "window", "screen.ut99": "huge", "raw-input.ut2004": true, "raw-input.ut99": "yes", "voice-chat.ut3": "true" }),
    "macos",
  );
  assert.deepEqual(read.gameScreens, { ut2004: "window" });
  assert.deepEqual(read.rawInput, { ut2004: true });
  assert.deepEqual(read.voiceChat, { ut3: true });
});

test("languages: the first wish with texts wins", () => {
  assert.equal(pickLanguage([null, "de-AT", "en"]), "de");
  assert.equal(pickLanguage(["pt-BR", "es_MX"]), "es");
  assert.equal(pickLanguage(["toString", "__proto__", ""]), "en");
  assert.equal(pickLanguage([]), "en");
});

test("texts, sizes and dates in the user's language", async () => {
  const german = await loadLanguage("de");
  assert.equal(german.text("about.version", { version: "1.0" }), "Version 1.0");
  assert.match(german.size(98947266), /^99\sMB$/);
  assert.match(german.size(5_600_000_000), /^5,6\sGB$/);
  assert.equal(german.date("2025-11-11"), "11.11.2025");
  assert.equal(german.date("soon"), "soon");
  assert.equal(german.code("error", "does-not-exist"), undefined);
  assert.equal(german.code("reason", "windows-only"), "Nur Windows");
});

test("the store tells about real changes only", () => {
  const store = new Store({ a: 1, b: 2 });
  const told: string[][] = [];
  const stop = store.subscribe((_, changed) => told.push([...changed]));
  store.set({ a: 1 });
  store.set({ a: 2, b: 2 });
  stop();
  store.set({ b: 3 });
  assert.deepEqual(told, [["a"]]);
  assert.deepEqual(store.state, { a: 2, b: 3 });
});

test("a box settles on the side it should show", () => {
  assert.equal(nearestTurn(730, 0), 720);
  assert.equal(nearestTurn(-200, 164), -196);
  assert.equal(shortestTo(0, 164), 164);
  assert.equal(shortestTo(350, 0), 360);
  const spring = { position: 0, velocity: 0 };
  let highest = 0;
  for (let i = 0; i < 240; i++) {
    springStep(spring, 90, 170, 11.5, 1 / 60);
    highest = Math.max(highest, spring.position);
  }
  assert.ok(Math.abs(spring.position - 90) < 0.05);
  assert.ok(highest > 92 && highest < 130, `overshoot ${highest}`);
});

test("following the pointer does not depend on the frame rate", () => {
  const once = approach(1 / 30);
  const twice = 1 - (1 - approach(1 / 60)) ** 2;
  assert.ok(Math.abs(once - twice) < 1e-9);
  assert.equal(nearness(0, 1.15), 1);
  assert.equal(nearness(2, 1.15), 0);
});

test("the carousel is even and a swipe stays inside the row", () => {
  assert.deepEqual(carouselPlace(0, 240), { x: 0, z: -0, scale: 1 });
  assert.equal(carouselPlace(-1, 240).x, -carouselPlace(1, 240).x);
  assert.equal(swipeTarget(1, -320, 0, 312, 3), 2);
  assert.equal(swipeTarget(1, -60, -2, 312, 3), 2);
  assert.equal(swipeTarget(0, 900, 5, 312, 3), 0);
  assert.equal(swipeTarget(3, -900, -5, 312, 3), 3);
});

test("every language says what building a port once more takes, beside a button for it", () => {
  for (const language of ["de", "en", "es", "fr", "it", "pl"]) {
    const texts = JSON.parse(readFileSync(new URL(`../src/i18n/${language}.json`, import.meta.url), "utf8"));
    assert.match(texts["console.portAgainText"], /20\D+40/, language);
    assert.ok(texts["console.portAgain"]?.length > 0, language);
  }
});

test("one sign says where the whole line of installations is", () => {
  const installs: Installs = { ut99: { overall: 500 }, unreal: { overall: 100 }, ut2004: { waiting: true } };
  // Two have ended before these three: the one at work is the third of five.
  assert.deepEqual(lineOf(installs, 2), { game: "ut99", place: 3, count: 5, overall: 520 });
  assert.deepEqual(lineOf({ unreal: { waiting: true } }, 0), { game: undefined, place: 1, count: 1, overall: 0 });
  assert.deepEqual(lineOf({}, 3), { game: undefined, place: 3, count: 3, overall: 1000 });
  assert.deepEqual(lineOf({}, 0), { game: undefined, place: 0, count: 0, overall: 0 });
});

test("what two finds need once between them counts once", () => {
  const wine = { name: "Wine 11.0", bytes: 1600 };
  const finds = [
    { needs: 300, with: wine },
    { needs: 200, with: wine },
    { needs: 50, with: { name: "xemu", bytes: 80 } },
    { needs: 0 },
  ];
  assert.equal(roomFor(finds), 550 + 1600 + 80);
  assert.equal(roomFor(finds.slice(1, 2)), 200 + 1600);
  assert.equal(roomFor([]), 0);
});

test("two games load at once, the others wait for their turn", () => {
  let installs: Installs = { ut99: {}, unreal: { waiting: true }, ut2004: { waiting: true } };
  assert.equal(nextInLine(installs), "unreal");
  installs = { ...installs, unreal: {} };
  assert.deepEqual(atWork(installs), ["ut99", "unreal"]);
  assert.equal(nextInLine(installs), undefined);
  installs = without(installs, "ut99");
  assert.equal(nextInLine(installs), "ut2004");
  assert.equal(nextInLine(without(installs, "ut2004")), undefined);
});

test("ports wait behind every game, whenever they were asked for", () => {
  const port = (game: string) => game === "uc" || game === "uc2";
  let installs: Installs = { ut99: {}, ut4: {} };
  for (const game of ["uc", "unreal", "uc2", "ut2003"]) installs = inLine(installs, game, port);
  assert.deepEqual(Object.keys(installs), ["ut99", "ut4", "unreal", "ut2003", "uc", "uc2"]);
  // One the user has moved up keeps its place.
  const moved = inLine(toFront(installs, "uc2"), "unreal2", port);
  assert.deepEqual(Object.keys(moved), ["ut99", "ut4", "uc2", "unreal", "ut2003", "unreal2", "uc"]);
  assert.ok(isPort("uc") && isPort("uc2") && !isPort("ut3ps3") && !isPort("ut2003"));
});

test("a waiting game can go before the others that wait", () => {
  const installs: Installs = { ut99: {}, unreal: { waiting: true }, ut2004: { waiting: true } };
  assert.deepEqual(["ut99", "unreal", "ut2004"].map((game) => canMoveUp(installs, game)), [false, false, true]);
  const moved = toFront(installs, "ut2004");
  assert.deepEqual(Object.keys(moved), ["ut99", "ut2004", "unreal"]);
  assert.equal(nextInLine(moved), "ut2004");
  assert.equal(toFront(moved, "ut99"), moved);
  assert.equal(toFront(moved, "ut3"), moved);
});

test("the pose of a box is read from its matrix, whichever way it is turned", () => {
  const radians = Math.PI / 180;
  for (const [x, y] of [[-5, 14], [-5, -14], [20, 164], [0, -90], [-30, 179]] as const) {
    const found = anglesOf({
      m11: Math.cos(y * radians),
      m31: Math.sin(y * radians),
      m22: Math.cos(x * radians),
      m23: Math.sin(x * radians),
    });
    assert.ok(Math.abs(found.x - x) < 1e-6 && Math.abs(found.y - y) < 1e-6, JSON.stringify(found));
  }
});

test("the rooms of The Vault fit what the core can fetch", () => {
  const list = JSON.parse(
    readFileSync(new URL("../../crates/core/src/vault.json", import.meta.url), "utf8"),
  ) as { pictures: Record<string, unknown>; books: Record<string, { pages: number }> };
  assert.deepEqual(
    Object.keys(ROOMS).sort(),
    listTitles(listGames({ os: "macos", arch: "arm64", games: [] }))
      .map((title) => title.id)
      .sort(),
  );
  const seen = new Set<string>();
  for (const [id, room] of Object.entries(ROOMS)) {
    assert.ok(room.sagas.length > 0, `${id} tells nothing`);
    for (const extra of room.extras) {
      assert.equal(extra.kind === "gallery", Boolean(extra.pictures), `${extra.id}: only a gallery has pictures`);
    }
    for (const { piece } of room.exhibits.flatMap((exhibit) => exhibit.looks)) {
      // Cut out of a larger scan: comes with the app and is never fetched.
      if (piece.kind === "case") {
        for (const name of picturesOf(piece)) assert.match(name, /^case-[\w-]+$/);
        continue;
      }
      for (const name of picturesOf(piece)) {
        assert.ok(name in list.pictures, name);
        seen.add(name);
      }
    }
    for (const book of room.books) {
      assert.equal(Boolean(book.own), !(book.id in list.books), `${book.id}: fetched, or with the app`);
      assert.equal(book.papers.length % 2, 0, `${book.id}: a sheet has two sides`);
      book.papers.forEach((paper, i) => {
        if (!paper) return;
        const from = paper.of ?? book.id;
        if (!book.own) {
          assert.ok(paper.page < list.books[from]!.pages, `${from}/${paper.page}`);
          seen.add(from);
        }
        // The left page of an open booklet is the back of a sheet. The
        // scan of a whole cover has its back on the left, too.
        if (paper.part === "left") assert.equal(i % 2, 1, `${book.id}/${paper.page}`);
      });
    }
  }
  // Nothing in the list that nobody ever sees.
  assert.deepEqual([...seen].sort(), [...Object.keys(list.pictures), ...Object.keys(list.books)].sort());
});

const mod = (changes: Partial<Mod> = {}): Mod => ({
  page: "a/index.html", name: "A", kind: "map", author: "", date: "", description: "", id: "1", game: "ut99", on: true,
  file: "a.zip", size: 1, folders: {}, maps: [], begins: null, kept: [], needs: [], programs: [], own_start: false, broken: false,
  readme: false, ...changes,
});

test("what is in a mod is counted by what it is, wherever its folder lies", () => {
  const folders = { "KFMod20/Maps": 3, Maps: 1, "KFMod20/System": 9, KFMod20: 1, Sounds: 2, Speech: 1 };
  assert.deepEqual(contentsOf(mod({ folders })), [["mods.inMaps", 4], ["mods.inSounds", 3], ["mods.inCode", 9]]);
});

test("the archive writes dates in more than one way", () => {
  const years = ["2002-09-01", "07-2022", "1999-09", "", "Unknown"].map((date) => yearOf(mod({ date })));
  assert.deepEqual(years, ["2002", "2022", "1999", "", ""]);
});

test("the mod that lacks something is named, not the game", () => {
  const pack = ["SkaarjPack"];
  const own = mod({ id: "own", needs: pack, maps: ["DM-Own"], own_start: true });
  const maps = mod({ id: "maps", maps: ["DM-Whole"] });
  const chaos = mod({ id: "chaos", needs: ["Other", ...pack], maps: ["DM-Chaos"] });
  const all = [own, maps, chaos];
  const named = (first: Parameters<typeof lackingMod>[2], on = all) => lackingMod(on, pack, first)?.id;
  // A match on a map of the game, with a mutator of the mod, and the menu.
  assert.equal(named({ map: { map: "DM-Stock" } }), "chaos");
  assert.equal(named({}), "chaos");
  // The map itself is whole.
  assert.equal(named({ map: { map: "DM-Whole" } }), "chaos");
  assert.equal(named({ map: { map: "DM-Own" } }), "own");
  assert.equal(named({ own: "own" }), "own");
  // Something it builds on lacks it: then the one that is started.
  assert.equal(named({ map: { map: "DM-Whole" } }, [maps]), "maps");
  assert.equal(named({}, [maps]), undefined);
});

test("a download is only done once it is in its place", () => {
  assert.equal(percentOf({ step: "ask", done: 0, total: 0 }), null);
  assert.equal(percentOf({ step: "load", done: 1, total: 3 }), 33);
  assert.equal(percentOf({ step: "unpack", done: 3, total: 3 }), 99);
  assert.equal(percentOf({ step: "place", done: 1, total: 3 }), null);
});

test("the maps people play now come first, and are counted once however they are written", () => {
  const on = (map: string, players: number) => ({ map, players }) as Server;
  const servers = [on("CTF-Face", 4), on("DM-Deck16][", 9), on("ctf-face.unr", 8), on("DM-Empty", 0)];
  assert.deepEqual(playedMaps(servers, 2), [{ map: "CTF-Face", servers: 2 }, { map: "DM-Deck16][", servers: 1 }]);
});

test("each mod is recommended once, for the game it is for, and begins where it should", () => {
  const folder = { unreal: "unreal", ut99: "unreal-tournament", ut2003: "unreal-tournament-2003", ut2004: "unreal-tournament-2004" };
  for (const [game, picks] of Object.entries(PICKS)) {
    const pages = picks.map(({ entry }) => entry.page);
    assert.equal(new Set(pages).size, pages.length);
    for (const page of pages) assert.ok(page.startsWith(`${folder[game as keyof typeof folder]}/`), page);
  }
  const { entry, begins } = PICKS.ut99.find((pick) => pick.begins)!;
  assert.deepEqual(mapsOf(mod({ page: entry.page, maps: ["A", begins!] })), [begins, "A"]);
  assert.deepEqual(mapsOf(mod({ maps: ["A", "B"] })), ["A", "B"]);
});

test("missing packages are told in few words, and only those nobody brings", () => {
  assert.equal(partNames(["SkaarjPack"]), "SkaarjPack");
  assert.equal(partNames(["/Game/Far/Floor", "/Game/Near/Floor", "/Game/Wall"]), "Floor, Wall");
  assert.equal(partNames(["A", "B", "C", "D"], 2), "A, B (+2)");
  const from = [{ sha1: "1", packages: ["skaarjpack"] }, { sha1: "2", packages: ["Mech"] }];
  const missing = ["SkaarjPack", "Mech", "Gone"];
  assert.deepEqual(nobodyBrings(missing, from, new Set(["1", "2"])), ["Gone"]);
  assert.deepEqual(nobodyBrings(missing, from, new Set(["1"])), ["Mech", "Gone"]);
  assert.deepEqual(nobodyBrings(missing, from, new Set()), missing);
});

/** Moves a box through `points`, each `[position, milliseconds]`, 60 times a second. */
function treat(points: [number, number][], held = true, temper = new Temper(), from = 0, start = 0) {
  let [position, now] = [from, start];
  if (temper) temper.calm(position, now);
  for (const [target, time] of points) {
    const steps = Math.max(1, Math.round(time / 16));
    const [before, began] = [position, now];
    for (let i = 1; i <= steps; i++) {
      position = before + ((target - before) * i) / steps;
      now = began + i * 16;
      const upset = temper.moved(position, now, held);
      if (upset) return { upset, position };
    }
  }
  return null;
}

test("two fast full turns make a box dizzy, one does not", () => {
  for (const way of [1, -1]) {
    const spun = treat([[way * 1000, 1400]]);
    assert.equal(spun?.upset, "dizzy");
    assert.ok(Math.abs(spun.position) >= 700 && Math.abs(spun.position) < 740);
    assert.equal(treat([[way * 360, 400], [way * 360, 900]]), null);
  }
  // From a throw it counts just the same.
  assert.equal(treat([[720, 900]], false)?.upset, "dizzy");
});

test("the way the spring turns back does not count for the hand that goes on with it", () => {
  // Swung almost once around, sprung back a good part, grabbed and turned on.
  const temper = new Temper();
  temper.calm(0, 0);
  let [position, now] = [0, 0];
  const go = (by: number, time: number, held: boolean) => {
    for (let i = 0; i < time / 16; i++) {
      const upset = temper.moved((position += (by * 16) / time), (now += 16), held);
      if (upset) return upset;
    }
    return null;
  };
  assert.equal(go(170, 160, true), null);
  assert.equal(go(180, 160, false), null);
  assert.equal(go(-350, 480, false), null);
  temper.grabbed();
  assert.equal(go(-640, 640, true), null);
  assert.equal(go(-100, 96, true), "dizzy");
});

test("a box that is looked at from all sides stays calm", () => {
  // Slowly round and round, there and back, and a bit to and fro.
  assert.equal(treat([[1440, 7000]]), null);
  assert.equal(treat([[180, 500], [180, 800], [0, 500], [0, 800], [-180, 500], [0, 900]]), null);
  assert.equal(treat([[40, 700], [-40, 800], [40, 800], [-40, 800], [40, 800], [-40, 800], [40, 800]]), null);
  // A trembling hand while turning.
  assert.equal(treat(Array.from({ length: 40 }, (_, i): [number, number] => [i % 2 ? 6 : -6, 30])), null);
});

test("shaking a box makes it angry the third time to and fro", () => {
  const shake = (times: number, wide = 40) =>
    treat(Array.from({ length: times * 2 }, (_, i): [number, number] => [i % 2 ? -wide : wide, 130]));
  assert.equal(shake(2), null);
  assert.equal(shake(3)?.upset, "angry");
  assert.equal(shake(4, 15)?.upset, "angry");
  // The spring swings too, but nobody shakes it.
  assert.equal(treat(Array.from({ length: 12 }, (_, i): [number, number] => [i % 2 ? -40 : 40, 130]), false), null);
});

test("a spin goes on over several swipes of a finger, a shake does not", () => {
  const temper = new Temper();
  temper.calm(0, 0);
  let [position, now] = [0, 0];
  let upset: string | null = null;
  for (let swipe = 0; swipe < 4 && !upset; swipe++) {
    temper.grabbed();
    for (let i = 0; i < 12 && !upset; i++) upset = temper.moved((position += 18), (now += 16), true);
    now += 250;
  }
  assert.equal(upset, "dizzy");
});

test("many demos are found by their name and sorted into months", async () => {
  const { byMonth } = await import("../src/data/by-month.ts");
  const month = (time: number) => new Date(time * 1000).toISOString().slice(0, 7);
  const demos = Array.from({ length: 300 }, (_, i) => ({
    name: `${i % 3 ? "DM-Turbine" : "CTF-Face"}_${i}`, time: 1_797_700_000 - i * 86_400,
  }));
  const all = byMonth(demos, "", month);
  assert.equal(all.flatMap(([, of]) => of).length, 300);
  assert.deepEqual(all.map(([name]) => name), [...all.map(([name]) => name)].sort().reverse());
  const found = byMonth(demos, " ctf 29", month).flatMap(([, of]) => of.map(({ name }) => name));
  assert.deepEqual(found, ["CTF-Face_129", "CTF-Face_291", "CTF-Face_294", "CTF-Face_297"]);
  assert.deepEqual(byMonth(demos, "nothing", month), []);
});
