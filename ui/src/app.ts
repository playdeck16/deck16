// SPDX-License-Identifier: GPL-3.0-only

// What every part of the interface shares: the state, the texts, the
// pictures and the few things that can be done. Views get this object and
// nothing else, so each of them can be replaced on its own.

import { artAddress } from "./core/bridge.ts";
import * as commands from "./core/commands.ts";
import { type Preferences, readPreferences, SETTING } from "./core/preferences.ts";
import { type Finished, type Install, type Installs, inLine, nextInLine, toFront, without } from "./core/queue.ts";
import { Music } from "./core/music.ts";
import { Store } from "./core/store.ts";
import type { Brought, BroughtMod, ConsolePicture, ConsoleTitle, Extra, Installed, ModLibrary, ModProgress, Profile, Rated, Screen, Start, Style, Styles, Tuning, PackSearch } from "./core/types.ts";
import { COMING, COMING_GAMES } from "./data/coming.ts";
import { missedBy } from "./data/essentials.ts";
import { EXTRAS, type Edition, type Game, listGames } from "./data/games.ts";
import { nobodyBrings, partNames } from "./data/mods.ts";
import { isPort, listTitles, type Title } from "./data/titles.ts";
import { loadLanguage, pickLanguage, type TextKey, type Translator } from "./i18n/index.ts";
import type { Wanted } from "./components/place.ts";
import { softPicture } from "./components/backdrop.ts";
import { lowerCurtain } from "./components/curtain.ts";
import { PLAIN } from "./components/fine.ts";
import { showFinds } from "./components/finds.ts";
import { completeMods, tellMissing } from "./components/mod-parts.ts";
import { refreshMods } from "./components/mod-work.ts";
import { type Preset, RENDERERS } from "./components/remastered.ts";
import { hasHint, tellBefore } from "./components/before.ts";
import { askAgain } from "./components/demo-again.ts";
import { askKey } from "./components/key.ts";
import { askForPad, lacksPad } from "./components/pad-on.ts";
import { ratingOf } from "./components/rating.ts";
import { askScreen } from "./components/screen.ts";
import { offerFormerSaves, offerWayBack } from "./components/versions.ts";
import { toast } from "./components/toast.ts";

/** The pages of the window. The carousel covers everything else. */
export type Page = "carousel" | "play" | "servers" | "mods" | "music" | "vault" | "settings";

export interface State extends Preferences {
  page: Page;
  /** The id of the chosen game, in the version for one system. */
  game: string;
  i18n: Translator;
  /** The games found on this computer, by id. */
  installed: Readonly<Record<string, Installed>>;
  /** The titles for consoles that can be played here, by id. */
  consoles: Readonly<Record<string, ConsoleTitle>>;
  /** Titles on their way from the port to the emulator or back, and whether
   *  it is the port they go to. */
  turning: Readonly<Record<string, boolean>>;
  /** The id of a game that is open right now. Deck16 keeps still then. */
  playing: string | null;
  /** It was told to end, and has not yet. */
  leaving: boolean;
  /** The installations that are running or waiting, and how far they are. */
  installing: Installs;
  /** What became of the ones that ended since the line last was empty. */
  finished: readonly Finished[];
  /** "Original" and "Remastered", for the games that have both. */
  styles: Styles;
  /** The games that record their matches by themselves, as far as they can. */
  recording: Readonly<Record<string, boolean>>;
  /** How much is drawn, in the games without the two styles. */
  levels: Readonly<Record<string, Preset>>;
  /** Counts up when recorded matches were dropped: their lists are read anew. */
  demosBrought: number;
  /** The full server a free place is wanted on. */
  wanted: Wanted | null;
  /** What is in the library of mods, once somebody asked. */
  mods: ModLibrary | null;
  /** The mods that are on their way, by their page. */
  fetching: Readonly<Record<string, ModProgress>>;
  /** The packs of better textures that are awaited from the browser, by game. */
  awaited: Readonly<Record<string, { link: string; now: PackSearch }>>;
  /** Deck16 itself covers the whole screen. */
  fullscreen: boolean;
}

/** Nothing is left for the user to bring. */
/** The release the user brought is chosen, but was never set up. */
const waitsForTrial = (title: ConsoleTitle | undefined): boolean =>
  Boolean(title?.tried?.used && !title.tried.ready) && isComplete(title);

export const isComplete = (title: ConsoleTitle | undefined): boolean =>
  title?.game !== undefined && title.files.every(([, there]) => there);

const byTitle = (titles: ConsoleTitle[]) => Object.fromEntries(titles.map((title) => [title.title, title]));

const isSame = (one: unknown, other: unknown): boolean => JSON.stringify(one) === JSON.stringify(other);

/** A game that ends sooner than this did not really start. */
const TOO_SHORT = 15;

const MAX_FRIENDS = 100;

const PAGES: readonly string[] = ["carousel", "play", "servers", "mods", "music", "vault", "settings"];
/** The pages that are about the chosen game. Among the boxes of all games
 *  the one in the middle is chosen too, and that says less. */
const OF_GAME: readonly Page[] = ["play", "servers", "mods", "settings"];

/** From the best to the worst; what nobody has tried is before the worst. */
const RATINGS: readonly (Rated["rating"] | undefined)[] = ["perfect", "great", "playable", undefined, "not-recommended"];

export class App {
  readonly start: Start;
  /** Every game in every version: the catalog, and the titles for consoles. */
  readonly games: readonly Game[];
  /** The same, one entry per game. */
  readonly titles: readonly Title[];
  readonly store: Store<State>;
  readonly #art: ReadonlySet<string>;
  /** Waiting for the end of a game started from here. */
  #waiting = false;
  /** The music of the user's own games. */
  readonly music: Music;

  constructor(start: Start, i18n: Translator) {
    this.start = start;
    const catalog = listGames(start.machine);
    this.games = [...catalog, ...COMING_GAMES];
    this.titles = listTitles(catalog);
    this.#art = new Set(start.art);
    const preferences = readPreferences(start.settings, start.build.os);
    const stored = start.settings.interface;
    const volume = stored["music-volume"];
    this.music = new Music(typeof volume === "number" ? volume : 0.6, stored["music-muted"] === true);
    let saving = 0;
    let saved = [this.music.state.volume, this.music.state.muted] as const;
    this.music.subscribe(({ volume, muted }) => {
      if (volume === saved[0] && muted === saved[1]) return;
      saved = [volume, muted];
      clearTimeout(saving);
      // One after the other: the settings file is written whole each time.
      saving = window.setTimeout(async () => {
        await this.#save("interface.music-volume", String(Math.round(volume * 100) / 100));
        await this.#save("interface.music-muted", muted ? "true" : null);
      }, 500);
    });
    const last = this.games.find((game) => game.id === preferences.lastGame);
    const first = this.games.find((game) => game.id === "ut99") ?? this.games[0]!;
    const direct = preferences.startScreen === "last" && last !== undefined;
    const interrupted = preferences.interrupted.filter((id) => this.games.some((game) => game.id === id));
    // Only development builds open the window with a page in the address.
    const asked = location.hash.slice(1);
    this.store = new Store<State>({
      ...preferences,
      interrupted,
      page: PAGES.includes(asked) ? (asked as Page) : direct ? "play" : "carousel",
      game: (direct ? last : first).id,
      i18n,
      installed: {},
      consoles: byTitle(start.consoles),
      turning: {},
      playing: null,
      leaving: false,
      installing: {},
      finished: [],
      styles: { profile: { name: null, team: null }, last: {}, games: {} },
      recording: {},
      levels: {},
      demosBrought: 0,
      wanted: null,
      mods: null,
      fetching: {},
      awaited: {},
      fullscreen: false,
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

  /** The game the chosen version belongs to. */
  get title(): Title {
    return this.titles.find(({ versions }) => versions.includes(this.game)) ?? this.titles[0]!;
  }

  /** This version is on this computer, or everything it needs is. */
  has(game: string): boolean {
    return Boolean(this.state.installed[game]) || isComplete(this.state.consoles[game]);
  }

  /** The versions of a game, the one that runs best on this computer first
   *  and then down to those that hardly run. */
  byRating(title: Title): readonly [Game, ...Game[]] {
    const place = (game: Game) => {
      const rated = ratingOf(this, game);
      return rated?.recommended ? -1 : RATINGS.indexOf(rated?.rating);
    };
    const [first, ...rest] = [...title.versions].sort((a, b) => place(a) - place(b));
    return [first!, ...rest];
  }

  /** The version a game opens with: the best of those that are here, and
   *  without any the best there is. */
  entrance(title: Title): Game {
    const versions = this.byRating(title);
    return versions.find(({ id }) => this.has(id)) ?? versions[0];
  }

  nameOf(id: string): string {
    return this.games.find((game) => game.id === id)?.name ?? id;
  }

  /** With the console where the name alone is not enough. */
  fullNameOf(id: string): string {
    const console = COMING[id]?.platform;
    return console ? `${this.nameOf(id)} (${console})` : this.nameOf(id);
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

  /** Whether Deck16's page is asked once a day for newer versions. */
  setDailyVersions(dailyVersions: boolean): void {
    this.store.set({ dailyVersions });
    void this.#save(SETTING.dailyVersions, dailyVersions ? "on" : "off");
  }

  /** How games open from now on; null asks before each start. */
  setScreen(screen: State["screen"]): void {
    this.store.set({ screen });
    void this.#save(SETTING.screen, screen);
  }

  /** How one game opens: its own way, or null for the way of all others. */
  screenOf(game: string): State["screen"] {
    return this.state.gameScreens[game] ?? this.state.screen;
  }

  setGameScreen(game: string, screen: State["screen"]): void {
    const gameScreens = { ...this.state.gameScreens };
    if (screen) gameScreens[game] = screen;
    else delete gameScreens[game];
    this.store.set({ gameScreens });
    void this.#save(SETTING.gameScreen(game), screen);
  }

  setVoiceChat(game: string, on: boolean): void {
    const voiceChat = { ...this.state.voiceChat };
    if (on) voiceChat[game] = true;
    else delete voiceChat[game];
    this.store.set({ voiceChat });
    void this.#save(SETTING.voiceChat(game), on ? "true" : null);
  }

  setRawInput(game: string, on: boolean): void {
    const rawInput = { ...this.state.rawInput };
    if (on) rawInput[game] = true;
    else delete rawInput[game];
    this.store.set({ rawInput });
    void this.#save(SETTING.rawInput(game), on ? "true" : null);
  }

  setBox(game: string, edition: string): void {
    this.store.set({ boxes: { ...this.state.boxes, [game]: edition } });
    void this.#save(SETTING.box(game), edition);
  }

  isFriend(player: string): boolean {
    return this.state.friends.includes(player);
  }

  setFriend(player: string, friend: boolean): void {
    const others = this.state.friends.filter((name) => name !== player);
    // The newest are kept if there are ever too many.
    const friends = friend ? [...others, player].slice(-MAX_FRIENDS) : others;
    this.store.set({ friends });
    void this.#save(SETTING.friends, JSON.stringify(friends));
  }

  async setLanguage(language: string | null): Promise<void> {
    const i18n = await loadLanguage(pickLanguage([language, ...navigator.languages]), this.start.build.os);
    this.store.set({ language, i18n });
    await this.#save(SETTING.language, language);
  }

  /** Looks again which games are there and whether one is open. */
  async refreshInstalled(): Promise<void> {
    const asked = ++this.#asked;
    const [found, consoles] = await Promise.all([commands.installedGames(), commands.consoles()]);
    this.#heardOf(asked, consoles, found);
    // Looking through the music of all games takes long: only when one came
    // or went.
    const there = Object.keys(this.state.installed).sort().join(" ");
    if (there === this.#heard) return;
    this.#heard = there;
    await this.music.refresh();
  }

  /** The games the music player knows of. */
  #heard: string | null = null;

  /** Looks again how the titles for consoles stand, and at nothing else. */
  async #refreshConsoles(): Promise<void> {
    const asked = ++this.#asked;
    this.#heardOf(asked, await commands.consoles());
  }

  /** Counts the questions for what is there: a slow answer to an old one
   *  must not undo what a newer one said. */
  #asked = 0;
  readonly #answered = { found: 0, consoles: 0 };
  #found: readonly Installed[] = [];

  /** Takes an answer in. What is as it was stays the very same, so that
   *  nothing is drawn anew for it, least of all under the mouse. */
  #heardOf(asked: number, consoles: ConsoleTitle[], found?: Installed[]): void {
    const newer = found !== undefined && asked > this.#answered.found;
    if (newer) {
      this.#answered.found = asked;
      this.#found = found;
    }
    let titles = Object.values(this.state.consoles);
    if (asked > this.#answered.consoles) {
      this.#answered.consoles = asked;
      titles = consoles;
    }
    const playable = titles.filter((title) => title.ready && isComplete(title));
    const now = {
      installed: Object.fromEntries([
        ...this.#found.map((game) => [game.game, game] as const),
        ...playable.map(({ title }) => [title, { game: title, complete: true, running: false }] as const),
      ]),
      consoles: byTitle(titles),
    };
    const { state } = this;
    this.store.set({
      ...(!isSame(now.installed, state.installed) && { installed: now.installed }),
      ...(!isSame(now.consoles, state.consoles) && { consoles: now.consoles }),
      ...(newer && !this.#waiting && { playing: this.#found.find((game) => game.running)?.game ?? null }),
    });
    this.#watchOther();
  }

  /** A game that was not started from here says nothing when it ends: while
   *  one runs, Deck16 looks now and then, or nothing could be played. */
  #watchOther(): void {
    clearTimeout(this.#looksAgain);
    if (this.state.playing === null || this.#waiting) return;
    this.#looksAgain = setTimeout(() => {
      if (this.state.playing === null || this.#waiting) return;
      void this.refreshInstalled().catch(() => this.#watchOther());
    }, 3000);
  }
  #looksAgain: ReturnType<typeof setTimeout> | undefined;

  /** The running game was started from here, so it can be ended from here. */
  get holdsGame(): boolean {
    return this.state.playing !== null && this.#waiting;
  }

  canPlay(game: string): boolean {
    // Not while it is being built or added to: its files are not whole then.
    return this.state.installed[game]?.complete === true && this.state.playing === null && !this.state.installing[game];
  }

  /** Whether it can go to a server now. Those of Unreal II are of XMP. */
  canVisit(game: string): boolean {
    return this.canPlay(game) && this.hasServerPart(game);
  }

  /** Whether what plays on servers is here, once the game is. */
  hasServerPart(game: string): boolean {
    return game !== "unreal2" || this.state.installed[game]?.extras?.includes("xmp") === true;
  }

  /** Starts a game, if wanted on a server, and waits for its end. `first`
   *  can be a mod that is a game of its own; `called` is its name then.
   *  `chosen`: how it opens, where that was answered already. */
  async play(
    game: string, server: string | null = null, watch = false, extra: Extra | null = null,
    first: commands.First = {}, called?: string, chosen?: Screen,
  ): Promise<void> {
    if (server && game === "unreal2") extra = "xmp";
    // A second click while the first is still at its questions starts nothing.
    if (!this.canPlay(game) || this.#asking) return;
    this.#asking = true;
    try {
      if (this.state.installed[game]?.needs_key && !(await askKey(this, game))) return;
      // What UT4's says is about playing online; a map of one's own is not,
      // nor is a demo.
      // UT3's is about its key, which Deck16 has already where it asks for it.
      const apart =
        (game === "ut4" && (first.map !== undefined || first.demo !== undefined)) ||
        (game === "ut3" && this.state.installed[game]?.takes_key === true);
      if (hasHint(game) && !apart && !this.#hinted.has(game) && !this.start.settings.interface[`hint-${game}`]) {
        if (!(await tellBefore(this, game))) return;
        this.#hinted.add(game);
        void this.#save(SETTING.hint(game), "true");
      }
      // Without it nothing in such a game can be pressed.
      if ((await lacksPad(this, game)) && !(await askForPad(this, called ?? this.nameOf(game)))) return;
      // On a server, in a demo or a measurement nothing of it is played.
      const elsewhere = server || extra || first.demo || first.measure;
      if (!elsewhere && !(await completeMods(this, game, first))) return;
    } finally {
      this.#asking = false;
    }
    const name = called ?? (extra ? EXTRAS[extra] : this.nameOf(game));
    // From a full screen straight to a full screen.
    const screen = chosen
      ?? (this.state.fullscreen ? "fullscreen" : (this.screenOf(game) ?? (await askScreen(this, name))));
    // Meanwhile the question may have been closed or another game started.
    if (!screen || !this.canPlay(game)) return;
    this.#waiting = true;
    this.store.set({ playing: game });
    // The game brings its own music.
    this.music.pause();
    // What is not the game itself has no logo here; the game's would be wrong.
    const look = this.games.find((known) => known.id === game)?.look;
    const logo = extra || called ? null : this.picture(look?.logo);
    const { lift, tell } = lowerCurtain(this, name, logo, softPicture(this, look?.backdrop), this.#wayOut());
    try {
      await commands.makeReady(game, (progress) => tell(progress, () => void commands.cancelInstall(game)));
    } catch (thrown) {
      // It starts as it did before, and the next start tries again.
      if ((thrown as { code?: string }).code !== "install-cancelled") toast(this.text("game.newWineFailed", { game: name }));
    }
    tell(null);
    // The demo the game was to show and may not have shown.
    let again: string | undefined;
    try {
      const rawInput = this.state.rawInput[game] === true;
      const voiceChat = this.state.voiceChat[game] === true;
      const without = await commands.play(
        game, server, watch, screen, this.styleOf(game), extra, { ...first, rawInput, voiceChat },
      );
      toast(without.length > 0
        ? this.text("game.startingWithout", { game: name, names: without.join(", ") })
        : this.text("game.starting", { game: name }));
      const end = await commands.waitForGame();
      if (end?.back) {
        offerWayBack(this, name, end.back);
      } else if (end?.saves) {
        offerFormerSaves(this, game, name);
      } else if (end?.plain) {
        toast(this.text("game.plainNext", { game: name }));
      } else if (end?.drawn_by) {
        toast(this.text("game.otherRenderer", { game: name, renderer: RENDERERS[end.drawn_by] }));
        await this.refreshStyles();
      } else if (end && !end.clean && end.seconds < TOO_SHORT) {
        toast(this.text("game.endedAtOnce", { game: name }));
      }
      again = end?.again;
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
    lift();
    this.#waiting = false;
    this.store.set({ playing: null, leaving: false });
    await this.refreshInstalled();
    // Once more, opened the same way, without asking for that again.
    if (again !== undefined && (await askAgain(this, name))) {
      await this.play(game, server, watch, extra, { ...first, demo: again }, called, screen);
    }
  }

  /** A question before a start is open. */
  #asking = false;

  /** The games whose hint was told in this run. */
  readonly #hinted = new Set<string>();

  /** How to get out of a game again, told at the first three starts. */
  #wayOut(): string | undefined {
    const { settings } = this.start;
    const told = Number(settings.interface["way-out"] ?? 0) + this.#told;
    if (told >= 3) return undefined;
    this.#told += 1;
    void this.#save(SETTING.wayOut, String(told + 1));
    return this.wayOut;
  }

  /** The keys and buttons that lead out of a game. */
  get wayOut(): string {
    const keys = this.start.build.os === "macos" ? "⌘Q" : this.text("game.wayOutKeys");
    return this.text("game.wayOut", { keys });
  }

  /** How often that was in this run. */
  #told = 0;

  /** How a game is played next. */
  styleOf(game: string): Style {
    const { last, games } = this.state.styles;
    return games[game] ? (last[game] ?? "original") : "original";
  }

  setStyle(game: string, style: Style): void {
    const { styles } = this.state;
    this.store.set({ styles: { ...styles, last: { ...styles.last, [game]: style } } });
    void this.#keep(commands.setStyle(game, style));
  }

  setTuning(game: string, tuning: Tuning): void {
    const { styles } = this.state;
    const offer = { ...styles.games[game]!, tuning };
    this.store.set({ styles: { ...styles, games: { ...styles.games, [game]: offer } } });
    void this.#keep(commands.setTuning(game, tuning));
  }

  setProfile(profile: Profile): void {
    this.store.set({ styles: { ...this.state.styles, profile } });
    void this.#keep(commands.setProfile(profile));
  }

  async refreshStyles(): Promise<void> {
    const styles = await commands.styles();
    if (JSON.stringify(styles) !== JSON.stringify(this.state.styles)) this.store.set({ styles });
  }

  /** Reads which games record their matches by themselves, and the levels. */
  async refreshRecording(): Promise<void> {
    const { games } = await commands.fine();
    const on = Object.entries(games).filter(([, choice]) => choice.record);
    const recording = Object.fromEntries(on.map(([game]) => [game, true]));
    if (!isSame(recording, this.state.recording)) this.store.set({ recording });
    const levels = Object.fromEntries(Object.entries(games).flatMap(([game, { level }]) => (level ? [[game, level]] : [])));
    if (!isSame(levels, this.state.levels)) this.store.set({ levels });
  }

  /** How much a game draws from its next start on; null is as it is set in
   *  the game itself. */
  async setLevel(game: string, level: Preset | null): Promise<void> {
    const before = this.state.levels;
    const { [game]: _, ...others } = before;
    this.store.set({ levels: level ? { ...others, [game]: level } : others });
    try {
      const { mouse, player, games } = await commands.fine();
      await commands.setFine({ mouse, player, games: { ...games, [game]: { ...(games[game] ?? PLAIN), level } } });
      await this.refreshRecording();
    } catch (thrown) {
      this.store.set({ levels: before });
      toast(this.errorText(thrown));
    }
  }

  /** Lets a game record its matches from its next start on, or no longer. */
  async setRecording(game: string, on: boolean): Promise<void> {
    const before = this.state.recording;
    const recording = { ...before };
    if (on) recording[game] = true;
    else delete recording[game];
    this.store.set({ recording });
    try {
      // Read anew: the other fine choices may have changed meanwhile.
      const { mouse, player, games } = await commands.fine();
      await commands.setFine({ mouse, player, games: { ...games, [game]: { ...(games[game] ?? PLAIN), record: on } } });
      // What is written counts, whatever was read meanwhile.
      await this.refreshRecording();
    } catch (thrown) {
      this.store.set({ recording: before });
      toast(this.errorText(thrown));
    }
  }

  async #keep(saved: Promise<void>): Promise<void> {
    try {
      await saved;
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
  }

  /** Installs a game from the user's own discs or archive, chosen now. */
  async installOwn(game: string): Promise<void> {
    if (this.state.installing[game]) return;
    await this.#choose(() => commands.chooseOwn(this.text("disc.prompt", { game: this.nameOf(game) })));
  }

  /** Whether the system's window for choosing files is open. */
  #choosing = false;

  /** Opens that window, one at a time, and goes on with what was chosen. */
  async #choose(ask: () => Promise<boolean>): Promise<void> {
    if (this.#choosing) return;
    this.#choosing = true;
    let any = false;
    try {
      any = await ask();
    } catch (thrown) {
      toast(this.errorText(thrown));
    } finally {
      this.#choosing = false;
    }
    // The window is closed by now: what follows may take its time.
    if (any) await this.dropped().catch((thrown) => toast(this.errorText(thrown)));
  }

  /** Something was dropped onto the window, wherever the user is in it. */
  async dropped(): Promise<void> {
    const brought = await showFinds(this, this.game.id, OF_GAME.includes(this.state.page));
    if (brought) await this.took(brought);
  }

  /** Says what came of dropped files or a disc, and sets the games up. */
  async took(brought: Brought): Promise<void> {
    const { state } = this;
    const list = new Intl.ListFormat(state.i18n.language, { type: "conjunction" });
    // All of it in one message: a second one takes the place of the first.
    const said = brought.added.map(([game, count]) => this.text("finds.added", { count, game: this.nameOf(game) }));
    const [only, ...more] = brought.recordings;
    if (only && more.length === 0) {
      said.push(this.text("finds.recordings", { count: only[1], game: this.nameOf(only[0]) }));
    } else if (only) {
      const games = brought.recordings.map(([game, count]) => `${this.nameOf(game)} (${count})`);
      said.push(this.text("finds.recordingsOfMore", { games: list.format(games) }));
    }
    for (const [game, version] of brought.patches) said.push(this.text("trial.laid", { game: this.nameOf(game), version }));
    if (brought.patches.length > 0) await this.refreshInstalled();
    if (brought.recordings.length > 0) this.store.set({ demosBrought: this.state.demosBrought + 1 });
    if (brought.kept > 0) said.push(this.text("finds.kept", { count: brought.kept }));
    if (brought.remembered === 1) said.push(this.text("finds.rememberedOne"));
    if (brought.remembered > 1) said.push(this.text("finds.remembered", { count: brought.remembered }));
    if (brought.nothing.length > 0) {
      said.push(this.text("finds.nothing", { names: list.format(brought.nothing) }));
    }
    if (said.length > 0) toast(said.join(" "));
    await this.#broughtMods(brought.mods);
    // Everything that came is set up at once, each with what it needs to
    // run, such as its emulator; the first is shown.
    if (brought.titles.length > 0) await this.refreshInstalled();
    // The games go before the consoles; the ports wait at the end of the line.
    brought.games.forEach((game, i) => {
      if (i === 0) this.choose(game, "play");
      this.install(game);
    });
    brought.titles.forEach((title, i) => this.#brought(title, i === 0 && brought.games.length === 0));
    // The work goes on meanwhile; nothing waits for a key.
    for (const game of brought.games) {
      if (await commands.takesKey(game).catch(() => false)) await askKey(this, game, true);
    }
  }

  /** Says which mods of the user's own are in now, with a way back. */
  async #broughtMods(mods: BroughtMod[]): Promise<void> {
    const [first] = mods;
    if (!first) return;
    await refreshMods(this);
    const game = this.nameOf(first.game);
    const waiting = mods.filter(({ on }) => !on);
    const text = waiting.length > 0
      ? this.text("finds.modsWait", { names: waiting.map(({ name }) => name).join(", "), game: this.nameOf(waiting[0]!.game) })
      : mods.length === 1
        ? this.text("finds.modOn", { name: first.name, game })
        : this.text("finds.modsOn", { count: mods.length });
    const undo = async () => {
      try {
        for (const { game, id, fresh } of mods) {
          await (fresh ? commands.modRemove(game, id) : commands.modSwitch(game, id, false, false));
        }
        toast(this.text("finds.undone"));
      } catch (thrown) {
        toast(this.errorText(thrown));
      }
      await refreshMods(this);
    };
    // What it was made with and is not here: said now, not at the start.
    const lacking = mods.map((mod) => ({ ...mod, needs: missedBy(mod) })).filter(({ needs }) => needs.length > 0);
    const found = await Promise.all(
      lacking.map(({ game, needs }) => commands.modsBringing(game, needs).catch(() => [])),
    );
    const gets = [...new Set(found.flat().map(({ entry }) => entry.name))];
    const more = gets.length > 0 ? ` ${this.text("finds.modGets", { mods: partNames(gets) })}` : "";
    for (const [i, { name, needs }] of lacking.entries()) {
      const from = found[i]!;
      const nobody = nobodyBrings(needs, from, new Set(from.map(({ sha1 }) => sha1)));
      if (nobody.length > 0 && (await tellMissing(this, name, nobody))) return undo();
    }
    // Only now: it leaves by itself, and under a dialog nobody could undo.
    toast(text + more, { label: this.text("finds.undo"), run: () => void undo() });
  }

  /** Lets the user choose a game or system files for a console. */
  async chooseConsole(title: string): Promise<void> {
    await this.#choose(() =>
      commands.chooseConsole(this.text("console.prompt", { game: this.nameOf(title) })));
  }

  /** Plays a title with its port, or with its emulator after all. */
  chooseConsoleWay(title: string, port: boolean): Promise<void> {
    if (this.playsPort(title) === port) return this.#turned;
    this.store.set({ turning: { ...this.state.turning, [title]: port } });
    // One after the other, and only the last of many quick clicks counts.
    this.#turned = this.#turned.then(async () => {
      if (this.state.turning[title] !== port) return;
      try {
        await commands.chooseConsoleWay(title, port);
        await this.#refreshConsoles();
      } catch (thrown) {
        toast(this.errorText(thrown));
      }
      if (this.state.turning[title] === port) this.store.set({ turning: without(this.state.turning, title) });
    });
    return this.#turned;
  }

  #turned: Promise<void> = Promise.resolve();

  /** Whether a title is played with its port, as chosen last. */
  playsPort(title: string): boolean {
    return this.state.turning[title] ?? this.state.consoles[title]?.port ?? false;
  }

  /** The files of a game are being changed: one click after the other. */
  #swapping = false;

  /** Plays a title with the release of its port or its patch that the user
   *  brought, or with the one Deck16 knows. One that was never set up is set up first. */
  async chooseTried(title: string, tried: boolean): Promise<void> {
    if (this.#swapping) return;
    this.#swapping = true;
    try {
      await commands.chooseTried(title, tried);
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
    this.#swapping = false;
    await this.refreshInstalled();
    if (waitsForTrial(this.state.consoles[title])) this.install(title);
  }

  /** Plays the older build of a port that stayed beside a newer release, or
   *  that release again. */
  async chooseFormer(title: string, former: boolean): Promise<void> {
    if (this.#swapping) return;
    this.#swapping = true;
    try {
      await commands.chooseFormer(title, former);
      const now = this.state.consoles[title]?.former;
      if (now) toast(this.text("former.done", { game: this.nameOf(title), version: former ? now.version : now.newer }));
    } catch (thrown) {
      toast(this.errorText(thrown));
      // The switch shows the click already: back to what is so.
      this.store.set({ consoles: { ...this.state.consoles } });
    }
    this.#swapping = false;
    await this.refreshInstalled();
  }

  async removeTried(title: string): Promise<void> {
    if (this.#swapping) return;
    this.#swapping = true;
    try {
      await commands.removeTried(title);
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
    this.#swapping = false;
    await this.refreshInstalled();
  }

  /** How finely the game of a console is drawn from its next start on. */
  async chooseConsolePicture(title: string, picture: ConsolePicture): Promise<void> {
    try {
      await commands.chooseConsolePicture(title, picture);
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
    await this.#refreshConsoles();
  }

  /** There is something new for a console. If that was all, it goes on. */
  #brought(title: string, show: boolean): void {
    const state = this.state.consoles[title];
    if (!state) return toast(this.text("error.install-not-possible"));
    if (show) this.choose(title, "play");
    if (!isComplete(state)) return toast(this.text("console.taken", { game: this.nameOf(title) }));
    if (!state.ready || waitsForTrial(state)) this.install(title);
  }

  /** Brings a pack of better textures. Its page opens in the browser, and as
   *  soon as the file is in the folder for downloads it is installed. */
  async bringPack(game: string, link: string): Promise<void> {
    const look = async (): Promise<PackSearch> => {
      const now = await commands.findPack(game, link).catch(() => "nothing" as const);
      if (now === "found") {
        this.store.set({ awaited: without(this.state.awaited, game) });
        this.install(game);
      }
      return now;
    };
    const waits = () => this.state.awaited[game]?.link === link;
    const opened = waits() && this.state.awaited[game]!.now !== "damaged";
    this.store.set({ awaited: { ...this.state.awaited, [game]: { link, now: "nothing" } } });
    if ((await look()) === "found") return;
    await this.openLink(link);
    if (opened) return;
    while (waits()) {
      await new Promise((done) => setTimeout(done, 3000));
      if (!waits()) return;
      const now = await look();
      if (now === "found" || !waits()) return;
      if (now === this.state.awaited[game]!.now) continue;
      this.store.set({ awaited: { ...this.state.awaited, [game]: { link, now } } });
      // Nothing more to wait for: it has to be loaded once more.
      if (now === "damaged") return;
    }
  }

  /** Puts a game in line for installing. It begins as soon as there is room. */
  install(game: string): void {
    if (this.state.installing[game]) return;
    // A new line begins: what the last one came to has been seen or not.
    const fresh = Object.keys(this.state.installing).length === 0;
    this.store.set({
      installing: inLine(this.state.installing, game, isPort),
      finished: this.state.finished.filter((one) => one.game !== game && (!fresh || one.setup)),
      interrupted: this.state.interrupted.filter((one) => one !== game),
    });
    this.#installNext();
    this.#keepLine();
  }

  /** Once more what did not work, or was cut off when Deck16 was closed. The
   *  others in the overview stay as they are. */
  installAgain(game: string): void {
    const before = this.state.finished;
    this.install(game);
    this.store.set({ finished: before.filter((one) => one.game !== game) });
  }

  /** A waiting game goes before all others that wait. */
  installNextUp(game: string): void {
    this.store.set({ installing: toFront(this.state.installing, game) });
    this.#keepLine();
  }

  #line = "";

  /** Remembers the line, in case Deck16 is closed before it is done. */
  #keepLine(): void {
    const { installing, interrupted } = this.state;
    const line = [...Object.keys(installing), ...interrupted];
    const value = line.length > 0 ? JSON.stringify(line) : null;
    if (value === this.#line) return;
    this.#line = value ?? "";
    void this.#save(SETTING.line, value);
  }

  #installNext(): void {
    const game = nextInLine(this.state.installing);
    if (!game) return;
    this.store.set({ installing: { ...this.state.installing, [game]: {} } });
    void this.#install(game);
    this.#installNext();
  }

  /** Installs a game and keeps `installing` up to date on the way. */
  async #install(game: string): Promise<void> {
    // A game that is there gets textures, but a port that is there is built
    // once more.
    const textures = Boolean(this.state.installed[game]) && !this.state.consoles[game]?.again;
    let end: Finished | null = null;
    try {
      const done = await commands.install(game, (progress) => this.#installing(game, progress));
      const ready = done || this.state.consoles[game];
      const text = textures ? "style.hdDone" : !ready ? "disc.started" : done?.needs_key ? "key.atStart" : "install.done";
      end = { game, ok: true, text: this.text(text, { game: this.nameOf(game) }), setup: text === "disc.started" };
      toast(end.text);
      if (text === "disc.started") this.#watchSetup(game);
      if (textures) await this.refreshStyles();
    } catch (thrown) {
      const text = this.errorText(thrown);
      // Stopped by the user: that is no failure, and nothing to keep.
      if (commands.asErrorInfo(thrown).code !== "install-cancelled") end = { game, ok: false, text };
      toast(text);
    }
    this.store.set({
      installing: without(this.state.installing, game),
      finished: [...this.state.finished.filter((before) => before.game !== game), ...(end ? [end] : [])],
    });
    this.#installNext();
    this.#keepLine();
    await this.refreshInstalled();
  }

  /** A setup can close without installing anything, perhaps because the
   *  disc was changed by someone. Then the user hears so instead of waiting. */
  #watchSetup(game: string): void {
    let seen = false;
    let looks = 0;
    const look = async (): Promise<void> => {
      looks += 1;
      const open = await commands.setupOpen(game).catch(() => true);
      if (open) seen = true;
      // Under Wine the setup takes a moment to show up.
      if (open || (!seen && looks < 6)) {
        setTimeout(() => void look(), 5000);
        return;
      }
      await this.refreshInstalled();
      const ok = Boolean(this.state.installed[game]);
      const text = this.text(ok ? "install.done" : "disc.setupEnded", { game: this.nameOf(game) });
      const others = this.state.finished.filter((before) => before.game !== game);
      this.store.set({ finished: [...others, { game, ok, text }] });
      toast(text);
    };
    setTimeout(() => void look(), 5000);
  }

  #installing(game: string, change: Install): void {
    const { installing } = this.state;
    const now = installing[game];
    if (now) this.store.set({ installing: { ...installing, [game]: { ...now, ...change } } });
  }

  cancelInstall(game: string): void {
    const now = this.state.installing[game];
    if (now?.waiting) {
      this.store.set({ installing: without(this.state.installing, game) });
      this.#keepLine();
    } else if (now) {
      this.#installing(game, { stopping: true });
      void commands.cancelInstall(game);
    }
  }

  /** What the last line of installations came to has been looked at. */
  forgetFinished(): void {
    // A setup that is still open is nothing of the past.
    const open = this.state.finished.filter(({ setup }) => setup);
    if (this.state.finished.length > open.length) this.store.set({ finished: open });
    if (this.state.interrupted.length === 0) return;
    this.store.set({ interrupted: [] });
    this.#keepLine();
  }

  async openLink(name: string): Promise<void> {
    try {
      await commands.openLink(name);
    } catch (thrown) {
      toast(this.errorText(thrown));
    }
  }

  /** Shows the user's own game for a console where it lies on the disk. */
  async showGame(game: string): Promise<void> {
    try {
      await commands.showGame(game);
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
