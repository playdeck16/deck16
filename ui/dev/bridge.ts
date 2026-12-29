// SPDX-License-Identifier: GPL-3.0-only

// Takes the place of src/core/bridge.ts in `npm run preview-browser`: shows
// the interface in a normal browser, with answers recorded from the core.
// Never part of the app. Extra words in the address change the answers:
// ?os=linux, ?test, ?no-art, ?own-disc, ?fail, ?damaged, ?lang=pl, ?installed=ut99,ut2004,
// ?brought=ps2,uc, ?drop (as if files had been dropped), ?slowlook, ?silent (no game with its music), ?last=dc, ?box=dc:us
// and #servers or another page at the end.

import type {
  ComponentState, ConsoleTitle, GameEnd, Mod, ModEntry, ModKind, ModLibrary, ModProgress, ModWish, Offer, Rated, Settings, Start, Style, Styles, Tuning,
} from "../src/core/types.ts";
import type { Fine, FineView } from "../src/core/commands.ts";
import * as servers from "./servers.ts";
import catalog from "../../crates/core/src/music/catalog.json" with { type: "json" };
import recordedMods from "./mods.json" with { type: "json" };
import ratings from "../../crates/core/src/ratings.json" with { type: "json" };
import recorded from "./start.json" with { type: "json" };

const wishes = new URLSearchParams(location.search);
const pictures = Object.keys(import.meta.glob("../../assets/app-art/**/*.{jpg,webp}")).map((path) =>
  path.replace("../../assets/app-art/", ""),
);
const start = recorded as unknown as Start;
const settings: Settings = {
  version: 1,
  language: wishes.get("lang"),
  interface: {
    // ?first shows the very first start.
    ...(!wishes.has("first") && { "first-start": true }),
    // ?cut=ut2004,unreal as if Deck16 had been closed while installing.
    ...(wishes.has("cut") && { line: wishes.get("cut")!.split(",") }),
    ...(wishes.has("last") ? { "start-screen": "last", "last-game": wishes.get("last") } : {}),
    // ?box=dc:us shows the game with that edition of its box.
    ...Object.fromEntries(wishes.getAll("box").map((box) => {
      const [game, edition] = box.split(":");
      return [`box.${game}`, edition];
    })),
  },
};

const wait = (time: number) => new Promise((done) => setTimeout(done, time));
const stopped = new Set<string>();
const added: string[] = [];
let keyed = false;
let inDrive = 0;
let nextDisc: () => unknown = () => undefined;
let running: Promise<GameEnd> | null = null;

/** ?brought=uc,ps2 for titles whose files are all there. */
const brought = new Set(wishes.get("brought")?.split(",") ?? []);
/** ?ported=uc2: titles that are here as a port as well; those in the
 *  emulator now. */
const ported = new Set(wishes.get("ported")?.split(",") ?? []);
const emulated = new Set<string>();
/** How finely the console titles are drawn. */
const drawn: Record<string, ConsoleTitle["level"]> = {};
/** ?former: an older build stayed beside a newer release. */
let former: ConsoleTitle["former"] = wishes.has("former") ? { version: "0.4.0", newer: "0.6.0", used: false } : undefined;
/** ?tried: a release of the port that was brought. */
let tried: ConsoleTitle["tried"] = wishes.has("tried")
  ? { tested: "0.6.0", version: "0.7.0", ready: true, used: true }
  : undefined;
const consoles = (): ConsoleTitle[] => {
  const title = (title: string, emulator: string, files: ConsoleTitle["files"][number][0][]): ConsoleTitle => ({
    title, emulator, ...(MENU_KEYS[emulator] && { menu_key: MENU_KEYS[emulator] }), ready: added.includes(title) || wishes.has("ready"),
    ...(brought.has(title) && { game: `${title}.iso` }),
    files: files.map((file, i) => [file, brought.has(title) || i > 0]),
    levels: true, level: drawn[title] ?? "balanced",
    ...(ported.has(title) && (emulated.has(title)
      ? { also: "Port" }
      : { also: emulator, emulator: "Port", port: true, files: [], menu_key: "F1", ...(tried && { tried }), ...(former && { former }) })),
  });
  const xbox = ["xbox-boot-rom", "xbox-bios"] as const;
  return [
    ...["uc", "u2x", "uc2"].map((id) => title(id, "xemu", [...xbox])),
    title("ps2", "PCSX2", ["playstation2-bios"]),
    title("dc", "Flycast", []),
    { ...title("ut3ps3", "RPCS3", []), system_software: true },
    title("ut3x360", "Xenia", []),
  ];
};

/** What the settings show as room taken; the second part can be cleared. */
const spare = { all: 6_012_000_000, spare: 275_532_520 };

const MENU_KEYS: Record<string, string> = { xemu: "F1", PCSX2: "Esc", Flycast: "Tab" };

/** What Deck16 keeps up to date: one with a way back, one being fetched. */
const components: ComponentState[] = [
  { id: "xenia", name: "Xenia", version: "2.3.5-build-12326", newest: "2.3.5-build-12326", previous: "2.3.4-build-12100", back: false, waiting: false },
  { id: "rpcs3", name: "RPCS3", version: "0.0.43-20500", newest: "0.0.44-20772", back: false, waiting: true },
  { id: "wine", name: "Wine", version: "11.0", newest: "11.0", back: false, waiting: false },
];

const offer = (change: Partial<Offer>): Offer => ({
  renderers: ["direct3d11", "direct3d9", "opengl"],
  hd_textures: false, frame_limit: true, headphones: true, raw_mouse: true, large_hud: true, hd_ready: false, hd_removable: false, hd_fetched: null, hd_packs: [],
  tuning: {
    widescreen: true, hd_textures: false, renderer: null, frame_limit: 240, vsync: false,
    raw_mouse: true, fast_net: true, headphones: null, music: true, large_hud: true, effects: "standard",
  },
  ...change,
});
let packLooks = 0;
let consolesAsked = 0;
const hdPacks = (game: string, full: number, light: number) => [
  { link: `hd-${game}`, size: full, light: false }, { link: `hd-${game}-light`, size: light, light: true },
];
const styles: Styles = {
  profile: { name: null, team: null },
  last: { ut99: "remastered" },
  games: {
    ut2004: offer({}),
    ut2003: offer({}),
    unreal2: offer({}),
    ut99: offer({ hd_textures: true, hd_packs: hdPacks("ut99", 7_587_379_561, 3_221_743_042), hd_fetched: 584_417_280, hd_ready: wishes.has("hd"), hd_removable: wishes.has("hd") }),
    unreal: offer({ hd_textures: true, hd_packs: hdPacks("unreal", 4_865_801_000, 2_054_195_540) }),
  },
};

/** ?mods puts some into the library, one of them in the way of another. */
let fine: Fine = { mouse: { turn: null, dpi: 800, straight: false }, player: null, games: {} };
const fineCan = (view: [number, number] | null, change = {}) => ({
  view, pace: true, line: true, straight: view !== null, turn: view !== null, record: false,
  sensitivity: [0.25, 12] as [number, number], invert: true, music: true, effects: true, voice: true, sync: true,
  show_fps: true, fps_at_first: true, size: true, level: false, quick_maps: false, name: true, steady: null, ...change,
});
const FINE_CAN: FineView["can"] = {
  unreal: fineCan([80, 130]), ut99: fineCan([80, 130], { record: true }), ut2004: fineCan([80, 130], { record: true }),
  ut2003: fineCan([80, 100], { show_fps: true, steady: 60 }),
  ut3: fineCan([80, 100], { sensitivity: [1, 60], invert: false, music: false, effects: false, voice: false, show_fps: true, name: false }),
  ut4: fineCan([80, 120], { level: true, quick_maps: true, sensitivity: [0.01, 0.5], invert: false, show_fps: true, name: false }),
};

const archive = recordedMods as (ModEntry & { game: string })[];
const asMod = (entry: ModEntry, game: string, on: boolean, change: Partial<Mod> = {}): Mod => ({
  ...entry, id: entry.page, game, on, file: "example.zip", size: 48_200_000,
  folders: { Maps: 3, Textures: 2, System: 4 }, maps: entry.kind === "map" ? [entry.name] : ["DM-One", "CTF-Two"],
  begins: null, kept: [], needs: [], programs: [], own_start: false, broken: false, readme: true, ...change,
});
const library: ModLibrary = { mods: [], sets: [] };
if (wishes.has("mods")) {
  for (const game of ["ut99", "ut2004"]) {
    const of = archive.filter((entry) => entry.game === game);
    const kind = (kind: ModKind) => of.filter((entry) => entry.kind === kind);
    library.mods.push(
      asMod(kind("gametype")[0]!, game, true),
      asMod(kind("gametype")[1]!, game, true, { own_start: game === "ut2004", maps: [] }),
      asMod(kind("map")[0]!, game, true, { broken: true }),
      asMod(kind("map")[1]!, game, false, { needs: ["SomeTextures"] }),
      asMod(kind("mutator")[0]!, game, false, { programs: ["Native.dll"], readme: false }),
    );
    library.sets.push({ game, name: "LAN", mods: library.mods.filter((mod) => mod.on && mod.game === game).map(({ id }) => id) });
  }
}
/** What brings the packages that ?lacks misses. */
const packFor = (game: string) => archive.filter((entry) => entry.game === game).at(-1)!;
const stoppedMods = new Set<string>();
let filesCame = false;
const found = (wish: ModWish) =>
  archive.filter(({ game, kind, name, author }) =>
    game === wish.game && (!wish.kind || kind === wish.kind) &&
    (!wish.words || `${name} ${author}`.toLowerCase().includes(wish.words.toLowerCase())));
const switchMod = (id: string, on: boolean) => {
  const mod = library.mods.find((one) => one.id === id);
  if (mod) Object.assign(mod, { on, broken: false });
};

export async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  console.info("call", command, args);
  const game = args["game"] as string;
  const address = args["address"] as string;
  switch (command) {
    case "start": {
      if (wishes.has("fail")) {
        throw { code: "no-usable-catalog", message: "recorded failure", details: ["first", "second"] };
      }
      const os = (wishes.get("os") ?? start.build.os) as Start["build"]["os"];
      return {
        ...start,
        build: { ...start.build, os, accepts_test_key: wishes.has("test") },
        machine: { ...start.machine, os },
        settings,
        art: wishes.has("no-art") ? [] : pictures,
        modest_graphics: false,
        server_games: ["unreal", "ut99", "ut2003", "unreal2", "ut2004", "ut3", "ut4"],
        consoles: consoles(),
        installs: os === "macos",
        ratings: (ratings as unknown as (Rated & { os: string; mach9?: boolean })[]).filter((rated) => rated.os === os && rated.mach9 !== false),
        ...(wishes.has("damaged") && {
          settings_problem: { code: "settings-damaged", message: "recorded problem" },
        }),
      } as T;
    }
    case "set_setting":
      return settings as T;
    case "controls":
      return { all: { buttons: {}, invertLook: false, lookSpeed: null }, games: {} } as T;
    case "pads":
      return [] as T;
    case "graphics_cards":
      return [] as T;
    case "diagnostics_report":
      return recorded as T;
    case "third_party_licenses":
      return "Recorded list of licenses\n".repeat(80) as T;
    case "soundtrack": {
      const known = (catalog.games as Record<string, { intro: string; tracks: { title: string; composer?: string }[] }>)[game];
      if (!known) return null as T;
      const here = !wishes.has("silent");
      return {
        game, intro: known.intro, installed: here, albums: [],
        tracks: known.tracks.map(({ title, composer }, number) => ({ title, composer, ...(here && { number, kind: "module" }) })),
      } as T;
    }
    case "server_list":
      await wait(400);
      return servers.serverList(game) as T;
    case "stored_servers":
      return servers.serverList(game) as T;
    case "ping_servers":
      await wait(300);
      return (args["addresses"] as string[]).map((one) => servers.ping(game, one)) as T;
    case "visit_server":
      await wait(120);
      return servers.visit(game, address) as T;
    case "quick_server":
      await wait(500);
      return servers.visit(game, servers.serverList(game).servers[8]!.address) as T;
    case "saved_servers":
      return servers.savedServers(game) as T;
    case "set_favourite":
      return servers.setFavourite(game, address, args["favourite"] as boolean) as T;
    case "enter_server":
      await wait(300);
      return servers.enter(game, args["typed"] as string) as T;
    case "forget_server":
      return servers.forget(game, address) as T;
    case "installed_games":
      return [...(wishes.get("installed")?.split(",") ?? []), ...added].map((id) => ({
        game: id, version: "469e", complete: true, running: false,
        // ?key: the game has been set up by Deck16 itself and has no key yet.
        takes_key: id === "ut2003",
        needs_key: id === "ut2003" && wishes.has("key") && !keyed,
        extras: id === "unreal" ? ["napali"] : id === "unreal2" && wishes.has("xmp") ? ["xmp"] : [],
      })) as T;
    case "inserted_disc":
      return (inDrive ? { game: wishes.get("disc"), number: inDrive, way: "files", read: inDrive - 1 } : null) as T;
    // ?setup: the game's own setup opens and waits.
    case "setup_open":
      return wishes.has("setup") as T;
    case "show_setup":
      return true as T;
    case "server_needs":
      return [
        { name: args?.["map"], map: true, there: false, from: {
          entry: recordedMods[0], sha1: "x", size: 12_582_912, packages: [args?.["map"]] } },
        { name: "InstaGib", map: false, there: true, from: null },
      ] as T;
    // ?files=there or =game: all of them are there, or only the game gets them.
    case "server_files": {
      if (game !== "ut99" && game !== "ut2004") return null as T;
      await wait(1200);
      const there = filesCame || wishes.get("files") === "there";
      const missing = there ? [] : [
        { name: "BP1H262.u", size: 9_400_000 }, { name: "DM-Morpheus][.unr", size: 3_100_000 },
        { name: "Announcer.uax", size: 21_800_000 },
      ];
      return { all: 71, missing, can_fetch: wishes.get("files") !== "game" } as T;
    }
    case "takes_key":
      return (args?.["game"] === "ut2003") as T;
    case "set_key":
      keyed = /^(\w{5}-){3}\w{5}$/.test((args["key"] as string).trim());
      return keyed as T;
    case "install_plan":
      if (game === "ut2004") {
        const disc = { name: "Unreal Tournament 2004 ECE, DVD", part: "data", from: "files.oldunreal.net", size: 2_995_322_880 };
        return {
          game, space: 9_145_181_821, installed: 4_890_315_264, terms: "Epic Games Terms of Service",
          download: 61_235_839 + (wishes.has("own-disc") ? 0 : 2_995_322_880),
          files: [
            { name: "OldUnreal-UT2004Patch3374-macOS.dmg", part: "patch", from: "github.com", size: 61_235_839 },
            ...(wishes.has("own-disc") ? [] : [disc]),
          ],
          ...(wishes.has("own-disc") && { own_disc: disc }),
        } as T;
      }
      return {
        game, download: 748_581_058, space: 1_946_310_750, installed: 1_197_729_692, terms: "Epic Games Terms of Service",
        files: [
          { name: "OldUnreal-UTPatch469e-macOS.dmg", part: "patch", from: "github.com", size: 98_947_266 },
          { name: "Unreal Tournament GOTY, disc 1", part: "data", from: "archive.org", size: 649_633_792 },
        ],
      } as T;
    case "choose_disc":
      return "UT2004.ISO" as T;
    case "removal_plan":
      await wait(300);
      if (args?.["game"] === "ut99") throw { code: "not-installed-by-deck16", message: "", details: [] };
      return {
        game: args?.["game"], frees_keeping: 5_912_000_000, frees_all: 5_934_000_000,
        places: ["/Applications/UT2004.app", "/Users/you/Library/Application Support/UT2004"],
        ...(args?.["game"] === "ps2" && { stays: ["/Users/you/Games/Unreal Tournament (USA).iso"] }),
      } as T;
    case "find_pack":
      packLooks += 1;
      return (packLooks < 4 ? "nothing" : packLooks < 8 ? "coming" : "found") as T;
    case "remove_hd_textures":
      styles.games["ut99"] = offer({ hd_textures: true, hd_packs: hdPacks("ut99", 7_587_379_561, 3_221_743_042), hd_fetched: 584_417_280 });
      return 1_900_000_000 as T;
    case "remove_game":
      await wait(1200);
      return (args?.["keepSettings"] ? 5_912_000_000 : 5_934_000_000) as T;
    case "components":
      return components as T;
    case "choose_version": {
      await wait(300);
      const one = components.find((component) => component.id === args?.["id"]);
      if (!one?.previous) throw { code: "no-previous-version", message: "", details: [] };
      [one.version, one.previous] = [one.previous, one.version];
      one.back = Boolean(args?.["back"]);
      return components as T;
    }
    case "choose_own":
      return true as T;
    case "choose_console_picture":
      drawn[args["title"] as string] = args["picture"] as ConsoleTitle["level"];
      return undefined as T;
    case "choose_tried":
      if (tried) tried = { ...tried, used: Boolean(args["tried"]) };
      return undefined as T;
    case "choose_former":
      if (former) former = { ...former, used: Boolean(args["former"]) };
      return undefined as T;
    case "remove_tried":
      tried = undefined;
      return undefined as T;
    case "choose_console_way":
      await wait(80);
      if (args["port"]) emulated.delete(args["title"] as string);
      else emulated.add(args["title"] as string);
      return undefined as T;
    // ?slowconsoles: the first answer takes long, as after a game.
    case "consoles": {
      const now = consoles();
      if (wishes.has("slowconsoles")) await wait(consolesAsked++ % 2 ? 20 : 1500);
      return now as T;
    }
    case "choose_console":
      return true as T;
    case "free_space":
      return FREE as T;
    case "storage":
      return { ...spare } as T;
    case "clear_storage":
      await wait(300);
      spare.all -= spare.spare;
      spare.spare = 0;
      return { ...spare } as T;
    case "show_game":
      console.info("show_game", game);
      return undefined as T;
    case "cancel_dropped":
      return undefined as T;
    case "styles":
      return styles as T;
    case "set_style":
      styles.last[game] = args["style"] as Style;
      return undefined as T;
    case "set_tuning":
      styles.games[game]!.tuning = args["tuning"] as Tuning;
      return undefined as T;
    case "expert_files":
      return [{ name: "UnrealTournament.ini", path: "/Games/System/UnrealTournament.ini", kind: "ini", saved: 1 }] as T;
    case "expert_read":
      return "[Engine.Player]\nConfiguredInternetSpeed=20000\n[SDLDrv.SDLClient]\nFrameRateLimit=0\nMinDesiredFrameRate=30.0\nBrightness=0.5\n" as T;
    case "expert_usual":
      return "[Engine.Player]\nConfiguredInternetSpeed=2600\n[SDLDrv.SDLClient]\nFrameRateLimit=200\nMinDesiredFrameRate=30\nBrightness=0.4\n" as T;
    case "quick_start":
      return {
        modes: [
          { id: "dm", name: "Deathmatch", maps: ["DM-Deck16][", "DM-Morpheus", "DM-Tempest", "DM-Zeto", "DM-Liandri", "DM-Phobos", "DM-Turbine"], ends: true, goal: 30, time: 0 },
          { id: "ctf", name: "Capture the Flag", maps: ["CTF-Coret", "CTF-Face"], ends: true, goal: 3, time: null },
          { id: "as", name: "Assault", maps: ["AS-Frigate"], ends: false, goal: null, time: null },
        ],
        mode: "dm", bots: 4, most_bots: 16, fits_map: args["game"] === "ut2004", skill: 2,
        mutators: ["InstaGibDM", "LowGrav"], use_mutators: true,
      } as T;
    // ?demos=300 for as many.
    case "demos":
      return [
        ...Array.from({ length: Number(wishes.get("demos") ?? 0) }, (_, i) => ({
          name: `DM-Turbine_${i}`, size: 3_000_000 + i * 90_000, time: 1_797_700_000 - i * 200_000, playable: true,
        })),
        { name: "ctf-final", size: 4_812_000, time: 1_796_900_000, playable: true },
        { name: "duel morpheus", size: 1_204_000, time: 1_796_400_000, playable: false },
        { name: "DM-Deck16][_12-19_11-40-39", size: 2_190_000, time: 1_797_680_000, playable: true },
      ] as T;
    case "demo_lacks":
      return (args["name"] === "ctf-final" ? [] : ["DM-Morpheus][.unr", "MorphTex.utx"]) as T;
    case "rename_demo":
      if (!/^[A-Za-z0-9_+()[\]][A-Za-z0-9_+()[\]-]*$/.test(String(args["to"]).trim())) throw { code: "demo-name", message: "recorded name" };
      return String(args["to"]).trim() as T;
    case "trash_demo":
      return undefined as T;
    case "measured":
      return [
        { time: 1_797_000_000, remastered: true, average: 107.7, low: 65.7 },
        { time: 1_796_900_000, remastered: false, average: 250.8, low: 125.2 },
      ] as T;
    case "fine":
      return {
        ...fine, hertz: 60, held: true, screen: [3456, 2234], can: FINE_CAN,
        now: { sensitivity: args["game"] === "ut4" ? 0.1 : args["game"] === "ut3" ? 25 : 3, music: 25, effects: 80, voice: 100, invert: false, sync: false, name: "Player" },
      } as T;
    case "set_fine":
      fine = args["fine"] as typeof fine;
      return fine as T;
    case "cancel_install":
      stopped.add(game);
      return undefined as T;
    case "play": {
      if (args["server"]) servers.joined(game, args["server"] as string);
      // Left that soon, the one game that is asked for a demo later may not
      // have shown it.
      const demo = (args["how"] as { demo?: string }).demo;
      const again = game === "ut2004" && demo !== undefined ? { again: demo } : {};
      // ?crash: the game falls over with an emulator that has just been updated.
      running = wait(6000).then(() =>
        wishes.has("crash")
          ? { game, seconds: 6, clean: false, back: { id: "xenia", name: "Xenia", from: "2.3.5-build-12326", to: "2.3.4-build-12100" } }
          : { game, seconds: 6, clean: true, ...again },
      );
      // ?lost: what nobody has is left out where the game opens in its menu.
      const { map, own } = args["how"] as { map?: object; own?: string };
      return (wishes.has("lost") && !args["server"] && !map && !own ? ["ExampleMutator"] : []) as T;
    }
    case "mods_search": {
      await wait(350);
      const wish = args["wish"] as ModWish;
      const all = found(wish);
      return { total: all.length, entries: all.slice(wish.offset, wish.offset + wish.limit) } as T;
    }
    case "mods_news":
      await wait(300);
      return archive.filter((entry) => entry.game === game).slice(-9) as T;
    case "mod_details": {
      await wait(400);
      const page = args["page"] as string;
      const files = ["Maps/DM-One.unr", "System/Example.u", "Textures/Example.utx"].map((name) => ({ name, size: "1.2 MB" }));
      return {
        page,
        downloads: [
          { title: "Release 2.0", file: "example.zip", size: 48_200_000, sha1: page, files, needs: wishes.has("needs") ? ["OtherTextures"] : [] },
          { title: "Release 1.0 UMOD", file: "example.umod", size: 47_900_000, sha1: `${page}-umod`, files, needs: [] },
        ],
        pictures: archive.filter(({ picture }) => picture).slice(0, 3).map(({ picture }) => picture),
      } as T;
    }
    case "mods_library":
      return structuredClone(library) as T;
    case "cancel_mod":
      stoppedMods.add(args["page"] as string);
      return undefined as T;
    case "mod_switch": {
      await wait(200);
      const id = args["id"] as string;
      const other = library.mods.find((mod) => mod.game === game && mod.on && mod.id !== id);
      // ?conflict: whatever is switched on stands against something.
      if (args["on"] && wishes.has("conflict") && other) {
        if (!args["replace"]) return { id, conflicts: [{ id: other.id, name: other.name, files: ["Example.u"] }] } as T;
        switchMod(other.id, false);
      }
      switchMod(id, args["on"] as boolean);
      return { id, conflicts: [] } as T;
    }
    case "mod_lacks": {
      // ?lacks: a pack that can be had is missing, ?lost: something nobody has.
      if (wishes.has("lost")) return ["LostTextures"] as T;
      const pack = packFor(args["game"] as string);
      return (wishes.has("lacks") && !library.mods.some(({ id }) => id === pack.page) ? ["OtherTextures"] : []) as T;
    }
    case "mods_bringing": {
      const entry = packFor(args["game"] as string);
      const packages = args["packages"] as string[];
      return (wishes.has("lacks") ? [{ entry, sha1: entry.page, size: 48_200_000, packages }] : []) as T;
    }
    case "mod_remove":
      library.mods = library.mods.filter((mod) => mod.id !== args["id"]);
      return undefined as T;
    case "mod_readme":
      return "An example of what the makers wrote.\n\nHave fun!" as T;
    case "mods_set": {
      const name = args["name"] as string | null;
      const set = library.sets.find((one) => one.game === game && one.name === name);
      const ours = library.mods.filter((mod) => mod.game === game);
      if (args["what"] === "use") ours.forEach((mod) => switchMod(mod.id, set?.mods.includes(mod.id) ?? false));
      else library.sets = library.sets.filter((one) => one !== set);
      if (args["what"] === "keep" && name) {
        library.sets.push({ game, name, mods: ours.filter((mod) => mod.on).map(({ id }) => id) });
      }
      return undefined as T;
    }
    case "wait_for_game":
      return (await running) as T;
    default:
      return undefined as T;
  }
}

const FINDS = [
        { id: 0, name: "Unreal II CD1.iso", size: 2_041_000_000, more: 2, usable: true,
          what: { kind: "game", game: "unreal2", sure: true },
          needs: 3_061_500_000, with: { name: "Wine 11.0", bytes: 1_677_721_600 },
          target: "/Users/you/Library/Application Support/Deck16/windows/unreal2/drive_c/Games/Unreal2" },
        { id: 9, name: "setup_unreal_2.exe", size: 1_900_000_000, more: 0, usable: true, copy: true,
          what: { kind: "game", game: "unreal2", sure: true }, needs: 2_850_000_000,
          target: "/Users/you/Library/Application Support/Deck16/windows/unreal2/drive_c/Games/Unreal2" },
        { id: 1, name: "Unreal Tournament (USA).bin", inside: "PS2 Sammlung.7z", size: 687_000_000, more: 0, usable: true,
          what: { kind: "console-game", title: "ps2", console: "playstation2" },
          needs: 687_000_000, with: { name: "PCSX2", bytes: 168_000_000 },
          target: "/Users/you/Library/Application Support/Deck16/emulators/games" },
        { id: 2, name: "scph39001.bin", size: 4_194_304, more: 0, usable: true,
          what: { kind: "system", file: "playstation2-bios" }, copies: 4_194_304 },
        { id: 16, name: "Unreal Championship.iso", size: 6_300_000_000, more: 0, usable: true,
          what: { kind: "console-game", title: "uc", console: "xbox" }, copies: 6_300_000_000 },
        { id: 3, name: "CTF-BT-Pack.zip", size: 48_200_000, more: 0, usable: true,
          what: { kind: "additions", game: "ut99", maps: 12, files: 31, installed: true },
          needs: 131_400_000,
          target: "/Users/you/Library/Application Support/Unreal Tournament" },
        { id: 17, name: "cup-final.dem", inside: "Demos 2004.zip", size: 3_412_000, more: 0, usable: true,
          what: { kind: "recording", game: "ut99", map: "CTF-Coret", missing: [], installed: true, there: false },
          needs: 3_412_000, target: "/Users/you/Library/Application Support/Unreal Tournament/System" },
        { id: 18, name: "duel.demo4", size: 1_204_000, more: 0, usable: true,
          what: { kind: "recording", game: "ut2004", map: "DM-1on1-Lea", missing: ["DM-1on1-Lea.ut2", "LeaTex.utx"], installed: true, there: false },
          needs: 1_204_000, target: "/Users/you/Library/Application Support/UT2004/Demos" },
        { id: 4, name: "Halo.iso", size: 3_900_000_000, more: 0, usable: false,
          what: { kind: "other-game", console: "xbox", name: "Halo" } },
        { id: 5, name: "UT2004.ISO", size: 2_995_322_880, more: 0, usable: true,
          what: { kind: "download", part: "disc", of: "ut2004", installs: true } },
        { id: 6, name: "xemu-0.8.141-macos-universal.zip", size: 21_510_838, more: 0, usable: true,
          what: { kind: "download", part: "emulator", of: "xemu", installs: false } },
        { id: 7, name: "wine-stable-11.0_1-macos-x64.tar.xz", size: 185_303_032, more: 0, usable: true,
          what: { kind: "download", part: "wine", of: "Wine", installs: false } },
        { id: 8, name: "scph10000.bin", size: 4_194_304, more: 0, usable: true,
          what: { kind: "system", file: "playstation2-bios" }, note: { kind: "from-japan" } },
        { id: 9, name: "OldUnreal-UTPatch469e-Windows-x86.zip", size: 106_165_760, more: 0, usable: false,
          what: { kind: "download", part: "patch", of: "ut99", installs: false }, note: { kind: "other-system", systems: ["windows"] } },
        { id: 10, name: "OldUnreal-UTPatch469d-macOS.dmg", size: 98_100_000, more: 0, usable: false,
          what: { kind: "unknown" }, note: { kind: "other-version", wanted: "OldUnreal-UTPatch469e-macOS.dmg" } },
        { id: 11, name: "UNREAL_GOLD.ISO", size: 512_000_000, more: 0, usable: false,
          what: { kind: "unknown" }, note: { kind: "changed", wanted: "UNREAL_GOLD.ISO" } },
        { id: 12, name: "Urlaub 2019.jpg", size: 3_400_000, more: 0, usable: false, what: { kind: "unknown" } },
        { id: 13, name: "readme.txt", size: 11, more: 0, usable: false, what: { kind: "unknown" } },
        { id: 14, name: "meta.xml", size: 8008, more: 0, usable: false, what: { kind: "unknown" } },
        { id: 15, name: "notes.sqlite", size: 48128, more: 0, usable: false, what: { kind: "unknown" } },
      ];
/** ?free=2 for a disk with two gigabytes left. */
const FREE = Number(wishes.get("free") ?? 67) * 1024 ** 3;

export async function callAndFollow<T, P>(
  command: string,
  args: Record<string, unknown>,
  onProgress: (progress: P) => void,
): Promise<T> {
  if (command === "mod_fetch") {
    const { entry, sha1 } = args["order"] as { entry: ModEntry; sha1: string | null };
    const tell = (now: ModProgress) => onProgress(now as P);
    stoppedMods.delete(entry.page);
    for (let i = 0; i <= 30; i += 1) {
      tell(i < 2 ? { step: "ask", done: 0, total: 0 } : { step: i < 26 ? "load" : "unpack", done: i * 1_600_000, total: 48_200_000 });
      await wait(120);
      if (stoppedMods.has(entry.page)) throw { code: "install-cancelled", message: "recorded stop" };
    }
    const id = sha1 ?? entry.page;
    library.mods.push({ ...asMod(entry, args["game"] as string, true), id });
    return { id, conflicts: [] } as T;
  }
  if (command === "server_files_fetch") {
    const address = args["address"] as string;
    stoppedMods.delete(address);
    for (let done = 0; done <= 34_300_000; done += 700_000) {
      onProgress({ done, total: 34_300_000 } as P);
      await wait(120);
      if (stoppedMods.has(address)) return 0 as T;
    }
    filesCame = true;
    return 0 as T;
  }
  if (command === "demo_fetch") {
    // Of the two files a demo lacks here, the map is found and the other is not.
    const key = args["key"] as string;
    stoppedMods.delete(key);
    for (let done = 0; done <= 6_400_000 && !stoppedMods.has(key); done += 800_000) {
      onProgress({ done, total: 6_400_000 } as P);
      await wait(120);
    }
    return { names: ["MorphTex.utx"], looked: true } as T;
  }
  if (command === "make_ready") {
    // ?wine: the game moves to another Wine first.
    for (let at = 0; wishes.has("wine") && at <= 1000 && !stopped.delete(args["game"] as string); at += 20) {
      onProgress({ step: at < 500 ? "load-wine" : at < 620 ? "unpack" : "set-up-wine", done: at, total: 1000, overall: at } as P);
      await wait(120);
    }
    return undefined as T;
  }
  if (command === "follow_window") {
    const [notch, title] = [Number(wishes.get("notch") ?? 0), Number(wishes.get("title") ?? 0)];
    onProgress({ kind: "window", fullscreen: wishes.has("full"), notch, title } as P);
    if (wishes.has("leave")) setTimeout(() => onProgress({ kind: "ask-to-leave" } as P), 2500);
    // ?disc=ut2003 as if its first disc went in, then the second, once asked for.
    if (wishes.has("disc")) setTimeout(() => ((inDrive = 1), onProgress({ kind: "disc" } as P)), 1000);
    nextDisc = () => setTimeout(() => ((inDrive = 2), onProgress({ kind: "disc" } as P)), 4000);
    if (wishes.has("drop")) setTimeout(() => onProgress({ kind: "files-dropped" } as P), 1500);
    return undefined as T;
  }
  if (command === "read_disc") {
    for (let part = 1; part <= 20; part += 1) {
      await wait(120);
      onProgress({ step: "unpack", total: 0, done: 0, overall: part * 50 } as P);
    }
    const last = inDrive === 2;
    inDrive = 0;
    if (!last) nextDisc();
    const all = { mods: [], games: [args["game"]], titles: [], added: [], kept: 0, nothing: [], remembered: 0, patches: [], recordings: [] };
    return (last ? { brought: all } : { next: 2 }) as T;
  }
  if (command === "look_dropped") {
    const names = ["Unreal II CD1.iso", "PS2 Sammlung.7z", "scph39001.bin", "CTF-BT-Pack.zip", "UT2004 DVD.iso", "Urlaub 2019.jpg"];
    const slow = wishes.has("slowlook") ? 12 : 1;
    for (let file = 0; file < names.length; file += 1) {
      for (let part = 0; part < 5 * slow; part += 1) {
        await wait(60);
        const overall = Math.floor(((file + part / (5 * slow)) * 1000) / names.length);
        onProgress({ file: file + 1, files: names.length, name: names[file], overall } as P);
      }
    }
    return FINDS.map((find) => ({ needs: 0, ...find })) as T;
  }
  if (command === "bring_dropped") {
    for (let part = 1; part <= 20; part += 1) {
      await wait(120);
      onProgress({ step: "unpack", total: 0, done: 0, overall: part * 50 } as P);
    }
    brought.add("ps2");
    return { mods: [], games: wishes.has("setup") ? ["unreal2"] : [], titles: ["ps2"], added: [["ut99", 29]], kept: 2, nothing: [], remembered: 3, patches: [], recordings: [["ut99", 1]] } as T;
  }
  const game = args["game"] as string;
  stopped.delete(game);
  if (wishes.has("setup")) return undefined as T;
  const steps = [
    ["load-patch", 98_947_266, 100], ["check", 98_947_266, 110],
    ["load-data", 649_633_792, 780], ["check", 649_633_792, 800],
    ["unpack", 0, 890], ["maps", 60, 990], ["finish", 1, 1000],
  ] as const;
  let overall = 0;
  for (const [step, total, end] of steps) {
    const from = overall;
    for (let part = 1; part <= 20; part += 1) {
      await wait(step === "load-data" ? 250 : 60);
      if (stopped.has(game)) throw { code: "install-cancelled", message: "recorded" };
      overall = Math.round(from + ((end - from) * part) / 20);
      onProgress({ step, total, done: Math.round((total * part) / 20), overall } as P);
    }
  }
  added.push(game);
  return undefined as T;
}

export const artAddress = (name: string): string => `/${name}`;
