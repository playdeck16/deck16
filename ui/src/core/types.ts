// SPDX-License-Identifier: GPL-3.0-only

// The shapes the core sends, as far as the interface uses them. The core
// defines them (crates/core/src/api.rs, catalog/overview.rs, settings.rs).

export type Os = "macos" | "windows" | "linux" | "unknown";

export interface ErrorInfo {
  code: string;
  message: string;
  details?: string[];
}

export interface BuildInfo {
  app_id: string;
  app_version: string;
  /** The number of a build that is only handed round to be tried. */
  test_build?: string;
  os: Os;
  arch: string;
  profile: string;
  accepts_test_key: boolean;
}

export interface CatalogStatus {
  source: "bundled" | "stored";
  sequence: number;
  published: string;
  older_than_accepted: boolean;
  notes: { code: string; cause?: string; message: string }[];
}

export interface GameBuild {
  version: string;
  version_name: string;
  released: string;
  size: number;
  emulated: boolean;
  tested: boolean;
  min_os_version?: string;
}

export interface GameOverview {
  id: string;
  name: string;
  edition?: string;
  maintainer: string;
  stability: "stable" | "testing" | "unknown";
  available: boolean;
  reason?: string;
  build?: GameBuild;
  /** The user has to bring the original game along. */
  own_disc: boolean;
  systems: { os: Os; offered: boolean }[];
}

/** How a game opens. */
export type Screen = "fullscreen" | "window";

/** The two ways to play a game: as it came, or made for today. */
export type Style = "original" | "remastered";

export type Renderer = "metal" | "direct3d11" | "direct3d9" | "vulkan" | "opengl";

/** What the user chose for "Remastered", for one game. */
/** How much a game shows: as it is, everything, or what matches are played with. */
export type Effects = "standard" | "full" | "clear";

export interface Tuning {
  widescreen: boolean;
  hd_textures: boolean;
  renderer: Renderer | null;
  frame_limit: number | null;
  vsync: boolean;
  raw_mouse: boolean;
  fast_net: boolean;
  headphones: boolean | null;
  music: boolean;
  large_hud: boolean;
  effects: Effects;
}

/** What can be chosen for a game here, and what is chosen. */
export interface Offer {
  renderers: Renderer[];
  hd_textures: boolean;
  frame_limit: boolean;
  headphones: boolean;
  raw_mouse: boolean;
  large_hud: boolean;
  tuning: Tuning;
  hd_ready: boolean;
  /** How large the better textures are that Deck16 can fetch by itself. */
  hd_fetched: number | null;
  hd_removable: boolean;
  /** Finer ones made by players, which have to be loaded with the browser. */
  hd_packs: readonly HdPack[];
}

export interface HdPack {
  /** The name of its page. */
  link: string;
  size: number;
  light: boolean;
}

/** What the folder for downloads says about a pack. */
export type PackSearch = "nothing" | "coming" | "damaged" | "found";

export interface Profile {
  name: string | null;
  team: number | null;
}

export interface Styles {
  profile: Profile;
  /** How each game was started last. */
  last: Record<string, Style>;
  games: Record<string, Offer>;
}

export interface Settings {
  version: number;
  language: string | null;
  /** Missing as long as the user has not decided. */
  screen?: Screen;
  /** Missing as long as nobody has said: then Deck16 looks. */
  daily_versions?: boolean;
  interface: Record<string, unknown>;
}

export interface Start {
  build: BuildInfo;
  catalog: CatalogStatus;
  machine: { os: Os; arch: string; games: GameOverview[] };
  settings: Settings;
  settings_problem?: ErrorInfo;
  art: string[];
  /** The games whose servers can be listed. */
  server_games: string[];
  consoles: ConsoleTitle[];
  /** A Deck16 newer than this one, if the list of versions knows of one. */
  newer_version?: string;
  /** Whether Deck16 can install games on this system. */
  installs: boolean;
  /** The pictures are drawn by what is built into the processor. */
  modest_graphics: boolean;
  /** The interface is drawn without the graphics card, and nothing in it
   *  has a back. */
  flat: boolean;
  /** How well the versions run on this system, as far as they were tried. */
  ratings: Rated[];
}

/** Defined in crates/core/src/ratings.rs. */
export interface Rated {
  title: string;
  rating: "perfect" | "great" | "playable" | "not-recommended";
  in_match: boolean;
  /** Given by judgement, no match of it was measured here. */
  judged: boolean;
  /** About the port of a console title, not about its emulator. */
  port: boolean;
  note?: "console-speed" | "translated" | "falls-over" | "may-fall-over" | "large-maps";
  recommended: boolean;
}

// ------------------------------------------------- servers, installed games
// Defined in crates/core/src/servers and play.rs.

export interface Server {
  /** `ip:port`, or `name:port` for one typed in. Identifies the server. */
  address: string;
  name: string;
  map: string;
  map_title?: string;
  mode: string;
  country: string;
  players: number;
  max_players: number;
  hosted?: Hosted;
}

/** A match somebody opened in a hub of the pre-alpha. */
export interface Hosted {
  /** The address of the hub. */
  hub: string;
  state: "waiting" | "running" | "over";
  /** The points of the teams, such as `3:2`, or empty. */
  score: string;
  netcode_plus: boolean;
}

export interface ServerList {
  game: string;
  servers: Server[];
  /** Who the servers are from, as they are to be named. */
  sources: string[];
  /** Seconds since 1970, null if there never was a list. */
  fetched: number | null;
  next: number;
  problem?: ErrorInfo;
}

/** A part of a server name in one colour. */
export interface Piece {
  text: string;
  colour?: string;
}

export interface Facts {
  name: string;
  name_pieces: Piece[];
  map: string;
  map_title: string;
  mode: string;
  players: number | null;
  max_players: number | null;
  version: string | null;
  password: boolean | null;
}

export interface Answer {
  address: string;
  ping: number | null;
  facts?: Facts;
}

export interface Player {
  name: string;
  score: number;
  ping: number | null;
  team: number | null;
  /** Played by the computer. */
  bot: boolean;
}

export interface Visit {
  address: string;
  ping: number;
  facts: Facts;
  players: Player[];
  mutators: string[];
  time_limit: number | null;
  score_limit: number | null;
}

export interface SavedServer {
  address: string;
  name: string;
  /** Its address was typed in. */
  by_hand?: boolean;
}

export interface SavedServers {
  favourites: SavedServer[];
  recent: SavedServer[];
  /** The last addresses typed in, newest first. */
  typed: SavedServer[];
}

/** What came of an address the user typed in. */
export interface Entered {
  /** How the server is called from now on. */
  address: string;
  saved: SavedServers;
}

export interface Installed {
  game: string;
  version?: string;
  /** False if the maps are missing. */
  complete: boolean;
  running: boolean;
  /** The game asks for a key and has none yet. */
  needs_key?: boolean;
  /** Its key can be typed in Deck16, also another one than before. */
  takes_key?: boolean;
  /** What else can be started that belongs to the game. */
  extras?: Extra[];
  /** A newer patch that the user brought. */
  tried?: { version: string; used: boolean };
}

// Defined in crates/core/src/emulator.

export type SystemFile = "xbox-boot-rom" | "xbox-bios" | "playstation2-bios" | "dreamcast-bios";
export type Console = "xbox" | "xbox360" | "playstation2" | "playstation3" | "dreamcast";

/** What one thing among the dropped ones is. Defined in crates/core/src/dropped.rs. */
export type What =
  | { kind: "game"; game: string; sure: boolean }
  | { kind: "textures"; game: string }
  | { kind: "additions"; game: string; maps: number; files: number; installed: boolean }
  | { kind: "console-game"; title: string; console: Console }
  | { kind: "system"; file: SystemFile }
  | { kind: "trial"; title: string; version: string }
  | { kind: "newer-patch"; game: string; version: string; installed: boolean }
  | { kind: "recording"; game: string; sure: boolean; map: string | null; missing: string[]; installed: boolean; there: boolean }
  | { kind: "disc" }
  | { kind: "other-game"; console: Console; name: string }
  | { kind: "download"; part: "patch" | "disc" | "emulator" | "wine" | "online" | "library"; of: string; installs: boolean }
  | { kind: "unknown" };

/** What is wrong with a find, where Deck16 can tell. */
export type FindNote =
  | { kind: "other-version"; wanted: string }
  | { kind: "changed"; wanted: string }
  | { kind: "other-system"; systems: ("macos" | "windows" | "linux")[] }
  | { kind: "from-japan" }
  | { kind: "crack" }
  | { kind: "closed" }
  | { kind: "setup"; maker: string }
  | { kind: "program" }
  | { kind: "broken" }
  | { kind: "damaged" }
  | { kind: "nothing" }
  | { kind: "solid" }
  | { kind: "sealed"; ending: string }
  | { kind: "needs-xmp" }
  | { kind: "not-for"; game: string }
  | { kind: "whose-recording"; games: string[] };

/** What removing a game would take away. */
export interface RemovalPlan {
  game: string;
  places: string[];
  frees_keeping: number;
  frees_all: number;
  /** Files of the user that belong to it and stay where they are. */
  stays?: string[];
}

/** One thing among the dropped ones. */
export interface Find {
  id: number;
  name: string;
  /** The archive it is in. */
  inside?: string;
  size: number;
  /** Further files that belong to it. */
  more: number;
  what: What;
  /** Deck16 can do something with it here. */
  usable: boolean;
  note?: FindNote;
  /** The other game it can be meant for just as well: the user says which. */
  or?: string;
  /** Another copy of a game that is in the list as well. */
  copy?: boolean;
  /** Where it goes. Without one it stays where it is. */
  target?: string;
  /** The bytes that have to be free for bringing it; an estimate for games. */
  needs: number;
  /** Its bytes if it is for a console and on another drive, and can be copied. */
  copies?: number;
  /** What it needs besides, fetched once for all finds that need it. */
  with?: { name: string; bytes: number };
}

/** What became of the dropped things the user chose. */
export interface Brought {
  /** Games that are now to be installed from them. */
  games: string[];
  titles: string[];
  /** How many maps and the like went into which game. */
  added: [string, number][];
  kept: number;
  nothing: string[];
  /** Files Deck16 will use from where they are and not fetch. */
  remembered: number;
  /** Games with a newer patch now, and which. */
  patches: [string, string][];
  /** What went into the library of mods. */
  mods: BroughtMod[];
  /** How many recorded matches went to which game. */
  recordings: [string, number][];
}

/** The disc in the drive, with a game that can be brought here. */
export interface InsertedDisc {
  game: string;
  /** Which one of several, if it says so. */
  number?: number;
  way: "files" | "image" | "catalog";
  /** Discs of this game that are read already. */
  read: number;
}

/** What reading a disc came to. */
export interface DiscRead {
  /** Everything is there: this is to be set up now. */
  brought?: Brought;
  /** The disc that is wanted next. Without it and without `brought`, only
   *  the user knows whether there is another. */
  next?: number;
}

/** A mod of the user's own that is in the library now. */
export interface BroughtMod {
  game: string;
  id: string;
  name: string;
  /** It was not there before, so undoing means removing it. */
  fresh: boolean;
  /** It is in the game. If not, another is in its way or the game runs. */
  on: boolean;
  /** The packages it was made with that are nowhere to be seen. */
  needs: string[];
}

/** A title for a console and what it needs before it can be played. */
export interface ConsoleTitle {
  title: string;
  /** The program that runs it. */
  emulator: string;
  /** The name of the user's file with the game. */
  game?: string;
  files: [SystemFile, boolean][];
  /** The emulator is set up. */
  ready: boolean;
  /** A port that is built already, but before Deck16 improved it: setting it
   *  up builds it once more. */
  again?: boolean;
  /** The port in use is the build from before: the improved one could not be
   *  made on this machine. */
  kept?: boolean;
  /** The port comes ready to run: nothing is built, and its settings are in
   *  the game's own menu. */
  finished?: boolean;
  /** Setting up also fetches the console's system software from its maker. */
  system_software?: boolean;
  /** The key that opens the emulator's own menu while the game runs. */
  menu_key?: string;
  /** It runs as a port for Windows, built from the user's disc. */
  port?: boolean;
  /** The other way to play it, which the user may try instead. */
  also?: string;
  /** Another release of its port that the user brought. */
  tried?: { tested: string; version: string; ready: boolean; used: boolean };
  /** The older build of its port that stayed beside a newer release. */
  former?: { version: string; newer: string; used: boolean };
  /** How finely it is drawn can be chosen. */
  levels: boolean;
  /** What is chosen; nothing where the player set it in the game itself. */
  level?: ConsolePicture;
  /** The way it is played here takes a controller and nothing else. */
  needs_pad?: boolean;
}

/** The lines of the console, those of a computer, or those of a 4K screen. */
export type ConsolePicture = "original" | "balanced" | "maximum";

export type Extra = "napali" | "xmp";

export interface WindowState {
  fullscreen: boolean;
  /** Height at the top that the camera interrupts. */
  notch: number;
  /** Height at the top with the system's window buttons on the content. */
  title: number;
}

/** What the app says without being asked. */
/** A button of the controller, as Deck16's own questions use it. */
export type PadButton = "up" | "down" | "left" | "right" | "confirm" | "back";

export type News = ({ kind: "window" } & WindowState) | { kind: "ask-to-leave" } | { kind: "pad"; button: PadButton } | { kind: "sound" } | { kind: "files-over" } | { kind: "files-gone" } | { kind: "files-dropped" } | { kind: "disc" };

export interface GameEnd {
  game: string;
  seconds: number;
  clean: boolean;
  /** It fell over with a program that was just brought up to date. */
  back?: VersionOffer;
  /** It fell over right at its start, and this draws it next time. */
  drawn_by?: Renderer;
  /** The next start goes without the graphics level. */
  plain?: boolean;
  /** It fell over, and its saves from before this start are still there. */
  saves?: boolean;
  /** The demo it was to show, where it was left so soon that its picture
   *  may have stayed black. */
  again?: string;
}

/** How much room Deck16's own folder takes, in bytes. */
export interface Storage {
  all: number;
  /** Fetched and not in use: it can go. */
  spare: number;
}

/** An emulator or a Wine on this machine, and the version that runs. */
export interface ComponentState {
  id: string;
  name: string;
  version: string;
  newest: string;
  /** The other version on the disk. */
  previous?: string;
  /** The user went back from the newest one. */
  back: boolean;
  /** The newest one has not been fetched yet. */
  waiting: boolean;
}

export interface VersionOffer {
  id: string;
  name: string;
  from: string;
  to: string;
}

// ------------------------------------------------------------- installing
// Defined in crates/core/src/install.

export type InstallStep = "load-patch" | "load-data" | "load-emulator" | "load-wine" | "set-up-wine" | "load-port" | "build-port" | "check" | "unpack" | "maps" | "finish";

export interface InstallProgress {
  step: InstallStep;
  done: number;
  /** 0 if it cannot be told. */
  total: number;
  /** Out of 1000, over all steps. */
  overall: number;
}

/** How far the look at dropped files is. */
export interface Looking {
  /** The file it is at, counted from 1, and how many there are. */
  file: number;
  files: number;
  name: string;
  /** Out of 1000. */
  overall: number;
}

export interface InstallPlan {
  game: string;
  files: { name: string; part: "patch" | "data"; from: string; size: number }[];
  /** Bytes still to be fetched. */
  download: number;
  /** Bytes that have to be free on the disk. */
  space: number;
  /** Bytes the game takes once it is installed and the downloads are gone. */
  installed: number;
  terms: string;
  /** The original disc the user has to bring along. */
  own_disc?: { name: string; size: number };
}

// ------------------------------------------------------------------- mods
// Defined in crates/core/src/mods.

export type ModKind = "gametype" | "mutator" | "map" | "pack" | "skin" | "model" | "voice";

/** One thing in the Unreal Archive. */
export interface ModEntry {
  /** Its page there, which names it here as well. */
  page: string;
  name: string;
  kind: ModKind;
  author: string;
  /** `2002-09`, or only a year, or nothing. */
  date: string;
  description: string;
  /** Under `vault/mods/` of the pictures. */
  picture?: string;
  /** The game it is for, where a search went over all games. */
  game?: string;
  /** Its page on the site it comes from. */
  link?: string;
  /** That site. */
  source?: "unrealarchive" | "utcc" | "gamebanana" | "moddb";
}

export interface ModsFound {
  total: number;
  entries: ModEntry[];
}

export interface ModWish {
  game: string;
  kind: ModKind | null;
  words: string;
  offset: number;
  limit: number;
  /** Another kind that belongs to it. */
  also?: ModKind | null;
}

export interface ModDownload {
  title: string;
  file: string;
  size: number;
  sha1: string;
  files: { name: string; size: string }[];
  /** Packages it needs and does not bring along. */
  needs: string[];
}

export interface ModDetails {
  page: string;
  /** The best one first. */
  downloads: ModDownload[];
  pictures: string[];
}

/** A mod in the library. */
export interface Mod extends ModEntry {
  id: string;
  game: string;
  file: string;
  on: boolean;
  size: number;
  /** How many files go to which folder of the game. */
  folders: Record<string, number>;
  maps: string[];
  /** The map a story of several begins on. */
  begins: string | null;
  /** Files it does without, because the game keeps its own. */
  kept: string[];
  /** Packages that are nowhere to be found. */
  needs: string[];
  /** Programs of it that Deck16 leaves out. */
  programs: string[];
  /** It is started as a game of its own. */
  own_start: boolean;
  /** On, but not all of its files are in the game any more. */
  broken: boolean;
  readme: boolean;
}

/** A mod that brings packages others lack. */
/** Something a server plays with; `from` says where it can be had. */
export interface ForServer {
  name: string;
  map: boolean;
  there: boolean;
  from: ModBringer | null;
}

/** What the game lacks of the files a server names itself. */
export interface ServerFiles {
  /** How many the server names, those of the game included. */
  all: number;
  missing: { name: string; size: number }[];
  /** Whether they can be fetched beforehand. If not, only the game gets them. */
  can_fetch: boolean;
}

export interface ServerFilesProgress {
  done: number;
  total: number;
}

export interface ModBringer {
  entry: ModEntry;
  sha1: string;
  size: number;
  packages: string[];
}

export interface ModSet {
  game: string;
  name: string;
  mods: string[];
}

export interface ModLibrary {
  mods: Mod[];
  sets: ModSet[];
}

export interface ModProgress {
  step: "ask" | "load" | "unpack" | "place";
  done: number;
  /** 0 if it cannot be told. */
  total: number;
}

export interface ModOutcome {
  id: string;
  /** Not empty: it is still off, because of these. */
  conflicts: { id: string; name: string; files: string[] }[];
}

/** A record made of a game's music, to be had elsewhere. */
export interface Album {
  title: string;
  by: string;
  link: string;
}

/** One piece of a game's music. */
export interface Track {
  title: string;
  composer?: string;
  /** Who made it is not certain. */
  uncertain?: boolean;
  /** Present when it can be played from the user's own installation. */
  number?: number;
  /** A tracker module, or a recording. */
  kind?: "module" | "stream";
  /** Recordings played one after the other, if more than one. */
  parts?: number;
}

/** What there is of a game's music, and what of it is here. */
export interface Soundtrack {
  game: string;
  intro: string;
  installed: boolean;
  tracks: Track[];
  albums: Album[];
}
