// SPDX-License-Identifier: GPL-3.0-only

// Takes the place of src/core/bridge.ts in `npm run preview-browser`: shows
// the interface in a normal browser, with answers recorded from the core.
// Never part of the app. Extra words in the address change the answers:
// ?os=linux, ?test, ?no-art, ?own-disc, ?fail, ?damaged, ?lang=pl, ?installed=ut99,ut2004
// and #servers or another page at the end.

import type { GameEnd, Offer, Settings, Start, Style, Styles, Tuning } from "../src/core/types.ts";
import * as servers from "./servers.ts";
import recorded from "./start.json" with { type: "json" };

const wishes = new URLSearchParams(location.search);
const pictures = Object.keys(import.meta.glob("../../assets/app-art/**/*.{jpg,webp}")).map((path) =>
  path.replace("../../assets/app-art/", ""),
);
const start = recorded as unknown as Start;
const settings: Settings = {
  version: 1,
  language: wishes.get("lang"),
  interface: wishes.has("last") ? { "start-screen": "last", "last-game": wishes.get("last") } : {},
};

const wait = (time: number) => new Promise((done) => setTimeout(done, time));
const stopped = new Set<string>();
const added: string[] = [];
let running: Promise<GameEnd> | null = null;

const offer = (change: Partial<Offer>): Offer => ({
  renderers: ["direct3d11", "direct3d9", "opengl"],
  hd_textures: false, frame_limit: true, headphones: true, raw_mouse: true, large_hud: true, hd_ready: false,
  tuning: {
    widescreen: true, hd_textures: false, renderer: null, frame_limit: 240, vsync: false,
    raw_mouse: true, fast_net: true, headphones: null, music: true, large_hud: true,
  },
  ...change,
});
const styles: Styles = {
  profile: { name: null, team: null },
  last: { ut99: "remastered" },
  games: {
    ut2004: offer({}),
    ut99: offer({ hd_textures: true, hd_ready: wishes.has("hd") }),
    unreal: offer({ hd_textures: true }),
  },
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
        server_games: ["unreal", "ut99", "ut2004"],
        installs: os === "macos",
        ...(wishes.has("damaged") && {
          settings_problem: { code: "settings-damaged", message: "recorded problem" },
        }),
      } as T;
    }
    case "set_setting":
      return settings as T;
    case "diagnostics_report":
      return recorded as T;
    case "third_party_licenses":
      return "Recorded list of licenses\n".repeat(80) as T;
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
    case "installed_games":
      return [...(wishes.get("installed")?.split(",") ?? []), ...added].map((id) => ({
        game: id, version: "469e", complete: true, running: false,
        extras: id === "unreal" ? ["napali"] : id === "unreal2" && wishes.has("xmp") ? ["xmp"] : [],
      })) as T;
    case "install_plan":
      if (game === "ut2004") {
        const disc = { name: "Unreal Tournament 2004 ECE, DVD", from: "files.oldunreal.net", size: 2_995_322_880 };
        return {
          game, space: 9_145_181_821, terms: "Epic Games Terms of Service",
          download: 61_235_839 + (wishes.has("own-disc") ? 0 : 2_995_322_880),
          files: [
            { name: "OldUnreal-UT2004Patch3374-macOS.dmg", from: "github.com", size: 61_235_839 },
            ...(wishes.has("own-disc") ? [] : [disc]),
          ],
          ...(wishes.has("own-disc") && { own_disc: disc }),
        } as T;
      }
      return {
        game, download: 748_581_058, space: 1_946_310_750, terms: "Epic Games Terms of Service",
        files: [
          { name: "OldUnreal-UTPatch469e-macOS.dmg", from: "github.com", size: 98_947_266 },
          { name: "Unreal Tournament GOTY, disc 1", from: "archive.org", size: 649_633_792 },
        ],
      } as T;
    case "choose_disc":
      return "UT2004.ISO" as T;
    case "choose_own":
      return true as T;
    case "take_dropped":
      return null as T;
    case "styles":
      return styles as T;
    case "set_style":
      styles.last[game] = args["style"] as Style;
      return undefined as T;
    case "set_tuning":
      styles.games[game]!.tuning = args["tuning"] as Tuning;
      return undefined as T;
    case "cancel_install":
      stopped.add(game);
      return undefined as T;
    case "play":
      if (args["server"]) servers.joined(game, args["server"] as string);
      running = wait(6000).then(() => ({ game, seconds: 6, clean: true }));
      return undefined as T;
    case "wait_for_game":
      return (await running) as T;
    default:
      return undefined as T;
  }
}

export async function callAndFollow<T, P>(
  command: string,
  args: Record<string, unknown>,
  onProgress: (progress: P) => void,
): Promise<T> {
  if (command === "follow_window") {
    const [notch, title] = [Number(wishes.get("notch") ?? 0), Number(wishes.get("title") ?? 0)];
    onProgress({ kind: "window", fullscreen: wishes.has("full"), notch, title } as P);
    if (wishes.has("leave")) setTimeout(() => onProgress({ kind: "ask-to-leave" } as P), 2500);
    return undefined as T;
  }
  const game = args["game"] as string;
  stopped.delete(game);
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
