// SPDX-License-Identifier: GPL-3.0-only

// The music of the chosen game: its playlist first, then what there is to
// know about it. Deck16 plays it from the user's own installation.

import "./music.css";

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { equalizer } from "../components/equalizer.ts";
import { soundtrack } from "../core/commands.ts";
import { playable } from "../core/music.ts";
import type { Soundtrack, Track } from "../core/types.ts";
import type { Title } from "../data/titles.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";
import type { View } from "./view.ts";

/** Where the titles and makers of each game's music come from. */
const CREDITS: Record<string, { link: string }> = {
  unreal: { link: "music-unreal" },
  ut99: { link: "music-ut99" },
  ut2004: { link: "music-ut2004" },
  ut3: { link: "music-ut3" },
  uc: { link: "music-uc" },
  uc2: { link: "music-uc2" },
  unreal2: { link: "music-unreal2" },
};

/** A word about the music of each game, in the user's language. */
const INTROS: Record<string, TextKey> = {
  unreal: "music.intro.unreal",
  ut99: "music.intro.ut99",
  ut2003: "music.intro.ut2003",
  ut2004: "music.intro.ut2004",
  ut3: "music.intro.ut3",
  ut4: "music.intro.ut4",
  uc: "music.intro.uc",
  uc2: "music.intro.uc2",
  unreal2: "music.intro.unreal2",
};

/** Who made most of it, the busiest first. Nobody if that is known of only a few pieces. */
function makers(tracks: readonly Track[]): string[] {
  const count = new Map<string, number>();
  for (const { composer } of tracks) if (composer) count.set(composer, (count.get(composer) ?? 0) + 1);
  if (tracks.filter(({ composer }) => composer).length * 2 < tracks.length) return [];
  return [...count].sort((a, b) => b[1] - a[1]).map(([name]) => name);
}

export function musicView(app: App): View {
  const { music } = app;
  const element = h("section", { class: "page music-page", "aria-label": app.text("nav.music") });
  /** The bars of the player above; the track that is on has them. */
  const beat = equalizer(app, 14);
  let shown: Title | null = null;
  /** Counts the lists asked for; an answer that comes late is ignored. */
  let turn = 0;
  let mark = () => {};

  /** The box, the name, how much there is, and one button to play it all. */
  const head = (title: Title, list: Soundtrack): HTMLElement => {
    const own = playable(list);
    const picture = app.picture(app.edition(app.game).front) ?? app.picture(app.edition(title.versions[0]).front);
    const names = makers(list.tracks);
    const toggle = h("button", {
      type: "button",
      class: "playlist-play",
      on: {
        click: () => void (music.state.game === list.game && music.progress() ? music.toggle() : music.play(list.game, 0)),
      },
    });
    const draw = () => {
      const playing = music.state.game === list.game && music.state.playing;
      const label = app.text(playing ? "music.pause" : "music.playAll");
      toggle.replaceChildren(icon(playing ? "pause" : "play", 20));
      toggle.setAttribute("aria-label", label);
      toggle.setAttribute("data-tip", label);
    };
    draw();
    marks.push(draw);
    return h(
      "header",
      { class: "playlist-head" },
      picture ? h("img", { class: "playlist-cover", src: picture, alt: "", draggable: "false" }) : null,
      h(
        "div",
        { class: "playlist-about" },
        h("b", {}, app.text("vault.soundtrack")),
        h(
          "span",
          {},
          [
            app.text(list.tracks.length === 1 ? "music.countOne" : "music.count", { count: list.tracks.length }),
            names.length > 3 ? app.text("music.andMore", { names: names.slice(0, 2).join(", ") }) : names.join(", "),
          ].filter(Boolean).join(" · "),
        ),
      ),
      own.length > 0 ? toggle : null,
    );
  };
  let marks: (() => void)[] = [];

  const playlist = (list: Soundtrack): HTMLElement => {
    const own = playable(list);
    const rows = list.tracks.map((track, at) => {
      const index = own.indexOf(track);
      const place = h(
        "span",
        { class: "track-place", "aria-hidden": "true" },
        h("span", { class: "track-number" }, String(at + 1)),
        ...(index >= 0
          ? [
              h("span", { class: "track-sign track-play" }, icon("play", 12)),
              h("span", { class: "track-sign track-pause" }, icon("pause", 12)),
            ]
          : []),
      );
      const parts = [
        place,
        h("span", { class: "track-title" }, track.title),
        h(
          "span",
          { class: "track-by" },
          track.composer ?? "",
          track.uncertain ? h("abbr", { tip: app.text("vault.soundtrackUncertain") }, " ?") : null,
        ),
      ];
      if (index < 0) return h("li", {}, h("div", { class: "track" }, ...parts));
      const current = () => music.state.game === list.game && music.state.index === index;
      const line = h(
        "button",
        {
          type: "button",
          class: "track",
          // A click on what plays pauses it, as in the player above.
          on: { click: () => void (current() && music.progress() ? music.toggle() : music.play(list.game, index)) },
        },
        ...parts,
      );
      const row = h("li", {}, line);
      const draw = () => {
        const here = current() && (music.state.playing || music.progress() !== null);
        const sounds = here && music.state.playing;
        row.toggleAttribute("data-current", here);
        row.toggleAttribute("data-playing", sounds);
        if (here) place.append(beat.element);
        else if (beat.element.parentElement === place) beat.element.remove();
        if (here) line.setAttribute("aria-current", "true");
        else line.removeAttribute("aria-current");
        line.setAttribute(
          "aria-label",
          sounds ? `${app.text("music.pause")}: ${track.title}` : app.text("vault.soundtrackPlay", { title: track.title }),
        );
      };
      draw();
      marks.push(draw);
      return row;
    });
    return h(
      "div",
      { class: "playlist-list" },
      h(
        "div",
        { class: "track playlist-columns", "aria-hidden": "true" },
        h("span", { class: "track-place" }, "#"),
        h("span", {}, app.text("music.columnTitle")),
        h("span", { class: "track-by" }, app.text("music.columnBy")),
      ),
      h("ol", { class: "tracks" }, ...rows),
    );
  };

  /** Where it comes from, who made it, where it can be bought. */
  const about = (list: Soundtrack): HTMLElement => {
    const intro = INTROS[list.game];
    const credits = CREDITS[list.game]?.link;
    const link = (id: string, label: string) =>
      h("button", { type: "button", class: "link", on: { click: () => void app.openLink(id) } }, label);
    return h(
      "section",
      { class: "block music-about" },
      h("h3", {}, app.text("music.about")),
      h("p", {}, intro ? app.text(intro) : list.intro),
      h(
        "div",
        { class: "ways" },
        credits ? link(credits, `${app.text("vault.soundtrackCredits")}: The Liandri Archives`) : null,
        ...list.albums.map((album) =>
          link(album.link, app.text("vault.soundtrackAlbum", { title: album.title, by: album.by })),
        ),
      ),
    );
  };

  const draw = (title: Title, list: Soundtrack | null) => {
    marks = [];
    const empty = !list || list.tracks.length === 0;
    const hint = empty
      ? "music.none"
      : !list.installed
        ? "vault.soundtrackInstall"
        : playable(list).length === 0
          ? "vault.soundtrackLater"
          : "music.lead";
    element.replaceChildren(
      h("p", { class: "room" }, app.text("nav.music")),
      h("h2", {}, title.name),
      h("p", { class: "lead" }, app.text(hint)),
      ...(list && !empty
        ? [
            ...(list.installed ? [] : [button({ label: app.text("music.toGame"), small: true, onClick: () => app.go("play") })]),
            h("div", { class: "glass playlist" }, head(title, list), playlist(list)),
            about(list),
          ]
        : []),
    );
    mark = () => marks.forEach((one) => one());
  };

  const furnish = (again = false) => {
    const { title } = app;
    if (title === shown && !again) return;
    const other = title !== shown;
    shown = title;
    const now = (turn += 1);
    void soundtrack(title.id)
      .catch(() => null)
      .then((list) => {
        if (now !== turn) return;
        draw(title, list);
        if (other) element.scrollTop = 0;
      });
  };

  let { lists } = music.state;
  const stop = music.subscribe((state) => {
    // A game came or went: its music with it.
    if (state.lists !== lists) {
      lists = state.lists;
      furnish(true);
    } else mark();
  });

  return {
    element,
    shown: () => furnish(),
    update: (_, changed) => {
      if (changed.has("game") || changed.has("boxes")) furnish(changed.has("boxes"));
    },
    destroy: () => {
      turn += 1;
      stop();
      beat.destroy?.();
    },
  };
}
