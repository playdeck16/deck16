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
}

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
  /** Whether Deck16 can install games on this system. */
  installs: boolean;
}

// ------------------------------------------------- servers, installed games
// Defined in crates/core/src/servers and play.rs.

export interface Server {
  /** `ip:port`, identifies the server. */
  address: string;
  name: string;
  map: string;
  map_title?: string;
  mode: string;
  country: string;
  players: number;
  max_players: number;
}

export interface ServerList {
  game: string;
  servers: Server[];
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
}

export interface SavedServers {
  favourites: SavedServer[];
  recent: SavedServer[];
}

export interface Installed {
  game: string;
  version?: string;
  /** False if the maps are missing. */
  complete: boolean;
  running: boolean;
  /** What else can be started that belongs to the game. */
  extras?: Extra[];
}

export type Extra = "napali" | "xmp";

export interface WindowState {
  fullscreen: boolean;
  /** Height at the top that the camera interrupts. */
  notch: number;
  /** Height at the top with the system's window buttons on the content. */
  title: number;
}

/** What the app says without being asked. */
export type News = ({ kind: "window" } & WindowState) | { kind: "ask-to-leave" } | { kind: "files-over" } | { kind: "files-gone" } | { kind: "files-dropped" };

export interface GameEnd {
  game: string;
  seconds: number;
  clean: boolean;
}

// ------------------------------------------------------------- installing
// Defined in crates/core/src/install.

export type InstallStep = "load-patch" | "load-data" | "check" | "unpack" | "maps" | "finish";

export interface InstallProgress {
  step: InstallStep;
  done: number;
  /** 0 if it cannot be told. */
  total: number;
  /** Out of 1000, over all steps. */
  overall: number;
}

export interface InstallPlan {
  game: string;
  files: { name: string; from: string; size: number }[];
  /** Bytes still to be fetched. */
  download: number;
  /** Bytes that have to be free on the disk. */
  space: number;
  terms: string;
  /** The original disc the user has to bring along. */
  own_disc?: { name: string; size: number };
}
