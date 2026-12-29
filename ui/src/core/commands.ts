// SPDX-License-Identifier: GPL-3.0-only

// Every question the interface can ask, one function each.

import { call, callAndFollow } from "./bridge.ts";
import type {
  RemovalPlan,
  Answer, Brought, ComponentState, ConsolePicture, ConsoleTitle, DiscRead, Entered, ErrorInfo, GameEnd, InsertedDisc, InstallPlan, InstallProgress, Installed, News, PackSearch, Profile, SavedServers, Screen, ServerFiles, ServerFilesProgress, ServerList, Storage,
  Extra, Find, Looking, ForServer, ModBringer, ModDetails, ModEntry, ModLibrary, ModOutcome, ModProgress, ModsFound, ModWish,
  Settings, Soundtrack, Start, Style, Styles, Tuning, Visit,
} from "./types.ts";

export const start = () => call<Start>("start");

/** Hears from now on what the app says without being asked. */
export const followWindow = (heard: (news: News) => void) =>
  callAndFollow<void, News>("follow_window", {}, heard, "news");

export const setFullscreen = (full: boolean) => call<void>("set_fullscreen", { full });

/**
 * Says that the first picture is put together. The window was out of sight
 * until now, and comes with it; later calls change nothing.
 */
export const windowReady = (): void => void call<void>("window_ready").catch(() => {});

/** Moves the window with the mouse. To be called while a button is held. */
export const dragWindow = () => call<void>("drag_window");

/** Brings the running game back to the front. */
export const returnToGame = () => call<boolean>("return_to_game");

/** Ends the running game. */
export const endGame = () => call<void>("end_game");

export const setSetting = (key: string, value: string | null) =>
  call<Settings>("set_setting", { key, value });

export const diagnosticsReport = () => call<unknown>("diagnostics_report");

/** Writes the same into a file and shows it in its folder. */
export const saveReport = () => call<void>("save_report");

/** The graphics cards and their drivers; none where that is not known. */
export const graphicsCards = () => call<GraphicsCard[]>("graphics_cards");

export interface GraphicsCard {
  name: string;
  driver: string;
  date: string | null;
  /** Windows makes do without the maker's driver, or it is years old. */
  advice: "missing" | "old" | null;
}

export const thirdPartyLicenses = () => call<string>("third_party_licenses");

/** Opens a page from the app's fixed list in the user's browser. */
export const openLink = (name: string) => call<void>("open_link", { name });

export const reportProblem = (message: string) => call<void>("report_problem", { message });

/** The server list of a game; a new one if it is time for that. */
export const serverList = (game: string) => call<ServerList>("server_list", { game });

/** The last server list, without any connection. */
export const storedServers = (game: string) => call<ServerList>("stored_servers", { game });

/** The most servers the core asks in one go. */
export const PING_AT_ONCE = 20;

export const pingServers = (game: string, addresses: string[]) =>
  call<Answer[]>("ping_servers", { game, addresses });

export const visitServer = (game: string, address: string) =>
  call<Visit>("visit_server", { game, address });

export const quickServer = (game: string) => call<Visit>("quick_server", { game });

export const savedServers = (game: string) => call<SavedServers>("saved_servers", { game });

export const setFavourite = (game: string, address: string, favourite: boolean) =>
  call<SavedServers>("set_favourite", { game, address, favourite });

/** Takes an address the user typed in, and asks the server there for its name. */
export const enterServer = (game: string, typed: string) => call<Entered>("enter_server", { game, typed });

export const forgetServer = (game: string, address: string) =>
  call<SavedServers>("forget_server", { game, address });

export const installedGames = () => call<Installed[]>("installed_games");

export const installPlan = (game: string) => call<InstallPlan>("install_plan", { game });

/** Lets the user choose an image of the original disc. Answers with its name. */
export const chooseDisc = (game: string, prompt: string) =>
  call<string | null>("choose_disc", { game, prompt });

/** Lets the user choose their own discs or archives; they count as dropped then. */
/** What removing a game would take away; fails if Deck16 did not install it. */
export const removalPlan = (game: string) => call<RemovalPlan>("removal_plan", { game });

/** Takes a game off the machine; answers with the bytes that became free. */
export const removeHdTextures = (game: string) => call<number>("remove_hd_textures", { game });
/** Looks for a pack in the folder for downloads; a found one can be installed. */
export const findPack = (game: string, link: string) => call<PackSearch>("find_pack", { game, link });
export const removeGame = (game: string, keepSettings: boolean) =>
  call<number>("remove_game", { game, keepSettings });

/** The emulators and Wines on this machine, with the version that runs. */
export const components = () => call<ComponentState[]>("components");

/** Goes back to the version before the newest one, or forward again. */
export const chooseVersion = (id: string, back: boolean) =>
  call<ComponentState[]>("choose_version", { id, back });
/** The saves from before the last start, or those of now again. */
export const takeFormerSaves = (game: string) => call<void>("take_former_saves", { game });

export const chooseOwn = (prompt: string) => call<boolean>("choose_own", { prompt });

/** Everything in what was dropped onto the window. Changes nothing. */
export const lookDropped = (inView: string | null, onPage: boolean, onProgress: (now: Looking) => void) =>
  callAndFollow<Find[], Looking>("look_dropped", { inView, onPage }, onProgress);

/** Puts the chosen finds where they belong. `games`: for which game some of
 *  them are, where the files leave that open. */
export const bringDropped = (
  chosen: number[], games: [number, string][], copy: boolean, onProgress: (progress: InstallProgress) => void,
) => callAndFollow<Brought, InstallProgress>("bring_dropped", { chosen, games, copy }, onProgress);

/** Ends the look at dropped files, or the work with them. */
export const cancelDropped = () => call<void>("cancel_dropped");

/** The disc in the drive, if it has a game that can be brought here. */
export const insertedDisc = () => call<InsertedDisc | null>("inserted_disc");

/** Reads the disc of a game that is in the drive. */
export const readDisc = (game: string, onProgress: (progress: InstallProgress) => void) =>
  callAndFollow<DiscRead, InstallProgress>("read_disc", { game }, onProgress);

/** There is no further disc. */
export const finishDiscs = (game: string) => call<Brought>("finish_discs", { game });

/** Stops the reading of discs and takes away what was read. */
export const dropDiscs = (game: string) => call<void>("drop_discs", { game });

/** The titles for consoles that can be played here. */
export const consoles = () => call<ConsoleTitle[]>("consoles");

/** Plays a title that has a port with the port, or with its emulator. */
export const chooseConsoleWay = (title: string, port: boolean) =>
  call<void>("choose_console_way", { title, port });
export const chooseTried = (title: string, tried: boolean) =>
  call<void>("choose_tried", { title, tried });
export const chooseFormer = (title: string, former: boolean) =>
  call<void>("choose_former", { title, former });
export const removeTried = (title: string) => call<void>("remove_tried", { title });
export const chooseConsolePicture = (title: string, picture: ConsolePicture) =>
  call<void>("choose_console_picture", { title, picture });

/** Lets the user choose files for a console. They count as dropped then. */
export const chooseConsole = (prompt: string) => call<boolean>("choose_console", { prompt });
/** The bytes free on the disk where Deck16 keeps its things, if known. */
export const freeSpace = () => call<number | null>("free_space");
/** How much room Deck16's own folder takes, and how much of it can go. */
export const storage = () => call<Storage>("storage");
/** Removes what was fetched and is not in use. Answers like `storage`. */
export const clearStorage = () => call<Storage>("clear_storage");
/** Shows the user's game for a console in the file manager of the system. */
export const showGame = (game: string) => call<void>("show_game", { game });

/** Answers when the game is installed, or with null when its own setup is open. */
export const install = (game: string, onProgress: (progress: InstallProgress) => void) =>
  callAndFollow<Installed | null, InstallProgress>("install", { game }, onProgress);

/** Answers when a game can be started. Progress comes only if something has
 *  to be done first, and only once. */
export const makeReady = (game: string, onProgress: (progress: InstallProgress) => void) =>
  callAndFollow<void, InstallProgress>("make_ready", { game }, onProgress);

export const cancelInstall = (game: string) => call<void>("cancel_install", { game });

/** Whether the setup of a game is still at work. */
export const setupOpen = (game: string) => call<boolean>("setup_open", { game });

/** Brings the window of that setup to the front. */
export const showSetup = (game: string) => call<boolean>("show_setup", { game });

/** Writes down the key of a game. False: it cannot be one. */
/** Whether Deck16 can take the key of a game that is still on its way. */
export const takesKey = (game: string) => call<boolean>("takes_key", { game });
export const setKey = (game: string, key: string) => call<boolean>("set_key", { game, key });

export const styles = () => call<Styles>("styles");

export const setStyle = (game: string, style: Style) => call<void>("set_style", { game, style });

export const setTuning = (game: string, tuning: Tuning) => call<void>("set_tuning", { game, tuning });

export const setProfile = (profile: Profile) => call<void>("set_profile", { profile });

/** How a match with bots is played. */
export interface Rules {
  /** null is as many as the map is made for. */
  bots: number | null;
  skill: number;
  /** null is what the game takes by itself, 0 is no end. */
  goal: number | null;
  time: number | null;
  mutators: boolean;
}

export interface Beginning {
  map: string;
  mode?: string;
  rules?: Rules;
}

/** What a match can be started with, and how it was played last. */
export interface QuickStart {
  modes: {
    id: string;
    name: string;
    maps: string[];
    /** Whether it ends at a number of points or after some minutes. */
    ends: boolean;
    goal: number | null;
    time: number | null;
  }[];
  mode: string | null;
  /** The map played last, if it is still there. */
  map: string | null;
  bots: number | null;
  most_bots: number;
  fits_map: boolean;
  skill: number;
  mutators: string[];
  use_mutators: boolean;
}

/** What a game begins with: a map, or a mod that is a game of its own. */
export interface First {
  /** For a server that asks for one. */
  password?: string;
  map?: Beginning;
  own?: string;
  /** A recorded match to watch. */
  demo?: string;
  /** Count its pictures in a scene that is always the same. */
  measure?: boolean;
  /** Mouse and keyboard straight from the devices, where the game can. */
  rawInput?: boolean;
  /** The game may open the microphone, for its voice chat. */
  voiceChat?: boolean;
}

/** Answers with the mutators that were left out this time because something
 *  they need is missing. */
export const play = (
  game: string, server: string | null, watch: boolean, screen: Screen | null, style: Style,
  extra: Extra | null, { rawInput = false, voiceChat = false, ...first }: First = {},
) => call<string[]>("play", { game, server, how: { watch, screen, style, extra, raw_input: rawInput, voice_chat: voiceChat, ...first } });

/** Answers when the game Deck16 started has ended. */
export const waitForGame = () => call<GameEnd | null>("wait_for_game");

/** Asks the Unreal Archive. */
export const modsSearch = (wish: ModWish) => call<ModsFound>("mods_search", { wish });

/** What came to the archive last. */
export const modsNews = (game: string) => call<ModEntry[]>("mods_news", { game });

/** The mods that bring these packages; what none is known for is left out. */
export const serverNeeds = (game: string, map: string, mutators: readonly string[]) =>
  call<ForServer[]>("server_needs", { game, map, mutators });
/** The files a server names itself, `null` if it cannot be asked. */
export const serverFiles = (game: string, address: string, map: string) =>
  call<ServerFiles | null>("server_files", { game, address, map });
/** Fetches those that are missing. Answers how many did not come. */
export const serverFilesFetch = (
  game: string, address: string, map: string, onProgress: (progress: ServerFilesProgress) => void,
) => callAndFollow<number, ServerFilesProgress>("server_files_fetch", { game, address, map }, onProgress);
export const modsBringing = (game: string, packages: string[]) =>
  call<ModBringer[]>("mods_bringing", { game, packages });
export const modDetails = (game: string, page: string) => call<ModDetails>("mod_details", { game, page });

/** Brings NetcodePlus up to date; answers with its name if it was. */
export const modsRefresh = () => call<string | null>("mods_refresh");

export const modsLibrary = () => call<ModLibrary>("mods_library");

/** Fetches a mod into the library and switches it on if that can be. */
export const modFetch = (
  game: string, entry: ModEntry, sha1: string | null, onProgress: (progress: ModProgress) => void,
) => callAndFollow<ModOutcome, ModProgress>("mod_fetch", { game, order: { entry, sha1 } }, onProgress);

/** Stops a mod by its page, or the files of a server by its address. */
export const cancelMod = (page: string) => call<void>("cancel_mod", { page });

/** `replace`: those it cannot be on with go off. */
export const modSwitch = (game: string, id: string, on: boolean, replace: boolean) =>
  call<ModOutcome>("mod_switch", { game, id, on, replace });

/** The packages a start on this map, of this mod as a game of its own, or
 *  with neither in the menu of the game, would look for in vain. */
export const modLacks = (game: string, id: string | null, map: Beginning | null) =>
  call<string[]>("mod_lacks", { game, id, map });

export const modRemove = (game: string, id: string) => call<void>("mod_remove", { game, id });

export const modReadme = (id: string) => call<string | null>("mod_readme", { id });

/** A set remembers what is on. Using none of them switches everything off. */
export const modsSet = (game: string, name: string | null, what: "keep" | "use" | "drop") =>
  call<void>("mods_set", { game, name, what });

/** Opens the page of a mod at the Unreal Archive in the browser. */
export const openModPage = (page: string) => call<void>("open_mod_page", { page });

/** Whatever was thrown, as an error with a code. */
export function asErrorInfo(thrown: unknown): ErrorInfo {
  if (typeof thrown === "object" && thrown !== null && "code" in thrown && "message" in thrown) {
    return thrown as ErrorInfo;
  }
  return { code: "", message: String(thrown) };
}
export const windowAction = (action: "minimize" | "close") => call<void>("window_action", { action });
export const warmPictures = (names: string[]) => call<void>("warm_pictures", { names });

/** A button of a controller, by its place. */
export type PadControl =
  | "south" | "east" | "west" | "north"
  | "left-shoulder" | "right-shoulder" | "left-trigger" | "right-trigger"
  | "back" | "start" | "left-stick" | "right-stick"
  | "dpad-up" | "dpad-down" | "dpad-left" | "dpad-right";

/** How a controller is laid out: for a place the game expects, the button pressed instead. */
export interface PadProfile {
  buttons: Partial<Record<PadControl, PadControl>>;
  invertLook: boolean;
  /** How fast the right stick looks around, in percent. `null`: as Deck16 lays it out. */
  lookSpeed: number | null;
}

export interface PadProfiles {
  all: PadProfile;
  games: Record<string, PadProfile>;
}

export interface ConnectedPad {
  name: string;
  kind: "playstation" | "nintendo" | "xbox";
}

export const controls = () => call<PadProfiles>("controls");
/** Without `game` for everything; without `profile` back to how controllers come. */
export const setControls = (game: string | null, profile: PadProfile | null) =>
  call<PadProfiles>("set_controls", { game, profile });
export const pads = () => call<ConnectedPad[]>("pads");
/** The next button pressed on a controller, or null after a few seconds. */
export const padPress = () => call<PadControl | null>("pad_press");

/** How fast a game ran in its scene. */
export interface Measured {
  /** In seconds since 1970. */
  time: number;
  remastered: boolean;
  /** Pictures per second, and the same for the slowest hundredth. */
  average: number;
  low: number;
}

/** What was measured of a game, the newest first. `null` where that is not possible. */
export const measured = (game: string) => call<Measured[] | null>("measured", { game });

/** A match recorded in a game. */
export interface Demo {
  name: string;
  size: number;
  /** In seconds since 1970. */
  time: number;
  playable: boolean;
}

/** What a match with bots can be started with, null for a game without. */
export const quickStart = (game: string) => call<QuickStart | null>("quick_start", { game });

export const demos = (game: string) => call<Demo[] | null>("demos", { game });
export const showDemo = (game: string, name: string) => call<void>("show_demo", { game, name });
/** The key a game records a match with, where a key is the way to it;
 *  `null` for a game without, and where no key is left for it. */
export const demoKey = (game: string) => call<string | null>("demo_key", { game });
/** The files a recorded match was made with that the game does not have:
 *  without them the game cannot show it. `null` if it is not there. */
export const demoLacks = (game: string, name: string) => call<string[] | null>("demo_lacks", { game, name });
/** What a recorded match lacks after it was looked for. */
export interface DemoLacking {
  names: string[];
  /** Whether there is a place the files were looked for at. */
  looked: boolean;
}
/** Looks for the files a recorded match lacks and fetches those that are
 *  found. Answers with what it lacks after that; stopped by `cancelMod(key)`. */
export const demoFetch = (
  game: string, name: string, key: string, onProgress: (progress: ServerFilesProgress) => void,
) => callAndFollow<DemoLacking, ServerFilesProgress>("demo_fetch", { game, name, key }, onProgress);
/** Answers with the name it has now. */
export const renameDemo = (game: string, name: string, to: string) => call<string>("rename_demo", { game, name, to });
/** Into the wastebasket of the system, from where it can be taken back. */
export const trashDemo = (game: string, name: string) => call<void>("trash_demo", { game, name });

/** The exact choices for one game; `null` leaves it to the game. */
export interface FineChoice {
  /** Degrees from the left edge of the picture to the right. */
  view: number | null;
  pace: "screen" | "free" | null;
  /** The games ask servers for as little as they did when they were new. */
  slowLine: boolean;
  /** The game records every match by itself. */
  record: boolean;
  /** As the game itself counts it. A chosen way for a full turn goes before it. */
  sensitivity: number | null;
  invert: boolean | null;
  /** How loud, in percent. */
  music: number | null;
  effects: number | null;
  voice: number | null;
  sync: boolean | null;
  fps: boolean | null;
  /** The size of the picture on the full screen, null for that of the screen. */
  size: [number, number] | null;
  /** How much is drawn, in the games without the two styles. */
  level: "balanced" | "maximum" | "competitive" | null;
  quickMaps: boolean;
}

/** What the games call the same thing, for those that can be told. */
export type Loud = "music" | "effects" | "voice";

export interface Fine {
  /** The same in every game; `turn` in centimetres. */
  mouse: { turn: number | null; dpi: number; straight: boolean };
  /** What the player is called in every game without an account. */
  player: string | null;
  games: Record<string, FineChoice>;
}

export interface FineView extends Fine {
  can: Record<string, {
    view: [number, number] | null; pace: boolean; line: boolean; straight: boolean; turn: boolean; record: boolean;
    sensitivity: [number, number] | null; invert: boolean; music: boolean; effects: boolean; voice: boolean;
    sync: boolean; show_fps: boolean; fps_at_first: boolean; size: boolean; level: boolean; quick_maps: boolean; name: boolean; steady: number | null;
  }>;
  /** What the game is set to by itself, where it says so. */
  now: {
    sensitivity: number | null; music: number | null; effects: number | null; voice: number | null;
    invert: boolean | null; sync: boolean | null; name: string | null;
  };
  /** The pictures a second of the screen Deck16 is on. */
  hertz: number | null;
  /** The game keeps to that by itself. */
  held: boolean;
  /** The size of the picture without a choice. */
  screen: [number, number] | null;
}

export const fine = (game: string | null = null) => call<FineView>("fine", { game });
/** Answers what was kept, held to what makes sense. */
export const setFine = (fine: Fine) => call<Fine>("set_fine", { fine });

/** A settings file of a game that can be changed by hand. */
export interface ExpertFile {
  name: string;
  path: string;
  kind: string;
  /** Earlier versions there are to go back to. */
  saved: number;
}

export const expertFiles = (game: string) => call<ExpertFile[]>("expert_files", { game });
export const expertRead = (game: string, path: string) => call<string>("expert_read", { game, path });
/** What the file says in a fresh game; null if the game does not bring that. */
export const expertUsual = (game: string, path: string) => call<string | null>("expert_usual", { game, path });
export const expertSave = (game: string, path: string, text: string) =>
  call<void>("expert_save", { game, path, text });
export const expertRestore = (game: string, path: string) => call<void>("expert_restore", { game, path });
/** Shows the file where it is, or opens it in the editor of the system. */
export const expertOpen = (game: string, path: string, edit: boolean) =>
  call<void>("expert_open", { game, path, edit });

/** Whether mods can be searched in all games at once. */
export const modsEverywhere = () => call<boolean>("mods_everywhere");

/** The music of a game, with what of it can be played here; null if
 *  Deck16 knows none. */
export const soundtrack = (game: string) => call<Soundtrack | null>("soundtrack", { game });
/** Whether the start screen's title can be played; fetches it once first. */
export const startTheme = () => call<boolean>("start_theme");
