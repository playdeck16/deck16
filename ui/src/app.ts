// SPDX-License-Identifier: GPL-3.0-only

// What every part of the interface shares: the state, the texts, the
// pictures and the few things that can be done. Views get this object and
// nothing else, so each of them can be replaced on its own.

import { artAddress } from "./core/bridge.ts";
import * as commands from "./core/commands.ts";
import { type Preferences, readPreferences, SETTING } from "./core/preferences.ts";
import { Store } from "./core/store.ts";
import type { Start } from "./core/types.ts";
import { type Edition, type Game, listGames } from "./data/games.ts";
import { loadLanguage, pickLanguage, type TextKey, type Translator } from "./i18n/index.ts";
import { toast } from "./components/toast.ts";

/** The pages of the window. The carousel covers everything else. */
export type Page = "carousel" | "play" | "servers" | "mods" | "vault" | "settings";

export interface State extends Preferences {
  page: Page;
  /** The id of the chosen game. */
  game: string;
  i18n: Translator;
}

export class App {
  readonly start: Start;
  readonly games: Game[];
  readonly store: Store<State>;
  readonly #art: ReadonlySet<string>;

  constructor(start: Start, i18n: Translator) {
    this.start = start;
    this.games = listGames(start.machine);
    this.#art = new Set(start.art);
    const preferences = readPreferences(start.settings, start.build.os);
    const last = this.games.find((game) => game.id === preferences.lastGame);
    const first = this.games.find((game) => game.id === "ut99") ?? this.games[0]!;
    const direct = preferences.startScreen === "last" && last !== undefined;
    this.store = new Store<State>({
      ...preferences,
      page: direct ? "play" : "carousel",
      game: (direct ? last : first).id,
      i18n,
    });
  }

  get state(): Readonly<State> {
    return this.store.state;
  }

  text(key: TextKey, values?: Record<string, string | number>): string {
    return this.state.i18n.text(key, values);
  }

  get hasArt(): boolean {
    return this.#art.size > 0;
  }

  /** The address of a picture, or null if it is not there. */
  picture(name: string | undefined): string | null {
    return name !== undefined && this.#art.has(name) ? artAddress(name) : null;
  }

  get game(): Game {
    return this.games.find((game) => game.id === this.state.game) ?? this.games[0]!;
  }

  edition(game: Game): Edition {
    const wanted = this.state.boxes[game.id];
    return game.look.editions.find((edition) => edition.id === wanted) ?? game.look.editions[0];
  }

  editionTitle(edition: Edition): string {
    return typeof edition.title === "string" ? edition.title : this.text(edition.title.text);
  }

  editionOrigin(edition: Edition): string {
    return [edition.year, edition.region && this.text(edition.region)].filter(Boolean).join(" · ");
  }

  // ------------------------------------------------------------- actions

  go(page: Page): void {
    this.store.set({ page });
  }

  choose(game: string, page?: Page): void {
    const changed = game !== this.state.lastGame;
    this.store.set({ game, lastGame: game, ...(page && { page }) });
    if (changed) void this.#save(SETTING.lastGame, game);
  }

  setEffects(effects: State["effects"]): void {
    this.store.set({ effects });
    void this.#save(SETTING.effects, effects);
  }

  setStartScreen(startScreen: State["startScreen"]): void {
    this.store.set({ startScreen });
    void this.#save(SETTING.startScreen, startScreen);
  }

  setBox(game: string, edition: string): void {
    this.store.set({ boxes: { ...this.state.boxes, [game]: edition } });
    void this.#save(SETTING.box(game), edition);
  }

  async setLanguage(language: string | null): Promise<void> {
    const i18n = await loadLanguage(pickLanguage([language, ...navigator.languages]));
    this.store.set({ language, i18n });
    await this.#save(SETTING.language, language);
  }

  async openLink(name: string): Promise<void> {
    try {
      await commands.openLink(name);
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
  }

  /** A sentence for whatever went wrong. */
  errorText(thrown: unknown): string {
    const { code } = commands.asErrorInfo(thrown);
    return this.state.i18n.code("error", code) ?? this.text("error.unknown");
  }

  async #save(key: string, value: string | null): Promise<void> {
    try {
      await commands.setSetting(key, value);
    } catch (thrown) {
      toast(`${this.errorText(thrown)} ${this.text("settings.notSaved")}`);
    }
  }
}
