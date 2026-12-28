// SPDX-License-Identifier: GPL-3.0-only

// Who is playing right now: the list of servers, what one of them is like,
// and the way in. Names and everything else in here are foreign text.

import type { App } from "../app.ts";
import { copyText } from "../components/clipboard.ts";
import { button, segment } from "../components/controls.ts";
import { enterServer } from "../components/enter-server.ts";
import { fetchMissing, fetchMod, ownedFrom } from "../components/mod-work.ts";
import { watchPlace } from "../components/place.ts";
import { toast } from "../components/toast.ts";
import * as commands from "../core/commands.ts";
import type { ErrorInfo, ForServer, Hosted, Piece, SavedServers, ServerFiles, ServerFilesProgress, ServerList, Visit } from "../core/types.ts";
import {
  byKind, choose, DEFAULT_WISHES, type Entry, flag, friendsOnline, HUB, isHub, isSilent, mapOf, modeOf, modesOf, nameOf,
  NAME_LENGTH, type Order, passwordFits, peopleFound, pingOf, placesOf, playersOf, readable, type Show, underHubs, type Wishes,
} from "../data/servers.ts";
import { EXTRAS, type Game } from "../data/games.ts";
import { MEETINGS } from "../data/community.ts";
import { css, h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";
import type { View } from "./view.ts";

/** Rows added at a time; more come while scrolling. */
const ROWS = 80;
/** After this time a ping is measured anew, in milliseconds. */
const PING_LASTS = 120_000;
/** How often the chosen server is asked again. */
const VISIT_EVERY = 15_000;
/** After this time the people on a server are asked for anew. */
const PEOPLE_LAST = 180_000;
/** A server that was asked less than this ago is not asked again by hand. */
const JUST_ASKED = 5_000;
/** Fewer players than this are no number to show off. */
const MANY = 10;

// Kept while the app runs, so that coming back finds everything as it was.
const wishes = new Map<string, Wishes>();
/** The passwords typed in, by game and address. Written down nowhere. */
const passwords = new Map<string, string>();

/** Changes that matter for the details of a server. */
const REACT = ["installed", "playing", "wanted", "friends"] as const;
/** The games for which Deck16 can say what a server plays with. */
const NEEDS_LOOKED_UP: readonly string[] = ["unreal", "ut99", "ut2003", "ut2004", "ut3"];

/** The games whose servers say themselves which files they need. */
const FILES_NAMED: readonly string[] = ["ut99", "ut2004"];
/** Whoever only passes a server with the arrow keys does not ask it. */
const STAYS = 700;

const COLUMNS: [Order, TextKey][] = [
  ["name", "servers.server"],
  ["map", "servers.map"],
  ["mode", "servers.mode"],
  ["players", "servers.players"],
  ["ping", "servers.ping"],
];

const STATES = {
  waiting: "servers.stateWaiting", running: "servers.stateRunning", over: "servers.stateOver",
} as const satisfies Record<string, TextKey>;

interface Row {
  element: HTMLElement;
  update(entry: Entry): void;
}

const clock = (app: App, seconds: number) =>
  new Intl.DateTimeFormat(app.state.i18n.language, { timeStyle: "short" }).format(seconds * 1000);

const pingClass = (ping: number) => (ping < 60 ? "good" : ping < 120 ? "fair" : "far");

function nameParts(pieces: readonly Piece[] | undefined, name: string): Node[] {
  if (!pieces?.length) return [document.createTextNode(name)];
  return pieces.map(({ text, colour }) => {
    const part = h("span", {}, text);
    if (colour) css(part, { color: readable(colour) });
    return part;
  });
}

export function serversView(app: App): View {
  const element = h("section", { class: "servers", "aria-label": app.text("nav.servers") });
  let stop = () => {};

  const open = () => {
    stop();
    stop = () => {};
    // The versions for consoles have no list of their own, so the one of the
    // PC is shown: the one that is here, if there are several.
    const listed = [app.game, ...app.title.versions].filter(({ id }) => app.start.server_games.includes(id));
    const game = listed.find(({ id }) => app.has(id)) ?? listed[0];
    if (!game) {
      const text = app.text("servers.notForGame", { game: app.game.name });
      element.replaceChildren(
        h(
          "header",
          { class: "servers-head" },
          h("div", {}, h("h2", {}, app.text("nav.servers")), h("p", { class: "summary" }, text)),
        ),
      );
      return;
    }
    const page = serverPage(app, game, game !== app.game);
    stop = page.destroy;
    element.replaceChildren(...page.children);
    page.start();
  };

  return {
    element,
    shown: open,
    update: (_, changed) => {
      if (changed.has("game")) open();
      else if (REACT.some((key) => changed.has(key))) {
        element.dispatchEvent(new Event("games"));
      } else if (changed.has("fetching")) element.dispatchEvent(new Event("fetching"));
    },
    destroy: () => stop(),
  };
}

/** Who gives the list of a game, and what they ask of those who use it. */
const SOURCES = {
  networks: { name: "333networks", link: "333networks-home", pause: "servers.standTip" },
  ut2003: { name: "Deck16", link: "ut2003-servers", pause: "servers.standTipPlain" },
  unreal2: { name: "Deck16", link: "unreal2-xmp", pause: "servers.standTipPlain" },
  ut3: { name: "UT3.sk", link: "ut3sk-master", pause: "servers.standTipPlain" },
  ut4: { name: "UT4 Master Server", link: "ut4-account", pause: "servers.standTipPlain" },
} as const;

function serverPage(app: App, { id: game, name: itsName }: Game, ofPc: boolean) {
  // Unreal II itself has no servers: these are all of XMP.
  const gameName = game === "unreal2" ? EXTRAS.xmp : itsName;
  const source = game === "ut4" || game === "ut3" || game === "ut2003" || game === "unreal2" ? SOURCES[game] : SOURCES.networks;
  const sourceText = (names: readonly string[]) =>
    names.length === 1 && names[0] === "Deck16"
      ? app.text("servers.sourceOwn")
      : app.text("servers.source", { names: names.length > 0 ? names.join(", ") : source.name });
  const sourceLink = h(
    "button",
    { type: "button", class: "link", on: { click: () => void app.openLink(source.link) } },
    sourceText([]),
  );
  const meetings = (MEETINGS[game] ?? []).map(({ link, name }) =>
    h("button", { type: "button", class: "link", on: { click: () => void app.openLink(link) } }, name));
  const { i18n } = app.state;
  const life = new AbortController();
  const on = { signal: life.signal };
  const alive = () => !life.signal.aborted;
  /** Nobody is looking, or a game needs the line: no questions. */
  const atRest = () => document.hidden || app.state.playing !== null;

  const entries = new Map<string, Entry>();
  const rows = new Map<string, Row>();
  let list: ServerList | null = null;
  let saved: SavedServers = { favourites: [], recent: [], typed: [] };
  let favourites: ReadonlySet<string> = new Set();
  // Of XMP a handful of servers is left, mostly empty: all of them are shown.
  let wish: Wishes = wishes.get(game) ?? { ...DEFAULT_WISHES, ...(game === "unreal2" && { show: "all" }) };
  let shown: Entry[] = [];
  let limit = ROWS;
  let chosen: string | null = null;
  let visit: Visit | null = null;
  let visitProblem: ErrorInfo | null = null;
  let loading = true;

  // ----------------------------------------------------------------- parts

  const summary = h("p", { class: "summary", role: "status" });
  let quick = button({ label: "" });
  /** Quick Join needs the game: without it the button leads to installing. */
  const quickSlot = h("div", { class: "quick-slot" });
  const drawQuick = () => {
    const here = app.state.installed[game]?.complete === true && app.hasServerPart(game);
    quick = here
      ? button({
          label: app.text("servers.quick"),
          icon: "quick",
          kind: "primary",
          tip: app.text("servers.quickTip"),
          onClick: () => void goQuick(),
        })
      : app.state.installed[game]?.complete && !app.hasServerPart(game)
      ? button({
          label: app.text("xmp.link"),
          icon: "download",
          tip: app.text("xmp.text"),
          onClick: () => void app.openLink("unreal2-xmp"),
        })
      : button({
          label: app.text("servers.installFirst"),
          icon: "download",
          tip: app.text("servers.installFirstTip", { game: app.nameOf(game) }),
          onClick: () => app.choose(game, "play"),
        });
    quickSlot.replaceChildren(quick);
  };
  drawQuick();
  const search = h("input", {
    type: "search",
    placeholder: app.text("servers.search"),
    "aria-label": app.text("servers.search"),
    spellcheck: "false",
    autocomplete: "off",
    maxlength: "60",
    on: {
      input: () => {
        change({ search: search.value });
        void askPeople();
      },
    },
  });
  search.value = wish.search;
  const modes = h("select", {
    "aria-label": app.text("servers.mode"),
    on: { change: () => change({ mode: modes.value }) },
  });
  const recent = h("div", { class: "recent" });
  const friends = h("div", { class: "recent friends", hidden: true });
  const body = h("div", {
    class: "server-rows",
    tabindex: "0",
    role: "group",
    "aria-label": app.text("nav.servers"),
    on: { scroll: () => scrolled(), keydown: (event) => step(event) },
  });
  const details = h("aside", { class: "glass server-details", "aria-live": "off" });
  const stand = h("span", {});

  const showFilter = segment<Show>(
    app.text("servers.filter"),
    [
      { value: "active", label: app.text("servers.active"), tip: app.text("servers.activeTip") },
      { value: "all", label: app.text("servers.all") },
      { value: "favourites", label: app.text("servers.favourites") },
    ],
    wish.show,
    (show) => change({ show }),
  );
  const toggle = (key: "free" | "open" | "real", label: TextKey, tip: TextKey) => {
    const element = h(
      "button",
      {
        type: "button",
        class: "toggle",
        tip: app.text(tip),
        "aria-pressed": String(wish[key]),
        on: {
          click: () => {
            change({ [key]: !wish[key] });
            element.setAttribute("aria-pressed", String(wish[key]));
          },
        },
      },
      icon("ok", 12),
      h("span", {}, app.text(label)),
    );
    return element;
  };
  const heads = COLUMNS.map(([column, label]) =>
    h(
      "button",
      {
        type: "button",
        class: column,
        tip: app.text("servers.sortTip"),
        on: { click: () => change({ order: column }) },
      },
      app.text(label),
    ),
  );
  const markOrder = () =>
    COLUMNS.forEach(([column], i) => heads[i]!.setAttribute("aria-pressed", String(column === wish.order)));

  // ------------------------------------------------------------------ rows

  const stateOf = ({ state, score }: Hosted) =>
    state === "running" && score ? score : app.text(STATES[state]);

  /** The matches that are open in a hub now. */
  const matchesIn = (hub: string) => [...entries.values()].filter(({ server }) => server.hosted?.hub === hub);

  function makeRow(entry: Entry): Row {
    const { address } = entry.server;
    const star = h("button", {
      type: "button",
      class: "star",
      on: { click: () => void toggleFavourite(address) },
    });
    const name = h("span", { class: "name" });
    const map = h("span", { class: "map" });
    const mode = h("span", { class: "mode" }, modeOf(entry.server.mode));
    const players = h("span", { class: "players" });
    const ping = h("span", { class: "ping" });
    const main = h(
      "button",
      {
        type: "button",
        class: "server",
        on: { click: () => pick(address), dblclick: () => void join(address) },
      },
      name, map, mode, players, ping,
    );
    const element = h("div", { class: "server-row" }, star, main);
    const update = (now: Entry) => {
      const favourite = favourites.has(address);
      element.classList.toggle("hosted", now.server.hosted !== undefined);
      star.replaceChildren(icon(favourite ? "starred" : "star", 15));
      star.setAttribute("aria-pressed", String(favourite));
      star.setAttribute("aria-label", app.text(favourite ? "servers.unstar" : "servers.star"));
      name.replaceChildren(
        ...(now.answer?.facts?.password ? [icon("lock", 13)] : []),
        ...nameParts(now.server.hosted ? undefined : now.answer?.facts?.name_pieces, nameOf(now)),
        ...(now.server.hosted ? [h("small", { class: now.server.hosted.state }, stateOf(now.server.hosted))] : []),
      );
      const found = peopleFound(now, wish.search);
      if (found.length > 0) name.prepend(h("b", { class: "found" }, found.slice(0, 3).join(", ")));
      const matches = matchesIn(address).length;
      map.textContent = matches > 0 ? app.text("servers.matches", { count: matches }) : mapOf(now);
      const [here, places] = [playersOf(now), placesOf(now)];
      // Nothing is known of a server typed in that says nothing.
      players.textContent = here + places > 0 ? `${here}/${places}` : "";
      players.classList.toggle("some", here > 0);
      players.classList.toggle("full", here > 0 && here >= places);
      const took = pingOf(now);
      ping.textContent = took !== null ? `${took}` : isSilent(now) ? "–" : "";
      ping.className = `ping ${took !== null ? pingClass(took) : ""}`;
      element.classList.toggle("silent", isSilent(now));
      main.setAttribute("aria-current", String(address === chosen));
    };
    update(entry);
    return { element, update };
  }

  function rowOf(entry: Entry): Row {
    const { address } = entry.server;
    let row = rows.get(address);
    if (row) row.update(entry);
    else rows.set(address, (row = makeRow(entry)));
    return row;
  }

  function draw(): void {
    shown = underHubs(choose(entries.values(), wish, favourites), entries);
    const { direct, hubs } = byKind(shown, entries);
    // Only where there are hubs do the two kinds need telling apart.
    if (hubs.length > 0) shown = [...direct, ...hubs];
    const elements = shown.slice(0, limit).map((entry) => rowOf(entry).element);
    if (hubs.length > 0) {
      if (direct.length < elements.length) elements.splice(direct.length, 0, kindHead("servers.hubs", "servers.hubsLead"));
      if (direct.length > 0) elements.unshift(kindHead("servers.direct", "servers.directLead"));
    }
    if (elements.length > 0) {
      const { scrollTop } = body;
      const focused = document.activeElement;
      body.replaceChildren(...elements);
      body.scrollTop = scrollTop;
      // Moving an element takes the focus away from it.
      if (focused instanceof HTMLElement && body.contains(focused)) {
        focused.focus({ preventScroll: true });
      }
    } else body.replaceChildren(emptyNote());
    drawSummary();
    drawFriends();
  }

  const kindHead = (name: TextKey, lead: TextKey) =>
    h("div", { class: "server-kind" }, h("h3", {}, app.text(name)), h("p", {}, app.text(lead)));

  /** Who of the friends is playing, and where. */
  function drawFriends(): void {
    const online = friendsOnline(entries.values(), app.state.friends);
    friends.hidden = online.length === 0;
    friends.replaceChildren(
      h("b", {}, app.text("friends.online")),
      ...online.slice(0, 6).map(({ name, entry }) =>
        h(
          "button",
          { type: "button", tip: nameOf(entry), on: { click: () => pick(entry.server.address) } },
          `${name} · ${mapOf(entry)}`,
        ),
      ),
    );
  }

  function emptyNote(): HTMLElement {
    if (loading) return h("p", { class: "empty" }, app.text("servers.loading"));
    if (askingPeople && (wish.real || wish.search.trim().length >= NAME_LENGTH)) {
      return h("p", { class: "empty" }, app.text("servers.askingPeople"));
    }
    const nothing = entries.size === 0;
    const text: TextKey = nothing
      ? "servers.noList"
      : wish.show === "favourites" && favourites.size === 0
        ? "servers.noFavourites"
        : wish.show === "active" && !wish.search && !wish.mode
          ? "servers.nobody"
          : "servers.nothingFits";
    return h(
      "div",
      { class: "empty" },
      h("p", {}, app.text(text)),
      !nothing &&
        button({
          label: app.text("servers.showAll"),
          small: true,
          onClick: () => {
            search.value = "";
            modes.value = "";
            showFilter.querySelectorAll("button")[1]?.click();
            change({ ...DEFAULT_WISHES, show: "all", free: wish.free, open: wish.open, real: wish.real });
          },
        }),
    );
  }

  function drawSummary(): void {
    let people = 0;
    let busy = 0;
    for (const entry of entries.values()) {
      const here = playersOf(entry);
      people += here;
      if (here > 0) busy += 1;
    }
    const counts = { servers: entries.size, people, busy };
    if (list) sourceLink.textContent = sourceText(list.sources);
    summary.textContent =
      entries.size === 0
        ? app.text("servers.lead")
        : app.text(people >= MANY ? "servers.summary" : "servers.summaryQuiet", counts);
    if (list?.fetched) {
      const problem = list.problem && (i18n.code("error", list.problem.code) ?? list.problem.message);
      stand.textContent =
        (problem ? `${problem} ` : "") + app.text("servers.stand", { time: clock(app, list.fetched) });
      stand.setAttribute("data-tip", app.text(source.pause, { time: clock(app, list.next) }));
    } else if (list?.problem) {
      stand.textContent = i18n.code("error", list.problem.code) ?? list.problem.message;
    }
  }

  function drawModes(): void {
    const groups = modesOf(entries.values()).slice(0, 24);
    if (wish.mode && !groups.some(([mode]) => mode === wish.mode)) groups.push([wish.mode, 0]);
    modes.replaceChildren(
      h("option", { value: "" }, app.text("servers.allModes")),
      ...groups.map(([mode, count]) => h("option", { value: mode }, `${mode} (${count})`)),
    );
    modes.value = wish.mode;
  }

  function change(changes: Partial<Wishes>): void {
    wish = { ...wish, ...changes };
    wishes.set(game, wish);
    limit = ROWS;
    markOrder();
    draw();
    body.scrollTop = 0;
    wake();
  }

  function scrolled(): void {
    if (limit < shown.length && body.scrollTop + body.clientHeight > body.scrollHeight - 400) {
      limit += ROWS;
      draw();
    }
    wake();
  }

  /** Up and down move through the list. */
  function step(event: KeyboardEvent): void {
    const move = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (event.key === "Enter" && event.target === body && chosen) void join(chosen);
    if (!move || shown.length === 0) return;
    event.preventDefault();
    const at = shown.findIndex(({ server }) => server.address === chosen);
    const next = shown[Math.min(shown.length - 1, Math.max(0, at + move))]!;
    if (shown.indexOf(next) >= limit) {
      limit += ROWS;
      draw();
    }
    pick(next.server.address);
    rows.get(next.server.address)?.element.scrollIntoView({ block: "nearest" });
  }

  // ------------------------------------------------------------- questions

  let asking: Promise<void> | null = null;

  /** The next servers to ask: those in sight, then those with players. */
  function nextToAsk(): string[] {
    const old = Date.now() - PING_LASTS;
    const due = (entry: Entry | undefined) => entry !== undefined && (entry.asked ?? 0) < old;
    const first = Math.floor(body.scrollTop / (rows.get(shown[0]?.server.address ?? "")?.element.offsetHeight || 40));
    const count = Math.ceil(body.clientHeight / 40) + 1;
    const wanted = new Set<string>();
    const add = (some: Iterable<Entry>) => {
      for (const entry of some) {
        if (wanted.size >= commands.PING_AT_ONCE) return;
        if (due(entry)) wanted.add(entry.server.address);
      }
    };
    add(shown.slice(first, first + count));
    // Nobody else says whether there are people on these.
    add([...saved.typed, ...saved.favourites].flatMap(({ address }) => entries.get(address) ?? []));
    add([...entries.values()].filter((entry) => playersOf(entry) > 0));
    return [...wanted];
  }

  /** Asks one group after the other until all are known. */
  function ask(): Promise<void> {
    asking ??= askAll().finally(() => {
      asking = null;
    });
    return asking;
  }

  async function askAll(): Promise<void> {
    try {
      while (alive() && !atRest()) {
        const addresses = nextToAsk();
        if (addresses.length === 0) break;
        for (const address of addresses) entries.get(address)!.asked = Date.now();
        const answers = await commands.pingServers(game, addresses);
        if (!alive()) return;
        for (const answer of answers) {
          const entry = entries.get(answer.address);
          if (entry) entry.answer = answer;
        }
        draw();
      }
    } catch (thrown) {
      if (alive()) stand.textContent = app.errorText(thrown);
    }
  }

  let askingPeople = false;

  /**
   * Asks the servers with players who is on them. Only if that matters: for a
   * name in the search, for a friend, or to leave out the ones with bots.
   */
  async function askPeople(): Promise<void> {
    const wanted = () =>
      wish.real || wish.search.trim().length >= NAME_LENGTH || app.state.friends.length > 0;
    if (askingPeople || !wanted()) return;
    askingPeople = true;
    let last = Date.now();
    const one = async () => {
      while (alive() && !atRest() && wanted()) {
        const old = Date.now() - PEOPLE_LAST;
        const entry = [...entries.values()]
          .filter((entry) => playersOf(entry) > 0 && (entry.peopleAsked ?? 0) < old)
          .sort((a, b) => playersOf(b) - playersOf(a))[0];
        if (!entry) return;
        entry.peopleAsked = Date.now();
        try {
          learn(entry, await commands.visitServer(game, entry.server.address));
        } catch {
          // Does not answer; nobody can be found there.
        }
        if (alive() && Date.now() - last > 700) {
          last = Date.now();
          draw();
        }
      }
    };
    await Promise.all([one(), one(), one()]);
    askingPeople = false;
    if (alive()) draw();
  }

  /** Keeps what a visit told about a server. */
  function learn(entry: Entry, { address, ping, facts, players }: Visit): void {
    // The list may have been renewed while the server was asked.
    const now = entries.get(address) ?? entry;
    now.answer = { address, ping, facts };
    now.asked = now.peopleAsked = Date.now();
    now.bots = players.filter(({ bot }) => bot).length;
    now.people = players.filter(({ bot }) => !bot).map(({ name }) => name);
  }

  let wakeTimer = 0;
  function wake(): void {
    clearTimeout(wakeTimer);
    wakeTimer = window.setTimeout(() => {
      void ask();
      void askPeople();
    }, 150);
  }

  // ------------------------------------------------------------ the list

  function take(fresh: ServerList): void {
    list = fresh;
    const known = new Map(entries);
    entries.clear();
    for (const server of fresh.servers) {
      entries.set(server.address, { ...known.get(server.address), server });
    }
    addSaved(known);
    drawModes();
    draw();
    wake();
  }

  /** A favourite can be away from the list and still be there, and an address
   *  typed in was never on it. */
  function addSaved(known: ReadonlyMap<string, Entry>): void {
    for (const { address, name } of [...saved.typed, ...saved.favourites]) {
      if (!entries.has(address)) {
        const server = { address, name, map: "", mode: "", country: "", players: 0, max_players: 0 };
        entries.set(address, known.get(address) ?? { server });
      }
    }
  }

  /** Only those the core knows may be asked; one that is not spoils the round
   *  for the others. */
  function dropUnknown(): void {
    const known = new Set([...(list?.servers ?? []), ...saved.typed, ...saved.favourites].map(({ address }) => address));
    for (const address of entries.keys()) {
      if (known.has(address)) continue;
      entries.delete(address);
      rows.delete(address);
    }
    if (!chosen || known.has(chosen) || saved.recent.some(({ address }) => address === chosen)) return;
    chosen = null;
    visit = null;
    visitProblem = null;
    drawDetails();
  }

  function takeSaved(now: SavedServers): void {
    saved = now;
    favourites = new Set(now.favourites.map(({ address }) => address));
    recent.hidden = now.recent.length === 0;
    recent.replaceChildren(
      h("b", {}, app.text("servers.recent")),
      ...now.recent.slice(0, 4).map(({ address, name }) =>
        h("button", { type: "button", tip: name, on: { click: () => pick(address) } }, name),
      ),
    );
  }

  async function load(): Promise<void> {
    try {
      takeSaved(await commands.savedServers(game));
      const stored = await commands.storedServers(game);
      if (!alive()) return;
      if (stored.fetched !== null) {
        loading = false;
        take(stored);
      }
      const fresh = await commands.serverList(game);
      if (!alive()) return;
      loading = false;
      if (fresh.fetched !== stored.fetched || fresh.problem || stored.fetched === null) take(fresh);
      else {
        list = fresh;
        drawSummary();
      }
    } catch (thrown) {
      if (!alive()) return;
      loading = false;
      draw();
      stand.textContent = app.errorText(thrown);
    }
  }

  /**
   * Everything anew by hand: players and pings straight from the servers, and
   * the list itself if it is time for that, which the core alone decides.
   */
  async function refresh(): Promise<void> {
    if (app.state.playing !== null) {
      toast(app.text("servers.playing"));
      return;
    }
    const before = list?.fetched ?? null;
    await load();
    if (!alive()) return;
    const old = Date.now() - JUST_ASKED;
    for (const entry of entries.values()) {
      if ((entry.asked ?? 0) < old) entry.asked = 0;
      if ((entry.peopleAsked ?? 0) < old) entry.peopleAsked = 0;
    }
    void askPeople();
    await Promise.all([ask(), look()]);
    if (!alive() || !list || entries.size === 0) return;
    toast(
      list.fetched !== before
        ? app.text("servers.refreshedList")
        : app.text("servers.refreshed", { time: clock(app, list.next) }),
    );
  }

  // -------------------------------------------------------------- one server

  function pick(address: string): void {
    if (chosen === address) return;
    const before = chosen;
    chosen = address;
    visit = null;
    visitProblem = null;
    for (const changed of [before, address]) {
      const entry = changed && entries.get(changed);
      if (entry) rows.get(changed)?.update(entry);
    }
    needs = null;
    files = null;
    namesFiles = null;
    drawDetails();
    void look();
  }

  async function look(): Promise<void> {
    const address = chosen;
    if (!address || atRest()) return;
    try {
      const now = await commands.visitServer(game, address);
      if (!alive() || chosen !== address) return;
      visit = now;
      visitProblem = null;
      const entry = entries.get(address);
      if (entry) {
        learn(entry, now);
        rows.get(address)?.update(entry);
      }
      if (preparing !== address) {
        void lookForNeeds(address);
        void lookForFiles(address);
      }
    } catch (thrown) {
      if (!alive() || chosen !== address) return;
      visitProblem = commands.asErrorInfo(thrown);
    }
    drawDetails();
  }

  function drawDetails(): void {
    const { scrollTop } = details.querySelector(".people") ?? { scrollTop: 0 };
    const address = chosen;
    const entry = address ? entries.get(address) : undefined;
    if (!address) {
      details.replaceChildren(h("p", { class: "empty" }, app.text("servers.choose")));
      return;
    }
    const facts = visit?.facts ?? entry?.answer?.facts;
    const name = entry
      ? nameOf(entry)
      : ([...saved.recent, ...saved.typed].find((s) => s.address === address)?.name ?? address);
    const map = facts?.map || entry?.server.map || "";
    const title = facts?.map_title || entry?.server.map_title || "";
    const country = entry?.server.country ?? "";
    const line = (label: TextKey, value: string | number | null | undefined | false) =>
      value ? h("div", {}, h("dt", {}, app.text(label)), h("dd", {}, String(value))) : null;
    const { playing } = app.state;
    const ready = app.canVisit(game);
    const installed = app.state.installed[game];
    const full = entry !== undefined && placesOf(entry) > 0 && playersOf(entry) >= placesOf(entry);
    const wanted = app.state.wanted?.address === address;

    const hosted = entry?.server.hosted;
    const hub = hosted && entries.get(hosted.hub);

    const parts: (Node | null)[] = [
      h("h3", {}, ...nameParts(hosted ? undefined : facts?.name_pieces, name)),
      h(
        "p",
        { class: "where" },
        map,
        title && title !== map ? h("small", {}, title) : null,
      ),
      h(
        "dl",
        { class: "facts" },
        hub ? h("div", {}, h("dt", {}, HUB), h("dd", {}, toServer(hub.server.address, nameOf(hub)))) : null,
        line("servers.state", hosted && app.text(STATES[hosted.state])),
        line("servers.points", hosted?.score),
        line("servers.mode", modeOf(hosted ? entry!.server.mode : facts?.mode || entry?.server.mode || "")),
        entry && line("servers.players", playersOf(entry) + placesOf(entry) > 0 && `${playersOf(entry)}/${placesOf(entry)}`),
        line("servers.ping", visit ? `${visit.ping} ms` : entry && pingOf(entry) ? `${pingOf(entry)} ms` : null),
        line("servers.country", country && `${flag(country)} ${countryName(country)}`),
        line("servers.version", facts?.version),
        line("servers.timeLimit", visit?.time_limit && app.text("servers.minutes", { minutes: visit.time_limit })),
        line("servers.scoreLimit", visit?.score_limit),
      ),
      h(
        "div",
        { class: "actions" },
        button({
          label: app.text(entry && isHub(entry) ? "servers.enterHub" : "servers.join"),
          icon: "play",
          kind: "primary",
          disabled: !ready || preparing !== null,
          onClick: () => void join(address),
        }),
        button({
          label: app.text("servers.watch"),
          icon: "eye",
          tip: app.text("servers.watchTip"),
          disabled: !ready || preparing !== null,
          onClick: () => void join(address, true),
        }),
        full || wanted
          ? button({
              label: app.text(wanted ? "place.stop" : "place.watch"),
              icon: "bell",
              tip: app.text("place.tip"),
              onClick: () => watchPlace(app, wanted ? null : { game, address, name }),
            })
          : null,
      ),
      ready
        ? null
        : h(
            "p",
            { class: "note" },
            playing
              ? app.text("servers.playing")
              : installed
                ? app.text(app.hasServerPart(game) ? "game.incomplete" : "xmp.text")
                : app.text("servers.notInstalled", { game: gameName }),
          ),
      asksForPassword(address, facts?.password) ? passwordLine(address, facts?.password === true) : null,
      entry && isHub(entry) ? h("p", { class: "note" }, app.text("servers.hubsLead")) : null,
      needsList(address),
      hosted?.netcode_plus ? netcodeNote() : null,
      openMatches(address),
      visitProblem &&
        h("p", { class: "note" }, i18n.code("error", visitProblem.code) ?? app.text("error.unknown"),
          visitProblem.code === "server-silent" ? ` ${app.text("servers.silentTry")}` : ""),
      people(),
      visit && visit.mutators.length > 0
        ? h("p", { class: "note mutators" }, h("b", {}, app.text("servers.mutators")), visit.mutators.join(", "))
        : null,
      h(
        "button",
        {
          type: "button",
          class: "link address",
          tip: app.text("servers.copyTip"),
          on: {
            click: () =>
              void copyText(address).then((copied) => copied && toast(app.text("diagnostics.copied"))),
          },
        },
        address,
      ),
    ];
    // Moving the field takes the focus away from somebody who types there.
    const typing = document.activeElement === password;
    const [from, to] = [password.selectionStart, password.selectionEnd];
    details.replaceChildren(...parts.filter((part) => part !== null));
    if (typing && details.contains(password)) {
      password.focus({ preventScroll: true });
      password.setSelectionRange(from, to);
    }
    const now = details.querySelector(".people");
    if (now) now.scrollTop = scrollTop;
  }

  const keyOf = (address: string) => `${game} ${address}`;

  /** One field for all servers, drawn anew with each answer of the server. */
  const password = h("input", {
    type: "password",
    class: "line-field",
    autocomplete: "off",
    maxlength: "60",
    placeholder: app.text("servers.enterPassword"),
    "aria-label": app.text("servers.enterPassword"),
    on: {
      input: () => {
        if (chosen) keepPassword(chosen, password.value);
      },
      keydown: ({ key }) => {
        if (key === "Enter" && chosen) void join(chosen);
      },
    },
  });

  function keepPassword(address: string, word: string): void {
    if (word) passwords.set(keyOf(address), word);
    else passwords.delete(keyOf(address));
  }

  /** Also where the server does not say so, but the user typed it in or is
   *  about to type a password. */
  const asksForPassword = (address: string, says: boolean | null | undefined): boolean =>
    says === true || passwords.has(keyOf(address)) || document.activeElement === password ||
    (typeof says !== "boolean" && [...saved.typed, ...saved.favourites, ...saved.recent].some((known) => known.by_hand && known.address === address));

  function passwordLine(address: string, says: boolean): HTMLElement {
    const word = passwords.get(keyOf(address)) ?? "";
    if (password.value !== word) password.value = word;
    return h(
      "div",
      { class: "server-password" },
      says && h("p", { class: "note" }, icon("lock", 13), app.text("servers.password")),
      password,
    );
  }

  const toServer = (address: string, name: string) =>
    h("button", { type: "button", class: "link", on: { click: () => pick(address) } }, name);

  /** What can be joined in a hub without waiting in it. */
  function openMatches(hub: string): HTMLElement | null {
    const matches = matchesIn(hub);
    if (matches.length === 0) return null;
    return h(
      "ul",
      { class: "matches" },
      ...matches.map((entry) => {
        const { server } = entry;
        const what = `${server.mode} · ${mapOf(entry)} · ${playersOf(entry)}/${placesOf(entry)}`;
        return h("li", {}, toServer(server.address, what), h("small", {}, stateOf(server.hosted!)));
      }),
    );
  }

  function netcodeNote(): HTMLElement {
    return h(
      "p",
      { class: "note" },
      app.text("servers.netcodePlus"), " ",
      h("button", { type: "button", class: "link", on: { click: () => app.choose(game, "mods") } },
        app.text("servers.toMods")),
    );
  }

  function people(): HTMLElement | null {
    if (!visit) return visitProblem ? null : h("p", { class: "note" }, app.text("servers.asking"));
    if (visit.players.length === 0) {
      // One that does not say how many there are does not say "nobody".
      const some = visit.facts.players !== 0;
      return h("p", { class: "note" }, app.text(some ? "servers.noNames" : "servers.empty"));
    }
    const sorted = [...visit.players].sort((a, b) => b.score - a.score);
    return h(
      "ul",
      { class: "people" },
      ...sorted.map(({ name, score, ping, team, bot }) =>
        h(
          "li",
          { class: team === 0 ? "red" : team === 1 ? "blue" : "" },
          bot ? h("i", {}) : friendStar(name),
          h("span", {}, name),
          h("b", {}, String(score)),
          h("small", {}, bot ? app.text("servers.bot") : ping ? `${ping}` : "–"),
        ),
      ),
    );
  }

  function friendStar(name: string): HTMLElement {
    const friend = app.isFriend(name);
    const label = app.text(friend ? "friends.remove" : "friends.add");
    return h(
      "button",
      {
        type: "button",
        class: "star",
        tip: label,
        "aria-label": `${label}: ${name}`,
        "aria-pressed": String(friend),
        on: { click: () => app.setFriend(name, !friend) },
      },
      icon(friend ? "starred" : "star", 13),
    );
  }

  function countryName(country: string): string {
    try {
      return new Intl.DisplayNames(i18n.language, { type: "region" }).of(country) ?? country;
    } catch {
      return country;
    }
  }

  // ------------------------------------------- what the server plays with

  /** What the chosen server needs, once that is known. */
  let needs: { of: string; all: ForServer[] } | null = null;
  /** The server the missing things are fetched for. */
  let preparing: string | null = null;
  /** When the first bytes came, to tell how long the rest takes. */
  let began = 0;

  const missingFor = (address: string): ForServer[] =>
    needs?.of === address ? needs.all.filter(({ there, from }) => !there && from) : [];

  async function lookForNeeds(address: string): Promise<void> {
    if (!NEEDS_LOOKED_UP.includes(game) || !app.state.installed[game]) return;
    const entry = entries.get(address);
    const map = visit?.facts.map || entry?.server.map || "";
    const all = await commands.serverNeeds(game, map, visit?.mutators ?? []).catch(() => []);
    if (!alive() || chosen !== address) return;
    const before = JSON.stringify(needs);
    needs = { of: address, all };
    if (JSON.stringify(needs) !== before) drawDetails();
  }

  /** What the chosen server itself says it needs, and on which map. */
  let files: { of: string; map: string; now: ServerFiles } | null = null;
  /** The server that is asked for that right now. */
  let namesFiles: string | null = null;
  /** How far those files are. */
  let filesNow: ServerFilesProgress | null = null;
  /** Whether the user stopped what was on its way. */
  let stopped = false;

  /** `anew`: after something was fetched, which changes what is missing. */
  async function lookForFiles(address: string, anew = false): Promise<void> {
    if (!FILES_NAMED.includes(game) || !app.state.installed[game]) return;
    const map = visit?.facts.map || entries.get(address)?.server.map || "";
    if (namesFiles === address || (!anew && files?.of === address && files.map === map)) return;
    namesFiles = address;
    if (!anew) await new Promise((go) => setTimeout(go, STAYS));
    // Coming back to it within that time has started a round of its own.
    if (!alive() || chosen !== address || namesFiles !== address) return;
    if (files?.of !== address) drawDetails();
    const now = await commands.serverFiles(game, address, map).catch(() => null);
    if (!alive() || chosen !== address) return;
    namesFiles = null;
    files = now && { of: address, map, now };
    drawDetails();
  }

  /** What Deck16 can fetch from the place the server names. */
  const filesFor = (address: string) =>
    files?.of === address && files.now.can_fetch && files.now.missing.length > 0 ? files : null;

  /** The archive does not know how large its maps are; until the first byte
   *  comes, such a one counts as much as a usual map. */
  const USUAL_MAP = 8e6;
  const sizeOf = ({ from }: ForServer): number => {
    const coming = app.state.fetching[from!.entry.page];
    return from!.size || (coming?.step === "load" && coming.total) || USUAL_MAP;
  };

  /** How far the missing things are, all together. */
  function progressNow(address: string): { part: number; seconds: number | null } {
    const all = filesNow ? [] : missingFor(address);
    const total = filesNow?.total ?? all.reduce((sum, one) => sum + sizeOf(one), 0);
    let done = filesNow?.done ?? 0;
    for (const one of all) {
      const { from } = one;
      const coming = app.state.fetching[from!.entry.page];
      // Unpacking and laying it down count as loaded.
      if (coming) done += coming.step === "load" ? Math.min(coming.done, sizeOf(one)) : coming.step === "ask" ? 0 : sizeOf(one);
      else if (ownedFrom(app, from!.entry.page)) done += sizeOf(one);
    }
    if (done > 0 && began === 0) began = Date.now();
    const took = began ? (Date.now() - began) / 1000 : 0;
    const part = total > 0 ? done / total : 0;
    return { part, seconds: took > 1 && part > 0.02 ? Math.ceil((took / part) * (1 - part)) : null };
  }

  const readyBar = h("div", {});
  const readyText = h("span", { role: "status" });
  function drawProgress(): void {
    if (!preparing) return;
    const { part, seconds } = progressNow(preparing);
    const percent = Math.min(99, Math.floor(part * 100));
    css(readyBar, { transform: `scaleX(${part})` });
    readyText.textContent = [
      `${percent} %`,
      seconds !== null &&
        (seconds < 60
          ? app.text("servers.secondsLeft", { count: Math.max(1, seconds) })
          : app.text("servers.minutesLeft", { count: Math.ceil(seconds / 60) })),
    ].filter(Boolean).join(" · ");
  }

  /** Fetches what is missing. Answers whether everything it knew came. */
  async function prepare(address: string): Promise<boolean> {
    if (preparing) return false;
    preparing = address;
    began = 0;
    stopped = false;
    let all = true;
    const own = filesFor(address);
    if (own) filesNow = { done: 0, total: 0 };
    drawDetails();
    try {
      if (own) {
        const failed = await commands.serverFilesFetch(game, address, own.map, (now) => {
          filesNow = now;
          if (alive()) drawProgress();
        });
        all = failed === 0;
        if (failed > 0 && !stopped) toast(app.text("servers.filesFailed", { count: failed }));
      }
      for (const { from } of own ? [] : missingFor(address)) {
        if (stopped) break;
        const { entry, sha1 } = from!;
        if (!(await fetchMod(app, game, entry, sha1))) {
          all = false;
          continue;
        }
        const mod = ownedFrom(app, entry.page);
        if (mod) await fetchMissing(app, mod);
      }
    } catch (thrown) {
      all = false;
      toast(app.errorText(thrown));
    } finally {
      preparing = null;
      filesNow = null;
    }
    if (!alive()) return false;
    await Promise.all([lookForNeeds(address), lookForFiles(address, true)]);
    drawDetails();
    return all && !stopped;
  }

  function stopPreparing(address: string): void {
    stopped = true;
    void commands.cancelMod(address);
    for (const { from } of missingFor(address)) void commands.cancelMod(from!.entry.page);
  }

  /** How many files of the server are still missing, in a sentence. */
  function filesText(address: string): string | null {
    if (files?.of !== address) return namesFiles === address ? app.text("servers.filesAsking") : null;
    const { all, missing, can_fetch } = files.now;
    if (missing.length === 0) return app.text("servers.filesThere", { all });
    const size = i18n.size(missing.reduce((sum, one) => sum + one.size, 0));
    return app.text(can_fetch ? "servers.filesMissing" : "servers.filesOnlyGame", { count: missing.length, all, size });
  }

  /** Whether something is missing and the way to get it, in sight at once;
   *  then what the server plays with, each with a tick once it is there. */
  function needsList(address: string): HTMLElement | null {
    const said = filesText(address);
    const items = needs?.of === address ? needs.all : [];
    if (items.length === 0 && !said) return null;
    const own = filesFor(address);
    const complete = files?.of === address && files.now.missing.length === 0;
    const missing = own || complete ? [] : missingFor(address);
    const known = missing.every(({ from }) => from!.size > 0);
    const size = missing.reduce((sum, { from }) => sum + from!.size, 0);
    const unknown = !said && items.some(({ there, from }) => !there && !from);
    if (preparing === address) drawProgress();
    return h(
      "div",
      { class: "server-needs" },
      said && preparing !== address ? h("p", { class: "note" }, said) : null,
      preparing === address
        ? h(
            "div",
            { class: "server-ready" },
            readyText,
            h("div", { class: "install-bar" }, readyBar),
            button({ label: app.text("install.cancel"), icon: "close", small: true, onClick: () => stopPreparing(address) }),
          )
        : own
          ? button({
              label: app.text("servers.filesFetch", {
                size: i18n.size(own.now.missing.reduce((sum, one) => sum + one.size, 0)),
              }),
              icon: "download", small: true, disabled: !app.canVisit(game) || preparing !== null,
              onClick: () => void prepare(address),
            })
        : missing.length > 0
          ? button({
              label: known ? app.text("servers.getReady", { size: i18n.size(size) }) : app.text("servers.getReadyPlain"), icon: "download", small: true,
              disabled: !app.canVisit(game) || preparing !== null, onClick: () => void prepare(address),
            })
          : null,
      items.length > 0 ? h("b", {}, app.text("servers.needs")) : null,
      items.length === 0 ? null : h(
        "ul",
        {},
        ...items.map(({ name, there, from }) =>
          h(
            "li",
            { class: there || complete ? "there" : "" },
            h("i", { "aria-hidden": "true" }, there || complete ? icon("ok", 12) : null),
            h("span", {}, name),
            h("small", {}, there || complete ? app.text("servers.isThere") : from ? from.size > 0 && i18n.size(from.size) : app.text("servers.fromServer")),
          ),
        ),
      ),
      unknown ? h("p", { class: "note" }, app.text("servers.fromServerNote")) : null,
    );
  }

  // --------------------------------------------------------------- actions

  async function toggleFavourite(address: string): Promise<void> {
    try {
      takeSaved(await commands.setFavourite(game, address, !favourites.has(address)));
      if (!alive()) return;
      dropUnknown();
      draw();
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
  }

  async function join(address: string, watch = false): Promise<void> {
    if (!app.canVisit(game) || preparing) return;
    const word = passwords.get(keyOf(address)) ?? "";
    if (!passwordFits(word)) {
      toast(app.text("error.server-password-wrong"));
      return;
    }
    // Loading first is quicker than what the server sends, and shows how far
    // it is. Without it the game fetches everything itself, as ever.
    if (chosen === address && (filesFor(address) || missingFor(address).length > 0)) {
      await prepare(address);
      if (stopped) return;
    }
    if (!alive() || !app.canVisit(game)) return;
    await app.play(game, address, watch, null, word ? { password: word } : {});
    if (!alive()) return;
    takeSaved(await commands.savedServers(game));
  }

  /** The way to a server that is on no list. */
  function enter(): void {
    const cannot = app.canVisit(game)
      ? null
      : app.state.playing !== null
        ? app.text("servers.playing")
        : app.state.installed[game]
          ? app.text(app.hasServerPart(game) ? "game.incomplete" : "xmp.text")
          : app.text("servers.notInstalled", { game: gameName });
    const changed = (now: SavedServers) => {
      if (!alive()) return;
      takeSaved(now);
      addSaved(entries);
      dropUnknown();
      draw();
      wake();
    };
    enterServer(app, game, saved, cannot, life.signal, ({ address, saved: now, password: word, join: straight }) => {
      changed(now);
      keepPassword(address, word);
      if (chosen === address) void look();
      else pick(address);
      drawDetails();
      if (straight) void join(address);
    }, changed);
  }

  async function goQuick(): Promise<void> {
    if (quick.classList.contains("busy")) return;
    quick.classList.add("busy");
    try {
      const found = await commands.quickServer(game);
      if (!alive()) return;
      pick(found.address);
      toast(
        app.text("servers.quickFound", {
          name: found.facts.name,
          players: (found.facts.players ?? 0) - found.players.filter(({ bot }) => bot).length,
          ping: found.ping,
        }),
      );
      await join(found.address);
    } catch (thrown) {
      if (alive()) toast(app.errorText(thrown));
    } finally {
      quick.classList.remove("busy");
    }
  }

  // ------------------------------------------------------------------ life

  const timers = [
    setInterval(() => void look(), VISIT_EVERY),
    // The core alone decides whether it is time for a new list.
    setInterval(() => {
      if (!atRest() && list && Date.now() / 1000 > list.next) void load();
      else if (!atRest()) wake();
    }, 20_000),
  ];
  life.signal.addEventListener("abort", () => {
    timers.forEach(clearInterval);
    clearTimeout(wakeTimer);
  });
  document.addEventListener("visibilitychange", () => !document.hidden && wake(), on);
  const start = () => {
    body.closest(".servers")?.addEventListener(
      "games",
      () => {
        drawQuick();
        drawDetails();
        drawFriends();
        wake();
      },
      on,
    );
    body.closest(".servers")?.addEventListener("fetching", drawProgress, on);
    drawDetails();
    markOrder();
    draw();
    void load();
  };

  return {
    children: [
      h(
        "header",
        { class: "servers-head" },
        h("div", {}, h("h2", {}, app.text("nav.servers")), summary,
          ofPc ? h("p", { class: "note" }, app.text("servers.ofPc", { game: gameName })) : null,
          game === "unreal2" ? h("p", { class: "note" }, app.text("servers.xmp")) : null),
        h(
          "div",
          { class: "servers-ways" },
          button({
            label: app.text("servers.enter"),
            icon: "globe",
            tip: app.text("servers.enterTip"),
            onClick: enter,
          }),
          button({
            label: app.text("servers.refresh"),
            icon: "again",
            tip: app.text("servers.refreshTip"),
            onClick: refresh,
          }),
          quickSlot,
        ),
      ),
      h(
        "div",
        { class: "server-filters" },
        h("label", { class: "search" }, icon("search", 16), search),
        showFilter,
        modes,
        toggle("real", "servers.real", "servers.realTip"),
        toggle("free", "servers.free", "servers.freeTip"),
        toggle("open", "servers.open", "servers.openTip"),
      ),
      friends,
      recent,
      h(
        "div",
        { class: "server-body" },
        h(
          "div",
          { class: "glass server-list" },
          h("div", { class: "server-heads" }, ...heads),
          body,
        ),
        details,
      ),
      h(
        "footer",
        { class: "servers-foot" },
        stand,
        h("span", {}, app.text("servers.bots")),
        sourceLink,
        meetings.length > 0 && h("p", { class: "meetings" }, app.text("servers.meet"), ...meetings),
      ),
    ],
    start,
    destroy: () => life.abort(),
  };
}
