// SPDX-License-Identifier: GPL-3.0-only

// Maps, mods and everything else the community made: "Discover" looks
// through the Unreal Archive, "Library" holds what was fetched and switches
// it on and off. The covers at the side change the game.

import "./mods.css";

import type { App } from "../app.ts";
import { broughtIn } from "../components/brought.ts";
import { button, segment } from "../components/controls.ts";
import { essentialsShelf } from "../components/essentials.ts";
import { about, by, type Card, modCard, modImage, modPicture, warmModPictures } from "../components/mod-card.ts";
import { openMod } from "../components/mod-details.ts";
import { refreshMods } from "../components/mod-work.ts";
import { toast } from "../components/toast.ts";
import * as commands from "../core/commands.ts";
import type { ModEntry, ModKind } from "../core/types.ts";
import { KINDS, MOD_GAMES, type ModGame, modGameOf, playedMaps } from "../data/mods.ts";
import { ESSENTIALS } from "../data/essentials.ts";
import { type Pick, PICKS, type Ways } from "../data/picks.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";
import { modLibrary } from "./mod-library.ts";
import type { View } from "./view.ts";

/** The sites Deck16 can fetch from; what others have opens there. */
const FETCHED: readonly string[] = ["unrealarchive", "utcc"];
/** Results asked for at a time. */
const AT_ONCE = 24;
/** How long to wait for the next letter before the archive is asked. */
const TYPING = 450;
/** The archive goes no further into a list than this. */
const DEEPEST = 9000;
/** Maps from the servers that are looked up, and how many are shown. */
const LOOKED_UP = 14;
const PLAYED = 8;

type Side = "discover" | "library";

// Kept while the app runs, so that coming back finds everything as it was.
let side: Side = "discover";
const wishes = new Map<string, { words: string; kind: ModKind | null }>();
/** What most people look for; the other kinds come with one more click. */
const FIRST_KINDS: readonly (ModKind | null)[] = [null, "map", "gametype", "mutator", "skin"];
/** Whether the index is there, which also knows what is for grown-ups. */
let indexed: Promise<boolean> | null = null;
const played = new Map<string, Promise<{ entry: ModEntry; servers: number }[]>>();
const fresh = new Map<string, Promise<ModEntry[]>>();

/** The games whose players gave marks; for the others nobody knows. */
const RATED: readonly ModGame[] = ["ut99", "ut2003", "ut2004", "ut3"];
/** How many of the best liked are shown, and of what. */
const LIKED = 10;
const LIKED_KINDS: readonly [ModKind, TextKey][] = [["map", "mods.likedMaps"], ["model", "mods.likedModels"]];

/** What fans made of this very game, in a sentence of its own. */
const LEADS: Record<ModGame, TextKey> = {
  unreal: "mods.lead.unreal",
  ut99: "mods.lead.ut99",
  ut2003: "mods.lead.ut2003",
  ut2004: "mods.lead.ut2004",
  ut3: "mods.lead.ut3",
  ut4: "mods.lead.ut4",
};

/** Asks once and keeps the answer, but not a failure. */
function once<T>(answers: Map<string, Promise<T>>, game: string, ask: () => Promise<T>): Promise<T> {
  const before = answers.get(game);
  if (before) return before;
  const asked = ask();
  answers.set(game, asked);
  asked.catch(() => answers.delete(game));
  return asked;
}

/** The maps people play right now that can be had from the archive. */
async function playedNow(game: string) {
  let { servers } = await commands.storedServers(game);
  if (servers.length === 0) ({ servers } = await commands.serverList(game));
  const maps = playedMaps(servers, LOOKED_UP);
  const found = await Promise.all(
    maps.map(async ({ map, servers }) => {
      const { entries } = await commands.modsSearch({ game, kind: "map", words: map, offset: 0, limit: 10 });
      const same = entries.filter(({ name }) => name.toLowerCase() === map.toLowerCase());
      const entry = same.find(({ picture }) => picture) ?? same[0];
      return entry && { entry, servers };
    }),
  );
  return found.filter((one) => one !== undefined).slice(0, PLAYED);
}

export function modsView(app: App): View {
  const element = h("section", { class: "page mods", "aria-label": app.text("nav.mods") });
  let game: ModGame | null | undefined;
  let cards: Card[] = [];
  let library: ReturnType<typeof modLibrary> | null = null;
  /** Counts what was asked for last; answers to anything before stay out. */
  let turn = 0;
  let typing = 0;

  const card = (entry: ModEntry, note?: string): HTMLElement => {
    const own = entry.game ?? game!;
    // What Deck16 cannot bring itself opens on its site.
    const elsewhere = (entry.source !== undefined && !FETCHED.includes(entry.source)) ||
      !(MOD_GAMES as readonly string[]).includes(own);
    const open = () =>
      elsewhere
        ? void commands.openModPage(entry.page).catch((thrown: unknown) => toast(app.errorText(thrown)))
        : openMod(app, own, entry, picked(entry));
    const one = modCard(app, entry, open, note);
    cards.push(one);
    return one.element;
  };
  const picked = ({ page }: ModEntry) => {
    const pick = PICKS[game!]?.find(({ entry }) => entry.page === page);
    const text = pick?.text ?? ESSENTIALS[game!]?.find(({ entry }) => entry.page === page)?.text;
    return text ? { text: app.text(text) } : {};
  };
  const block = (title: TextKey, ...content: HTMLElement[]) =>
    h("section", { class: "block" }, h("h3", {}, app.text(title)), ...content);

  /** What the players liked best, of one kind and each with its picture. */
  const liked = async (game: ModGame, kind: ModKind): Promise<ModEntry[]> => {
    if (!RATED.includes(game) || !(await indexed)) return [];
    const { entries } = await commands.modsSearch({
      game, kind, words: "", offset: 0, limit: AT_ONCE, hideAdult: app.state.hideAdult,
    });
    return entries.filter(({ picture }) => picture).slice(0, LIKED);
  };

  // ---------------------------------------------------------------- picks

  const SYSTEMS: [keyof Ways, string][] = [["macos", "macOS"], ["windows", "Windows"], ["linux", "Linux"]];
  const WAY_TEXT = { tested: "pickWay.tested", community: "pickWay.community", untested: "pickWay.untested" } as const;

  /** How far it is tried on every system, and a quiet word if not here. */
  const ways = (pick: Pick): HTMLElement[] => {
    const here = SYSTEMS.find(([os]) => os === app.start.build.os);
    return [
      h("ul", { class: "pick-ways", "aria-label": app.text("mods.systems") },
        ...SYSTEMS.map(([os, name]) =>
          h("li", { class: pick.ways[os] }, h("i", { "aria-hidden": "true" }), h("b", {}, name), app.text(WAY_TEXT[pick.ways[os]])))),
      ...(here && pick.ways[here[0]] === "untested"
        ? [h("p", { class: "pick-hint" }, app.text("pickWay.hint", { system: here[1] }))]
        : []),
    ];
  };

  /** One of them large in its own picture, the others on a shelf below. */
  const picks = (all: readonly Pick[]): HTMLElement => {
    warmModPictures(all.flatMap(({ cover, entry }) => [cover ?? entry.picture ?? ""]).filter(Boolean));
    const stage = h("div", { class: "glass pick-hero" });
    const shelf = h("div", { class: "pick-shelf", role: "group", "aria-label": app.text("mods.picks") });
    const put = (pick: Pick) => {
      const { entry } = pick;
      stage.classList.remove("plain");
      const picture = modImage(pick.cover, 560, () => {
        picture.remove();
        stage.classList.add("plain");
      });
      stage.replaceChildren(
        picture,
        h(
          "div",
          { class: "pick-text" },
          h("small", {}, about(app, entry)),
          h("b", {}, entry.name),
          h("p", {}, app.text(pick.text)),
          ...ways(pick),
          h("div", {}, button({ label: app.text("mods.look"), kind: "primary", onClick: () => openMod(app, game!, entry, picked(entry)) })),
        ),
      );
      [...shelf.children].forEach((one, i) => one.setAttribute("aria-pressed", String(all[i] === pick)));
    };
    shelf.append(
      ...all.map((pick) =>
        h(
          "button",
          { type: "button", class: "mod-card pick-tile", on: { click: () => put(pick) } },
          modPicture(app, pick.entry, pick.cover ?? pick.entry.picture),
          h("b", {}, pick.entry.name),
          h("span", { class: "mod-kind" }, by(pick.entry) || app.text(KINDS[pick.entry.kind].one)),
        ),
      ),
    );
    put(all[0]!);
    return h("div", { class: "picks" }, stage, all.length > 1 && shelf);
  };

  // ------------------------------------------------------------- discover

  const discover = (game: ModGame): HTMLElement => {
    const wish = wishes.get(game) ?? { words: "", kind: null };
    wishes.set(game, wish);
    const room = h("div", { class: "mod-room" });

    const search = h("input", {
      type: "search", placeholder: app.text("mods.search"), "aria-label": app.text("mods.search"),
      spellcheck: "false", autocomplete: "off", maxlength: "60",
      on: {
        input: () => {
          wish.words = search.value;
          clearTimeout(typing);
          typing = window.setTimeout(draw, TYPING);
        },
      },
    });
    search.value = wish.words;

    const kinds: [ModKind | null, TextKey][] = [
      [null, "mods.all"],
      ...(Object.entries(KINDS) as [ModKind, { many: TextKey }][]).map(([kind, { many }]): [ModKind, TextKey] => [kind, many]),
    ];
    const chips = kinds.map(([kind, label]) =>
      h(
        "button",
        {
          type: "button", class: "chip", "aria-pressed": String(wish.kind === kind),
          on: {
            click: () => {
              wish.kind = kind;
              chips.forEach((chip, i) => chip.setAttribute("aria-pressed", String(kinds[i]![0] === kind)));
              draw();
            },
          },
        },
        app.text(label),
      ),
    );
    const others = chips.filter((_, i) => !FIRST_KINDS.includes(kinds[i]![0]));
    const moreKinds = h(
      "button",
      {
        type: "button", class: "chip", "aria-label": app.text("mods.moreKinds"), tip: app.text("mods.moreKinds"),
        on: {
          click: () => {
            others.forEach((chip) => (chip.hidden = false));
            moreKinds.remove();
            others[0]?.focus();
          },
        },
      },
      "…",
    );
    const hidden = FIRST_KINDS.includes(wish.kind);
    others.forEach((chip) => (chip.hidden = hidden));

    const scope = h("div", { class: "mod-scope", hidden: true });
    indexed ??= commands.modsEverywhere().catch(() => false);
    void indexed.then((can) => {
      if (!can) return;
      scope.hidden = false;
      // The one filter for what is for grown-ups: shown, marked, unless hidden here.
      const adult = segment<"show" | "hide">(
        app.text("mods.adult"),
        [
          { value: "show", label: app.text("mods.adultShow") },
          { value: "hide", label: app.text("mods.adultHide") },
        ],
        app.state.hideAdult ? "hide" : "show",
        (value) => {
          app.setHideAdult(value === "hide");
          draw();
        },
      );
      adult.classList.add("mod-adult-filter");
      adult.title = app.text("mods.adultTip");
      scope.replaceChildren(h("span", {}, app.text("mods.adult")), adult);
    });

    /** Opens a map nobody looked for, best one with a picture. */
    const surprise = async (): Promise<void> => {
      const ask = (offset: number, limit: number) =>
        commands.modsSearch({ game, kind: "map", words: "", offset, limit });
      try {
        const { total } = await ask(0, 1);
        const { entries } = await ask(Math.floor(Math.random() * Math.max(1, Math.min(total, DEEPEST) - AT_ONCE)), AT_ONCE);
        const seen = entries.filter(({ picture }) => picture);
        const from = seen.length > 0 ? seen : entries;
        const entry = from[Math.floor(Math.random() * from.length)];
        if (entry && element.isConnected) openMod(app, game, entry, { again: () => void surprise() });
      } catch (thrown) {
        failed(thrown);
      }
    };

    /** What stands there when nobody looks for anything yet. */
    const front = (now: number) => {
      const live = h("div", {});
      const news = h("div", {});
      const best = LIKED_KINDS.map(([kind, title]) => {
        const place = h("div", {});
        void liked(game, kind).then(
          (entries) => {
            if (now !== turn || entries.length < LIKED / 2) return;
            warmModPictures(entries.map(({ picture }) => picture!));
            place.replaceChildren(
              block(title, h("div", { class: "mod-cards" }, ...entries.map((entry) => card(entry)))),
            );
          },
          () => {},
        );
        return place;
      });
      const own = PICKS[game];
      const basics = ESSENTIALS[game];
      const shelf = basics.length > 0 &&
        essentialsShelf(app, game, basics, ({ entry, size }) => card(entry, app.state.i18n.size(size)));
      if (shelf) cards.push(shelf);
      room.replaceChildren(
        ...(shelf ? [block("mods.essentials", shelf.element)] : []),
        ...(own.length > 0 ? [block("mods.picks", picks(own))] : []), live, ...best, news);
      if (app.start.server_games.includes(game)) {
        once(played, game, () => playedNow(game)).then(
          (maps) => {
            if (now !== turn || maps.length === 0) return;
            warmModPictures(maps.flatMap(({ entry }) => (entry.picture ? [entry.picture] : [])));
            live.replaceChildren(
              block("mods.live", h("div", { class: "mod-cards" },
                ...maps.map(({ entry, servers }) =>
                  card(entry, servers === 1 ? app.text("mods.liveOne") : app.text("mods.liveMany", { count: servers }))))),
            );
          },
          () => {},
        );
      }
      once(fresh, game, () => commands.modsNews(game)).then(
        (entries) => {
          if (now !== turn || entries.length === 0) return;
          warmModPictures(entries.flatMap(({ picture }) => (picture ? [picture] : [])));
          news.replaceChildren(
            block("mods.fresh", h("div", { class: "mod-cards" }, ...entries.slice(0, 12).map((entry) => card(entry)))),
          );
        },
        () => {},
      );
    };

    const failed = (thrown: unknown) =>
      room.replaceChildren(
        h("div", { class: "far-note", role: "status" }, h("p", {}, app.errorText(thrown)),
          button({ label: app.text("activity.again"), small: true, onClick: draw })),
      );

    const results = (now: number) => {
      const grid = h("div", { class: "mod-cards" });
      const count = h("p", { class: "note", role: "status" }, app.text("mods.asking"));
      const more = button({ label: app.text("mods.more"), onClick: () => load() });
      more.hidden = true;
      room.replaceChildren(count, grid, h("div", { class: "mod-next" }, more));
      const there = new Set<string>();
      let offset = 0;
      const load = async () => {
        try {
          const { total, entries } = await commands.modsSearch({
            game, kind: wish.kind, words: wish.words, offset, limit: AT_ONCE,
            hideAdult: app.state.hideAdult,
          });
          if (now !== turn) return;
          offset += AT_ONCE;
          const last = Math.min(total, DEEPEST);
          count.textContent = total === 0 ? app.text("mods.nothing") : app.text("mods.found", {
            count: new Intl.NumberFormat(app.state.i18n.language).format(total),
          });
          // Something new may have moved the others on by one.
          grid.append(...entries.filter(({ page }) => !there.has(page)).map((entry) => card(entry)));
          entries.forEach(({ page }) => there.add(page));
          more.hidden = offset >= last;
        } catch (thrown) {
          if (now !== turn) return;
          if (there.size === 0) failed(thrown);
          else count.textContent = app.errorText(thrown);
        }
      };
      void load();
    };

    const draw = () => {
      clearTimeout(typing);
      const now = (turn += 1);
      cards = [];
      if (wish.kind === null && wish.words.trim().length < 2) front(now);
      else results(now);
    };
    draw();
    return h(
      "div",
      {},
      h(
        "div",
        { class: "mod-find" },
        h("label", { class: "search" }, icon("search", 16), search),
        button({ label: app.text("mods.surprise"), icon: "quick", tip: app.text("mods.surpriseTip"), onClick: surprise }),
      ),
      h("div", { class: "chips", role: "group", "aria-label": app.text("mods.kinds") }, ...chips, hidden && moreKinds, scope),
      room,
      h("p", { class: "note" }, app.text("mods.source")),
    );
  };

  // ----------------------------------------------------------------- page

  const furnish = () => {
    const now = modGameOf(app.title);
    if (now === game) return;
    game = now;
    element.scrollTop = 0;
    draw();
  };

  const count = () => (game ? broughtIn(app, [game]).length : 0);
  const libraryLabel = () => (count() > 0 ? app.text("mods.libraryCount", { count: count() }) : app.text("mods.library"));

  const draw = () => {
    turn += 1;
    clearTimeout(typing);
    cards = [];
    library = null;
    const head = [h("p", { class: "room" }, app.text("nav.mods")), h("h2", {}, app.title.name)];
    if (!game) {
      element.replaceChildren(
        ...head,
        h("p", { class: "lead" }, app.text("mods.notForGame", { game: app.title.name })),
        h("div", { class: "find-buttons" },
          ...MOD_GAMES.map((id) => button({ label: app.nameOf(id), onClick: () => app.choose(id) }))),
      );
      return;
    }
    const sides = segment<Side>(
      app.text("nav.mods"),
      [
        { value: "discover", label: app.text("mods.discover") },
        { value: "library", label: libraryLabel() },
      ],
      side,
      (chosen) => {
        side = chosen;
        draw();
      },
    );
    sides.classList.add("mod-sides");
    let body: HTMLElement;
    if (side === "library") {
      library = modLibrary(app, game, () => {
        side = "discover";
        draw();
      });
      body = library.element;
    } else body = discover(game);
    element.replaceChildren(...head, h("p", { class: "lead" }, app.text(LEADS[game])), sides, body);
  };

  return {
    element,
    shown: () => {
      furnish();
      void refreshMods(app);
    },
    update: (_, changed) => {
      if (changed.has("game")) furnish();
      if (changed.has("mods") || changed.has("styles")) {
        const label = element.querySelector(".mod-sides button:last-child");
        if (label) label.textContent = libraryLabel();
      }
      if (changed.has("mods") || changed.has("fetching")) cards.forEach((one) => one.update());
      if (["mods", "styles", "installed", "playing", "fetching"].some((key) => changed.has(key as "mods"))) library?.update();
    },
    destroy: () => {
      turn += 1;
      clearTimeout(typing);
    },
  };
}
