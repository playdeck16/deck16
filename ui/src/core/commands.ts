// SPDX-License-Identifier: GPL-3.0-only

// Every question the interface can ask, one function each.

import { call, callAndFollow } from "./bridge.ts";
import type {
  Answer, ErrorInfo, GameEnd, InstallPlan, InstallProgress, Installed, News, SavedServers, Screen, ServerList, Settings, Start, Visit,
} from "./types.ts";

export const start = () => call<Start>("start");

/** Hears from now on what the app says without being asked. */
export const followWindow = (heard: (news: News) => void) =>
  callAndFollow<void, News>("follow_window", {}, heard, "news");

export const setFullscreen = (full: boolean) => call<void>("set_fullscreen", { full });

/** Moves the window with the mouse. To be called while a button is held. */
export const dragWindow = () => call<void>("drag_window");

/** Brings the running game back to the front. */
export const returnToGame = () => call<boolean>("return_to_game");

/** Ends the running game. */
export const endGame = () => call<void>("end_game");

export const setSetting = (key: string, value: string | null) =>
  call<Settings>("set_setting", { key, value });

export const diagnosticsReport = () => call<unknown>("diagnostics_report");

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

export const installedGames = () => call<Installed[]>("installed_games");

export const installPlan = (game: string) => call<InstallPlan>("install_plan", { game });

/** Lets the user choose an image of the original disc. Answers with its name. */
export const chooseDisc = (game: string, prompt: string) =>
  call<string | null>("choose_disc", { game, prompt });

/** Answers when the game is installed. */
export const install = (game: string, onProgress: (progress: InstallProgress) => void) =>
  callAndFollow<Installed, InstallProgress>("install", { game }, onProgress);

export const cancelInstall = (game: string) => call<void>("cancel_install", { game });

export const play = (game: string, server: string | null, watch: boolean, screen: Screen | null) =>
  call<void>("play", { game, server, watch, screen });

/** Answers when the game Deck16 started has ended. */
export const waitForGame = () => call<GameEnd | null>("wait_for_game");

/** Whatever was thrown, as an error with a code. */
export function asErrorInfo(thrown: unknown): ErrorInfo {
  if (typeof thrown === "object" && thrown !== null && "code" in thrown && "message" in thrown) {
    return thrown as ErrorInfo;
  }
  return { code: "", message: String(thrown) };
}
