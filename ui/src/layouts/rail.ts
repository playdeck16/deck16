// SPDX-License-Identifier: GPL-3.0-only

// The layout "rail": games down the left side, sections along the top.
// A layout only arranges; which page is shown where the content goes is
// decided in main.ts. Another layout can take its place without any change
// to the pages.

import type { App, Page } from "../app.ts";
import { musicPlayer } from "../components/music-player.ts";
import { setFullscreen } from "../core/commands.ts";
import type { Title } from "../data/titles.ts";
import { h } from "../design/dom.ts";
import { icon, symbol } from "../design/icons.ts";
import { LANGUAGES, type TextKey } from "../i18n/index.ts";
import { testBadge } from "../views/settings.ts";
import { openThanks } from "../views/thanks.ts";
import type { View } from "../views/view.ts";

export interface Layout extends View {
  /** Where the current page goes. */
  readonly content: HTMLElement;
}

const SECTIONS: [Exclude<Page, "carousel">, TextKey, TextKey][] = [
  ["play", "nav.play", "nav.playTip"],
  ["servers", "nav.servers", "nav.serversTip"],
  ["mods", "nav.mods", "nav.modsTip"],
  ["music", "nav.music", "nav.musicTip"],
  ["vault", "nav.vault", "nav.vaultTip"],
  ["settings", "nav.settings", "nav.settingsTip"],
];

export function railLayout(app: App): Layout {
  const listeners = new AbortController();
  const on = { signal: listeners.signal };
  const content = h("div", { class: "content" });

  // ---------------------------------------------------------------- games
  const covers = h("nav", { class: "covers", "aria-label": app.text("nav.games") });
  // A box always leads to its game, and there to its first page. The pages
  // along the top are all about the game chosen here.
  const pick = (title: Title) => app.choose(app.entrance(title).id, "play");
  const drawCovers = () => {
    covers.style.setProperty("--count", String(app.titles.length));
    covers.replaceChildren(
      ...app.titles.map((title) => {
        // One box per game: that of the version that runs best.
        const [game] = title.versions;
        const picture = app.picture(app.edition(game).front);
        const { availability } = game;
        const off = availability.kind === "unavailable";
        const cover = h(
          "button",
          {
            type: "button",
            class: `cover${off ? " off" : ""}`,
            "aria-label": game.name,
            "aria-current": title === app.title ? "true" : undefined,
            tip: game.name,
            on: { click: () => pick(title) },
          },
          picture ? null : h("span", { class: "cover-name", "aria-hidden": "true" }, game.name),
        );
        if (picture) cover.style.backgroundImage = `url("${picture}")`;
        else cover.style.backgroundColor = app.edition(game).colour;
        return h(
          "div",
          { class: `cover-frame${title === app.title ? " on" : ""}` },
          cover,
          off &&
            h(
              "span",
              { class: "cover-label", "aria-hidden": "true" },
              app.state.i18n.code("reason", availability.reason) ?? app.text("reason.not-offered"),
            ),
        );
      }),
    );
  };

  // ------------------------------------------------------------- sections
  const plate = h("i", { class: "plate", "aria-hidden": "true" });
  const tabs = SECTIONS.map(([page, label, tip]) =>
    h(
      "button",
      { type: "button", tip: app.text(tip), on: { click: () => app.go(page) } },
      app.text(label),
    ),
  );
  const nav = h("nav", { class: "sections" }, plate, ...tabs);
  /** The plate behind the active section glides to its new place. */
  const placePlate = (glide: boolean) => {
    const at = tabs[SECTIONS.findIndex(([page]) => page === app.state.page)];
    // Deck16's own settings belong to no game: no tab is lit then.
    plate.hidden = !at;
    if (!at?.offsetWidth) return;
    plate.classList.toggle("still", !glide);
    plate.style.width = `${at.offsetWidth}px`;
    plate.style.transform = `translateX(${at.offsetLeft}px)`;
  };
  const markSection = (glide: boolean) => {
    tabs.forEach((tab, i) => {
      if (SECTIONS[i]![0] === app.state.page) tab.setAttribute("aria-current", "page");
      else tab.removeAttribute("aria-current");
    });
    placePlate(glide);
  };
  addEventListener("resize", () => placePlate(false), on);
  void document.fonts.ready.then(() => placePlate(false));

  // ------------------------------------------------------------- language
  const menu = h(
    "div",
    { class: "glass language-menu", hidden: true },
    ...LANGUAGES.map(([language, name]) =>
      h(
        "button",
        {
          type: "button",
          "aria-pressed": String(language === app.state.i18n.language),
          lang: language,
          on: { click: () => void app.setLanguage(language) },
        },
        name,
        h("small", {}, language.toUpperCase()),
      ),
    ),
  );
  const toggleMenu = (open: boolean) => {
    menu.hidden = !open;
    languageButton.setAttribute("aria-expanded", String(open));
  };
  const languageButton = h(
    "button",
    {
      type: "button",
      class: "language-button",
      "aria-expanded": "false",
      tip: app.text("nav.languageTip"),
      on: { click: () => toggleMenu(Boolean(menu.hidden)) },
    },
    icon("globe", 15),
    h("span", {}, app.state.i18n.language.toUpperCase()),
  );
  const language = h("div", { class: "language" }, languageButton, menu);
  document.addEventListener(
    "pointerdown",
    (event) => {
      if (!language.contains(event.target as Node)) toggleMenu(false);
    },
    on,
  );
  document.addEventListener(
    "keydown",
    (event) => {
      if (event.key === "Escape") toggleMenu(false);
    },
    on,
  );

  const fullscreen = h("button", {
    type: "button",
    class: "language-button fullscreen-button",
    on: { click: () => void setFullscreen(!app.state.fullscreen) },
  });
  const drawFullscreen = () => {
    const full = app.state.fullscreen;
    const label = app.text(full ? "nav.window" : "nav.fullscreen");
    fullscreen.replaceChildren(icon(full ? "shrink" : "grow", 15));
    fullscreen.setAttribute("aria-label", label);
    fullscreen.setAttribute("data-tip", label);
    // On a covered screen the window's own buttons stand in the corner.
    fullscreen.hidden = full;
  };
  drawFullscreen();

  // Deck16's own settings, apart from those of the chosen game.
  const gear = h(
    "button",
    {
      type: "button",
      class: "rail-button",
      "aria-label": app.text("nav.app"),
      tip: app.text("nav.appTip"),
      on: { click: () => app.go("app") },
    },
    icon("gear", 20),
  );
  const markGear = () => {
    if (app.state.page === "app") gear.setAttribute("aria-current", "page");
    else gear.removeAttribute("aria-current");
  };
  markGear();

  const player = musicPlayer(app);

  const element = h(
    "div",
    { class: "screen rail-layout" },
    h(
      "aside",
      { class: "rail" },
      h(
        "button",
        {
          type: "button",
          class: "home",
          "aria-label": app.text("common.allGames"),
          tip: app.text("nav.allGamesTip"),
          on: { click: () => app.go("carousel") },
        },
        symbol(38),
      ),
      covers,
      h("div", { class: "gap" }),
      gear,
    ),
    h(
      "main",
      { class: "main" },
      h(
        "header",
        { class: "top" },
        nav,
        h(
          "div",
          { class: "top-right" },
          app.start.build.accepts_test_key && testBadge(app),
          player.element,
          language,
          fullscreen,
          h(
            "button",
            {
              type: "button",
              class: "thanks-button",
              "aria-label": app.text("thanks.button"),
              tip: app.text("nav.thanksTip"),
              on: { click: () => openThanks(app) },
            },
            icon("heart"),
            h("span", {}, app.text("thanks.button")),
          ),
        ),
      ),
      content,
    ),
  );
  drawCovers();
  const showChosen = () => covers.querySelector(".cover-frame.on")?.scrollIntoView({ block: "nearest" });

  return {
    element,
    content,
    shown: () => {
      markSection(false);
      showChosen();
    },
    update: (_, changed) => {
      if (changed.has("game") || changed.has("boxes") || changed.has("consoles")) {
        drawCovers();
        showChosen();
      }
      if (changed.has("page")) {
        markSection(true);
        markGear();
      }
      if (changed.has("fullscreen")) drawFullscreen();
    },
    destroy: () => {
      listeners.abort();
      player.destroy?.();
    },
  };
}
