// SPDX-License-Identifier: GPL-3.0-only

// The Vault: a room for each game, with a showcase, the manuals and the
// stories. The covers at the side lead from room to room.

import "./vault.css";

import type { App } from "../app.ts";
import { createBox } from "../components/box.ts";
import { button } from "../components/controls.ts";
import { lookCloser } from "../components/closer.ts";
import { buildPiece, picturesOf, type Space } from "../components/exhibit.ts";
import { slides } from "../components/slides.ts";
import { coming, farPicture, missing } from "../components/far-picture.ts";
import { bookCover, frontOf, openBook } from "../components/reader.ts";
import type { Edition, Game } from "../data/games.ts";
import type { Title } from "../data/titles.ts";
import { systemOf } from "../data/titles.ts";
import { type Book, type Look, type Piece, ROOMS, type Story } from "../data/vault.ts";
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
          box = await buildPiece(piece, space, again);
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
      const flat = "piece" in show && show.piece.kind !== "box";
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

    /** One more thing to see: whole, over a blurred copy of itself. */
    const tile = (one: Item, on: boolean, click: () => void) => {
      const first = one.shows[0]!;
      const frame = h("span", { class: "mod-frame waiting", "aria-hidden": "true" });
      const it = h(
        "button",
        { type: "button", class: "mod-card piece", "aria-pressed": String(on), on: { click } },
        frame,
        h("b", { title: one.name }, one.name),
        h("span", { class: "mod-kind", title: one.origin }, one.origin),
      );
      const show = (src: string) => {
        const copy = (kind: string) => h("img", { class: kind, src, alt: "", draggable: "false" });
        frame.classList.remove("waiting");
        frame.replaceChildren(copy("behind"), copy("whole"));
      };
      if ("game" in first) {
        const src = app.picture(first.edition.front);
        if (src) show(src);
      } else {
        if (first.piece.kind === "disc") frame.classList.add("round");
        farPicture(`${picturesOf(first.piece)[0]}/small`).then(
          ({ src }) => show(src),
          // Without it there is still the box of the game to look at.
          () => {
            const box = frontOf(app);
            frame.classList.remove("waiting", "round");
            if (box) show(box);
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
                    if ("piece" in show) lookCloser(app, show.note ?? item.name, picturesOf(show.piece)[0]!);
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
    const { element: dots, go } = slides(app, stage, items.map((one) => one.name), (index) => {
      item = items[index]!;
      show = item.shows[0]!;
      tell();
      // The first is put there as soon as there is a place for it.
      if (!first) void put();
      first = false;
    });
    choose = go;
    return h("div", {}, stage, dots, items.length > 1 && row);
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
    const room = ROOMS[title.id] ?? { exhibits: [], books: [], stories: [] };
    const rare = room.exhibits.map(
      (exhibit): Item => ({
        name: name(exhibit.name),
        origin: app.text(exhibit.origin),
        text: app.text(exhibit.text),
        link: exhibit.source.link,
        shows: exhibit.looks.map(({ piece, note }: Look) => ({ piece, note: note ? app.text(note) : null })),
      }),
    );
    const items = [...rare, ...ownBoxes(title)];
    element.replaceChildren(
      h("p", { class: "room" }, app.text("nav.vault")),
      h("h2", {}, title.name),
      h("p", { class: "lead" }, app.text("vault.lead")),
      ...(items.length > 0 ? [block("vault.showcase", showcase(items))] : []),
      ...(room.books.length > 0
        ? [block("vault.books", h("div", { class: "booklets" }, ...room.books.map(onShelf)))]
        : []),
      ...(room.stories.length > 0
        ? [block("vault.stories", h("div", { class: "stories" }, ...room.stories.map(story)))]
        : []),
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
