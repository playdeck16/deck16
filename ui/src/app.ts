// SPDX-License-Identifier: GPL-3.0-only

// What every part of the interface shares: the state, the texts, the
// pictures and the few things that can be done. Views get this object and
// nothing else, so each of them can be replaced on its own.

import { artAddress } from "./core/bridge.ts";
import * as commands from "./core/commands.ts";
import { type Preferences, readPreferences, SETTING } from "./core/preferences.ts";
import { Store } from "./core/store.ts";
import type { InstallProgress, Installed, Start } from "./core/types.ts";
import { type Edition, type Game, listGames } from "./data/games.ts";
import { loadLanguage, pickLanguage, type TextKey, type Translator } from "./i18n/index.ts";
import { askScreen } from "./components/screen.ts";
import { toast } from "./components/toast.ts";

/** The pages of the window. The carousel covers everything else. */
export type Page = "carousel" | "play" | "servers" | "mods" | "vault" | "settings";

export interface State extends Preferences {
  page: Page;
  /** The id of the chosen game. */
  game: string;
  i18n: Translator;
  /** The games found on this computer, by id. */
  installed: Readonly<Record<string, Installed>>;
  /** The id of a game that is open right now. Deck16 keeps still then. */
  playing: string | null;
  /** The installation that is running, and how far it is. */
  installing: ({ game: string; stopping?: boolean } & Partial<InstallProgress>) | null;
}

/** A game that ends sooner than this did not really start. */
const TOO_SHORT = 15;

const PAGES: readonly string[] = ["carousel", "play", "servers", "mods", "vault", "settings"];

export class App {
  readonly start: Start;
  readonly games: Game[];
  readonly store: Store<State>;
  readonly #art: ReadonlySet<string>;
  /** Waiting for the end of a game started from here. */
  #waiting = false;

  constructor(start: Start, i18n: Translator) {
    this.start = start;
    this.games = listGames(start.machine);
    this.#art = new Set(start.art);
    const preferences = readPreferences(start.settings, start.build.os);
    const last = this.games.find((game) => game.id === preferences.lastGame);
    const first = this.games.find((game) => game.id === "ut99") ?? this.games[0]!;
    const direct = preferences.startScreen === "last" && last !== undefined;
    // Only development builds open the window with a page in the address.
    const asked = location.hash.slice(1);
    this.store = new Store<State>({
      ...preferences,
      page: PAGES.includes(asked) ? (asked as Page) : direct ? "play" : "carousel",
      game: (direct ? last : first).id,
      i18n,
      installed: {},
      playing: null,
      installing: null,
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

  /** How games open from now on; null asks before each start. */
  setScreen(screen: State["screen"]): void {
    this.store.set({ screen });
    void this.#save(SETTING.screen, screen);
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

  /** Looks again which games are there and whether one is open. */
  async refreshInstalled(): Promise<void> {
    const found = await commands.installedGames();
    this.store.set({
      installed: Object.fromEntries(found.map((game) => [game.game, game])),
      ...(!this.#waiting && { playing: found.find((game) => game.running)?.game ?? null }),
    });
  }

  canPlay(game: string): boolean {
    return this.state.installed[game]?.complete === true && this.state.playing === null;
  }

  /** Starts a game, if wanted on a server, and waits for its end. */
  async play(game: string, server: string | null = null, watch = false): Promise<void> {
    if (!this.canPlay(game)) return;
    const name = this.games.find(({ id }) => id === game)?.name ?? game;
    const screen = this.state.screen ?? (await askScreen(this, name));
    // Meanwhile the question may have been closed or another game started.
    if (!screen || !this.canPlay(game)) return;
    this.#waiting = true;
    this.store.set({ playing: game });
    try {
      await commands.play(game, server, watch, screen);
      toast(this.text("game.starting", { game: name }));
      const end = await commands.waitForGame();
      if (end && !end.clean && end.seconds < TOO_SHORT) {
        toast(this.text("game.endedAtOnce", { game: name }));
      }
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
    this.#waiting = false;
    this.store.set({ playing: null });
    await this.refreshInstalled();
  }

  /** Installs a game and keeps `installing` up to date on the way. */
  async install(game: string): Promise<void> {
    if (this.state.installing) return;
    this.store.set({ installing: { game } });
    const name = this.games.find(({ id }) => id === game)?.name ?? game;
    try {
      await commands.install(game, (progress) => {
        const { installing } = this.state;
        if (installing) this.store.set({ installing: { ...installing, ...progress } });
      });
      toast(this.text("install.done", { game: name }));
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
    this.store.set({ installing: null });
    await this.refreshInstalled();
  }

  cancelInstall(): void {
    const { installing } = this.state;
    if (!installing) return;
    this.store.set({ installing: { ...installing, stopping: true } });
    void commands.cancelInstall();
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
