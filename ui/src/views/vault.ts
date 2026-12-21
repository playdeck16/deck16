// SPDX-License-Identifier: GPL-3.0-only

// The Vault: a room for each game, with a showcase, the manuals and the
// stories. The covers at the side lead from room to room.

import "./vault.css";

import type { App } from "../app.ts";
import { createBox, logoPlate } from "../components/box.ts";
import { button } from "../components/controls.ts";
import { lookCloser } from "../components/closer.ts";
import { buildPiece, isHere, picturesOf, type Space } from "../components/exhibit.ts";
import { slides } from "../components/slides.ts";
import { coming, farPicture, missing } from "../components/far-picture.ts";
import { openGallery, shotsOf } from "../components/gallery.ts";
import { bookCover, hasBook, openBook } from "../components/reader.ts";
import type { Edition, Game } from "../data/games.ts";
import type { Title } from "../data/titles.ts";
import { systemOf } from "../data/titles.ts";
import { type Book, type Extra, type Look, type Piece, ROOMS, type Saga, type Story } from "../data/vault.ts";
import { css, h } from "../design/dom.ts";
import { BoxMotion } from "../motion/box-motion.ts";
import type { TextKey } from "../i18n/index.ts";
import type { View } from "./view.ts";

/** What the showcase can hold: something from far away, or a box of ours. */
type Show = { piece: Piece; note: string | null } | { game: Game; edition: Edition; note: string };

interface Item {
  name: string;
  origin: string;
  text: string;
  link: string | null;
  shows: Show[];
}

export function vault(app: App): View {
  const element = h("section", { class: "page vault", "aria-label": app.text("nav.vault") });
  let motion: BoxMotion | null = null;
  let shown: Title | null = null;
  /** Counts what was put into the showcase; what comes late stays out. */
  let turn = 0;
  let refit = () => {};

  const name = (it: string | { text: TextKey }) => (typeof it === "string" ? it : app.text(it.text));
  const source = (link: string, where: string) =>
    h(
      "button",
      { type: "button", class: "link", on: { click: () => void app.openLink(link) } },
      app.text("vault.source", { name: where }),
    );

  // ------------------------------------------------------------ showcase

  /** Every box of this game that Deck16 has a picture of. */
  const ownBoxes = (title: Title): Item[] => {
    const shows = title.versions.flatMap((game) =>
      game.look.editions
        .filter((edition) => !edition.madeUp && app.picture(edition.front))
        .map((edition) => ({
          game,
          edition,
          note: [systemOf(game), app.editionTitle(edition), app.editionOrigin(edition)].filter(Boolean).join(" · "),
        })),
    );
    if (shows.length === 0) return [];
    return [{ name: app.text("vault.boxes"), origin: title.name, text: app.text("vault.boxesText"), link: null, shows }];
  };

  const showcase = (items: Item[]): HTMLElement => {
    const stand = h("div", { class: "stand" });
    const caption = h("div", { class: "caption" });
    const row = h("div", { class: "pieces", role: "group", "aria-label": app.text("vault.more") });
    let item = items[0]!;
    let show = item.shows[0]!;
    let choose: (index: number) => void = () => {};

    const put = async (again = false) => {
      const now = (turn += 1);
      motion?.destroy();
      motion = null;
      const space: Space = {
        width: Math.max(200, stand.clientWidth - 130),
        height: Math.max(180, Math.min(stand.clientHeight - 110, 420)),
      };
      let box: HTMLElement;
      if ("game" in show) {
        const { game, edition } = show;
        const room = Math.min(space.height, space.width / edition.width);
        box = createBox(app, game, Math.round(room), edition);
      } else {
        const { piece } = show;
        const slow = setTimeout(() => now === turn && stand.replaceChildren(coming(app)), 150);
        try {
          box = await buildPiece(app, piece, space, again);
        } catch {
          if (now === turn) stand.replaceChildren(missing(app, () => void put(true)));
          return;
        } finally {
          clearTimeout(slow);
        }
      }
      if (now !== turn || !element.isConnected) return;
      const body = h("div", { class: "body" }, box);
      const grip = h("div", { class: "float" }, body);
      stand.replaceChildren(grip, h("div", { class: "plinth", "aria-hidden": "true" }));
      const flat = "piece" in show && (show.piece.kind === "disc" || show.piece.kind === "sheet");
      motion = new BoxMotion({ box, grip, body, pad: null }, flat ? { x: -3, y: -9 } : { x: -5, y: 18 });
    };
    refit = () => void put();

    const small = (one: Show, label: string, on: boolean, click: () => void) => {
      const it = h("button", { type: "button", "aria-label": label, tip: label, "aria-pressed": String(on), on: { click } });
      if ("game" in one) it.style.backgroundImage = `url("${app.picture(one.edition.front)}")`;
      else {
        const { piece } = one;
        if (piece.kind === "disc") it.classList.add("round");
        farPicture(`${picturesOf(piece)[0]}/small`).then(
          ({ src }) => css(it, { "background-image": `url("${src}")` }),
          () => it.append(h("span", {}, label)),
        );
      }
      return it;
    };

    /**
     * One more thing to see. It stands in the light as in the showcase, a
     * box as a box, before the scene of the game.
     */
    const tile = (one: Item, on: boolean, click: () => void) => {
      const ground = h("span", { class: "ground", "aria-hidden": "true" });
      const it = h(
        "button",
        { type: "button", class: "piece", "aria-pressed": String(on), on: { click } },
        ground,
        h("span", { class: "piece-text" }, h("small", {}, one.origin), h("b", {}, one.name)),
      );
      const scene = app.picture(`bgs/${app.title.versions[0].look.backdrop}.jpg`);
      if (scene) css(it, { "--scene": `url("${scene}")` });
      const stands = (box: HTMLElement, round = false) => h("span", { class: `stands${round ? " round" : ""}` }, box);
      const [first] = one.shows;
      if (first && "game" in first) {
        // The boxes of the game: one behind the other.
        const some = one.shows.slice(0, 3).flatMap((show) => ("game" in show ? [show] : []));
        ground.classList.add("many");
        ground.replaceChildren(
          ...some.map(({ game, edition }) => stands(createBox(app, game, Math.round(Math.min(136, 150 / edition.width)), edition))),
        );
      } else if (first) {
        const { piece } = first;
        const space = piece.kind === "sheet" ? { width: 230, height: 128 } : { width: 176, height: 136 };
        buildPiece(app, piece, space, false, true).then(
          (box) => ground.replaceChildren(stands(box, piece.kind === "disc" || piece.kind === "sheet")),
          () => {
            const { look, name } = app.title.versions[0];
            ground.replaceChildren(logoPlate(app, look.logo, name));
          },
        );
      }
      return it;
    };

    const tell = () => {
      const pieces = item.shows.map((one, i) =>
        small(one, one.note ?? `${item.name} ${i + 1}`, one === show, () => {
          show = one;
          tell();
          void put();
        }),
      );
      caption.replaceChildren(
        h("small", {}, item.origin),
        h("b", {}, item.name),
        h("p", {}, item.text),
        ...(show.note ? [h("p", { class: "seen" }, show.note)] : []),
        ...(pieces.length > 1
          ? [h("div", { class: "looks", role: "group", "aria-label": app.text("vault.looks") }, ...pieces)]
          : []),
        h(
          "div",
          { class: "ways" },
          ..."piece" in show
            ? [
                button({
                  label: app.text("vault.closer"),
                  icon: "search",
                  small: true,
                  onClick: () => {
                    // Every side of every look, one after the other.
                    const all = item.shows.flatMap((one) =>
                      "piece" in one
                        ? picturesOf(one.piece).map((name) => ({ name, title: one.note ?? item.name, one }))
                        : []);
                    lookCloser(app, all, Math.max(0, all.findIndex(({ one }) => one === show)), (index) => {
                      const { one } = all[index]!;
                      if (one === show) return;
                      show = one;
                      tell();
                      void put();
                    });
                  },
                }),
              ]
            : [],
          ...(item.link ? [source(item.link, "Internet Archive")] : []),
        ),
      );
      if (items.length > 1) {
        row.replaceChildren(
          ...items.map((one, index) => {
            const on = one === item;
            return tile(one, on, () => !on && choose(index));
          }),
        );
      }
    };
    const stage = h("div", { class: "glass showcase" }, stand, caption);
    let first = true;
    const { element: large, go } = slides(app, stage, items.map((one) => one.name), (index) => {
      item = items[index]!;
      show = item.shows[0]!;
      tell();
      // The first is put there as soon as there is a place for it.
      if (!first) void put();
      first = false;
    });
    choose = go;
    return h("div", {}, large, items.length > 1 && row);
  };

  // ----------------------------------------------------- books, stories

  const onShelf = (book: Book) => {
    const cover = h("div", { class: "booklet-cover", style: { "--ratio": String(book.ratio) } }, bookCover(app, book));
    return h(
      "button",
      { type: "button", class: "booklet", on: { click: () => openBook(app, book) } },
      cover,
      h(
        "span",
        { class: "booklet-text" },
        h("b", {}, book.name),
        h("span", {}, app.text(book.about)),
        h("span", { class: "open" }, app.text("vault.open"), " · ", app.text("vault.pages", { count: String(book.papers.length) })),
      ),
    );
  };

  // ------------------------------------------- the game's story, its making

  /** A cover of our own: the scene of the game and its logo. */
  const madeCover = ({ scene, logo }: { scene: string; logo: string }) => {
    const behind = app.picture(scene);
    const before = app.picture(logo);
    if (!behind) return logoPlate(app, logo, app.title.name);
    return h(
      "div",
      { class: "made-scene", "aria-hidden": "true" },
      h("img", { src: behind, alt: "", draggable: "false", loading: "lazy" }),
      before && h("img", { class: "logo", src: before, alt: "", draggable: "false" }),
    );
  };

  const saga = (one: Saga) =>
    h(
      "article",
      { class: "glass saga" },
      h("div", { class: "saga-cover" }, madeCover(one)),
      h(
        "div",
        { class: "saga-text" },
        h("h4", {}, app.text(one.title)),
        h("p", {}, app.text(one.text)),
        h("div", { class: "ways" }, ...one.sources.map(({ link, name: where }) => source(link, where))),
      ),
    );

  const WAYS = { gallery: "vault.look", video: "vault.watch", talk: "vault.listen", article: "vault.read" } as const;

  const extra = (one: Extra) => {
    const shots = shotsOf(app, one);
    const title = name(one.name);
    const cover = one.cover && app.picture(`vault/${one.cover}_show.webp`);
    const open = () => (shots.length > 0 ? openGallery(app, title, shots) : void app.openLink(one.source.link));
    const label = app.text(one.kind === "gallery" && shots.length === 0 ? "vault.watch" : WAYS[one.kind]);
    return h(
      "article",
      { class: "extra" },
      h(
        "button",
        { type: "button", class: "extra-cover", "aria-label": `${title}: ${label}`, on: { click: open } },
        cover ? h("img", { src: cover, alt: "", draggable: "false", loading: "lazy" }) : madeCover(one),
        shots.length > 0 && h("span", { class: "count" }, app.text("vault.pictures", { count: String(shots.length) })),
      ),
      h("small", {}, app.text(one.origin)),
      h("h4", {}, title),
      h("p", {}, app.text(one.text)),
      h(
        "div",
        { class: "ways" },
        button({ label, icon: shots.length > 0 ? "search" : "globe", small: true, onClick: open }),
        shots.length > 0 && source(one.source.link, one.id === "concept" ? "PC Gamer" : "Internet Archive"),
      ),
    );
  };

  const story = ({ when, title, text, source: { link, name: where } }: Story) =>
    h(
      "article",
      { class: "story" },
      h("span", { class: "when" }, name(when)),
      h("div", {}, h("h4", {}, app.text(title)), h("p", {}, app.text(text)), source(link, where)),
    );

  const block = (title: TextKey, ...content: HTMLElement[]) =>
    h("section", { class: "block" }, h("h3", {}, app.text(title)), ...content);

  // ---------------------------------------------------------------- room

  const furnish = () => {
    const title = app.title;
    if (title === shown) return;
    shown = title;
    turn += 1;
    motion?.destroy();
    motion = null;
    refit = () => {};
    const room = ROOMS[title.id] ?? { sagas: [], extras: [], exhibits: [], books: [], stories: [] };
    const books = room.books.filter((book) => hasBook(app, book));
    const rare = room.exhibits.map(
      (exhibit): Item => ({
        name: name(exhibit.name),
        origin: app.text(exhibit.origin),
        text: app.text(exhibit.text),
        link: exhibit.source.link,
        shows: exhibit.looks.filter(({ piece }) => isHere(app, piece)).map(({ piece, note }: Look) => ({ piece, note: note ? app.text(note) : null })),
      }),
    );
    const items = [...rare.filter(({ shows }) => shows.length > 0), ...ownBoxes(title)];
    element.replaceChildren(
      h("p", { class: "room" }, app.text("nav.vault")),
      h("h2", {}, title.name),
      h("p", { class: "lead" }, app.text("vault.lead")),
      ...(items.length > 0 ? [block("vault.showcase", showcase(items))] : []),
      ...(room.sagas.length + room.stories.length > 0
        ? [
            block(
              "vault.stories",
              ...room.sagas.map(saga),
              ...(room.stories.length > 0 ? [h("div", { class: "stories" }, ...room.stories.map(story))] : []),
            ),
          ]
        : []),
      ...(room.extras.length > 0
        ? [block("vault.behind", h("div", { class: "extras" }, ...room.extras.map(extra)))]
        : []),
      ...(books.length > 0 ? [block("vault.books", h("div", { class: "booklets" }, ...books.map(onShelf)))] : []),
      h("p", { class: "note" }, app.text("vault.note")),
    );
    element.scrollTop = 0;
    refit();
  };

  const listeners = new AbortController();
  const on = { signal: listeners.signal };
  document.addEventListener("pointermove", (event) => motion?.follow(event), on);
  let resizing = 0;
  addEventListener(
    "resize",
    () => {
      clearTimeout(resizing);
      resizing = window.setTimeout(() => refit(), 200);
    },
    on,
  );

  return {
    element,
    shown: furnish,
    update: (_, changed) => {
      if (changed.has("game")) furnish();
    },
    destroy: () => {
      turn += 1;
      clearTimeout(resizing);
      listeners.abort();
      motion?.destroy();
    },
  };
}
