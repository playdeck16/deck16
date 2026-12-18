// SPDX-License-Identifier: GPL-3.0-only

// The Vault: a room for each game, with a showcase, the manuals and the
// stories. The covers at the side lead from room to room.

import "./vault.css";

import type { App } from "../app.ts";
import { createBox } from "../components/box.ts";
import { button } from "../components/controls.ts";
import { lookCloser } from "../components/closer.ts";
import { buildPiece, picturesOf, type Space } from "../components/exhibit.ts";
import { coming, farPicture, missing } from "../components/far-picture.ts";
import { bookCover, openBook } from "../components/reader.ts";
import type { Edition, Game } from "../data/games.ts";
import type { Title } from "../data/titles.ts";
import { systemOf } from "../data/titles.ts";
import { type Book, type Look, type Piece, ROOMS, type Story } from "../data/vault.ts";
import { soundtrack } from "../core/commands.ts";
import { playable } from "../core/music.ts";
import type { Soundtrack } from "../core/types.ts";
import { css, h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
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

/** A word about the music of each game, in the user's language. */
/** Where the titles and makers of each game's music come from. */
const CREDITS: Record<string, { link: string }> = {
  unreal: { link: "music-unreal" },
  ut99: { link: "music-ut99" },
  ut2004: { link: "music-ut2004" },
  ut3: { link: "music-ut3" },
  uc: { link: "music-uc" },
  uc2: { link: "music-uc2" },
};

const INTROS: Record<string, TextKey> = {
  unreal: "music.intro.unreal",
  ut99: "music.intro.ut99",
  ut2003: "music.intro.ut2003",
  ut2004: "music.intro.ut2004",
  ut3: "music.intro.ut3",
  ut4: "music.intro.ut4",
  uc: "music.intro.uc",
  uc2: "music.intro.uc2",
};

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
        .filter((edition) => app.picture(edition.front))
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

    /** One more thing to see: its picture in its own shape, and its name. */
    const tile = (one: Item, on: boolean, click: () => void) => {
      const first = one.shows[0]!;
      const frame = h("span", { class: "piece-picture waiting", "aria-hidden": "true" });
      const it = h(
        "button",
        { type: "button", class: "piece", "aria-pressed": String(on), on: { click } },
        frame,
        h("small", {}, one.origin),
        h("b", {}, one.name),
      );
      const show = (src: string) => {
        frame.classList.remove("waiting");
        frame.replaceChildren(h("img", { src, alt: "", draggable: "false" }));
      };
      if ("game" in first) {
        const src = app.picture(first.edition.front);
        if (src) show(src);
      } else {
        if (first.piece.kind === "disc") frame.classList.add("round");
        farPicture(`${picturesOf(first.piece)[0]}/small`).then(
          ({ src }) => show(src),
          () => frame.remove(),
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
          ...items.map((one) => {
            const on = one === item;
            return tile(one, on, () => {
              if (one === item) return;
              item = one;
              show = one.shows[0]!;
              tell();
              void put();
            });
          }),
        );
      }
    };
    tell();
    return h("div", {}, h("div", { class: "glass showcase" }, stand, caption), items.length > 1 && row);
  };

  // ----------------------------------------------------- books, stories

  const onShelf = (book: Book) => {
    const cover = h("div", { class: "booklet-cover", style: { "--ratio": String(book.ratio) } }, bookCover(app, book));
    return h(
      "button",
      { type: "button", class: "booklet", on: { click: () => openBook(app, book) } },
      cover,
      h("b", {}, book.name),
      h("span", {}, app.text(book.about)),
      h("span", { class: "open" }, app.text("vault.open"), " · ", app.text("vault.pages", { count: String(book.papers.length) })),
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

  // ----------------------------------------------------------- soundtrack

  /** The music of the game: a word about it, every title, who made it. */
  const music = (list: Soundtrack): HTMLElement => {
    const playing = list.tracks.filter((track) => track.number !== undefined);
    const own = playable(list);
    const intro = INTROS[list.game];
    const rows = list.tracks.map((track, at) => {
      const index = own.indexOf(track);
      const current = () => app.music.state.game === list.game && app.music.state.index === index;
      const parts = [
        h("span", { class: "track-number", "aria-hidden": "true" }, String(at + 1).padStart(2, "0")),
        index >= 0 ? h("span", { class: "track-play", "aria-hidden": "true" }, icon("play", 11)) : null,
        h(
          "span",
          { class: "track-text" },
          h("span", { class: "track-title" }, track.title),
          h(
            "small",
            { class: "track-by" },
            track.composer ?? "",
            track.uncertain ? h("abbr", { tip: app.text("vault.soundtrackUncertain") }, " ?") : null,
          ),
        ),
      ];
      const line =
        index >= 0
          ? h(
              "button",
              {
                type: "button",
                class: "track",
                "aria-label": app.text("vault.soundtrackPlay", { title: track.title }),
                on: { click: () => void app.music.play(list.game, index) },
              },
              ...parts,
            )
          : h("div", { class: "track" }, ...parts);
      const row = h("li", {}, line);
      const mark = () => row.toggleAttribute("data-current", index >= 0 && current());
      mark();
      return { row, mark };
    });
    const credits = CREDITS[list.game]?.link;
    const block = h(
      "section",
      { class: "block soundtrack" },
      h("h3", {}, app.text("vault.soundtrack")),
      h("p", { class: "soundtrack-intro" }, intro ? app.text(intro) : list.intro),
      ...(!list.installed
        ? [h("p", { class: "soundtrack-note" }, app.text("vault.soundtrackInstall"))]
        : playing.length === 0
          ? [h("p", { class: "soundtrack-note" }, app.text("vault.soundtrackLater"))]
          : []),
      ...(rows.length > 0 ? [h("ol", { class: "tracks" }, ...rows.map(({ row }) => row))] : []),
      h(
        "div",
        { class: "ways" },
        credits
          ? h(
              "button",
              { type: "button", class: "link", on: { click: () => void app.openLink(credits) } },
              `${app.text("vault.soundtrackCredits")}: The Liandri Archives`,
            )
          : null,
        ...list.albums.map((album) =>
          h(
            "button",
            { type: "button", class: "link", on: { click: () => void app.openLink(album.link) } },
            app.text("vault.soundtrackAlbum", { title: album.title, by: album.by }),
          ),
        ),
      ),
    );
    stopMarking();
    stopMarking = app.music.subscribe(() => rows.forEach(({ mark }) => mark()));
    return block;
  };
  let stopMarking = () => {};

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
    const sound = h("div", { class: "soundtrack-place" });
    stopMarking();
    void soundtrack(title.id).then(
      (list) => {
        const still = shown === title && element.isConnected;
        if (list && still && list.tracks.length > 0) sound.replaceChildren(music(list));
      },
      () => {},
    );
    element.replaceChildren(
      h("p", { class: "room" }, app.text("nav.vault")),
      h("h2", {}, title.name),
      h("p", { class: "lead" }, app.text("vault.lead")),
      ...(items.length > 0 ? [block("vault.showcase", showcase(items))] : []),
      ...(room.books.length > 0
        ? [block("vault.books", h("div", { class: "booklets" }, ...room.books.map(onShelf)))]
        : []),
      sound,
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
      stopMarking();
      clearTimeout(resizing);
      listeners.abort();
      motion?.destroy();
    },
  };
}
