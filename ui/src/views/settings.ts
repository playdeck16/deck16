// SPDX-License-Identifier: GPL-3.0-only

// Deck16's own settings, and everything there is to know about the app itself.

import type { App } from "../app.ts";
import { copyText } from "../components/clipboard.ts";
import { controllerRows } from "../components/controller.ts";
import { button, segment } from "../components/controls.ts";
import { openDialog } from "../components/dialog.ts";
import { toast } from "../components/toast.ts";
import { versionRows } from "../components/versions.ts";
import * as commands from "../core/commands.ts";
import type { Storage } from "../core/types.ts";
import { diagnosticsReport, graphicsCards, saveReport, thirdPartyLicenses } from "../core/commands.ts";
import type { Edition, Game } from "../data/games.ts";
import { systemOf } from "../data/titles.ts";
import { h } from "../design/dom.ts";
import { wordmark } from "../design/icons.ts";
import { LANGUAGES, type TextKey } from "../i18n/index.ts";

/**
 * Required by Epic's Fan Content Policy in exactly these words, so it is
 * not translated.
 */
const EPIC_NOTICE =
  "Portions of the materials used are trademarks and/or copyrighted works of Epic Games, Inc. " +
  "All rights reserved by Epic. This material is not official and is not endorsed by Epic.";

type Connection = [string | { text: TextKey }, TextKey];

/** Who this version talks to, and only while the servers page is open. */
const CONNECTIONS: Connection[] = [
  ["333networks", "connections.333networks"],
  [{ text: "connections.masters" }, "connections.mastersText"],
  [{ text: "connections.gameServers" }, "connections.gameServersText"],
];

/** Who comes on top while a game is being installed. */
const INSTALL_CONNECTIONS: Connection[] = [
  ["GitHub", "connections.github"],
  ["Internet Archive", "connections.archive"],
  ["OldUnreal", "connections.oldunreal"],
];

/** Who is asked once a day, unless that is turned off. */
const DAILY_CONNECTIONS: Connection[] = [["Deck16", "connections.catalog"]];

/** Who comes on top with the features that need them. */
const LATER_CONNECTIONS: Connection[] = [
  ["Unreal Archive", "connections.unrealArchive"],
  ["UT Custom Content", "connections.utcc"],
];

const block = (title: string, ...content: (HTMLElement | null)[]) =>
  h("section", { class: "block" }, h("h3", {}, title), ...content);

const row = (title: string, text: string, control?: HTMLElement) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/** Deck16's own settings, for all games: small, below those of a game. */
export function appSettings(app: App): HTMLElement {
  const { build } = app.start;
  return h(
    "div",
    { class: "app-settings" },
    h("h2", {}, app.text("nav.app")),
    h("p", { class: "lead" }, app.text("settings.lead")),
    block(app.text("settings.look"), look(app)),
    block(app.text("pad.title"), controllerRows(app)),
    block(app.text("storage.title"), storageRows(app)),
    h(
      "details",
      { class: "block more-about" },
      h("summary", {}, app.text("about.title"), h("span", {}, app.text("about.version", { version: build.app_version }))),
      about(app),
      block(app.text("versions.title"), h("p", { class: "note" }, app.text("versions.text")), versionRows(app)),
      block(app.text("connections.title"), connections(app)),
    ),
  );
}

/** How much room Deck16 takes, and a way to clear what is not in use. */
function storageRows(app: App): HTMLElement {
  const rows = h("div", { class: "glass rows" }, h("p", { class: "note" }, "…"));
  const { i18n } = app.state;
  const draw = (storage: Storage) => {
    const clear = async () => {
      try {
        const now = await commands.clearStorage();
        toast(app.text("storage.cleared", { size: i18n.size(storage.spare - now.spare) }));
        draw(now);
      } catch (thrown) {
        toast(app.errorText(thrown));
      }
    };
    rows.replaceChildren(
      row(app.text("storage.all"), app.text("storage.allText", { size: i18n.size(storage.all) })),
      row(
        app.text("storage.spare"),
        storage.spare > 0
          ? app.text("storage.spareText", { size: i18n.size(storage.spare) })
          : app.text("storage.nothing"),
        button({
          label: app.text("storage.clear"),
          small: true,
          disabled: storage.spare === 0,
          onClick: () => void clear(),
        }),
      ),
    );
  };
  commands.storage().then(draw, () => rows.replaceChildren(h("p", { class: "note" }, app.text("storage.unknown"))));
  return rows;
}

export function editionButton(app: App, game: Game, edition: Edition): HTMLElement {
  const picture = app.picture(edition.front);
  return h(
    "button",
    {
      type: "button",
      class: "edition-choice",
      "aria-pressed": String(app.edition(game) === edition),
      tip: app.text("settings.editionTip"),
      on: { click: () => app.setBox(game.id, edition.id) },
    },
    picture
      ? h("img", { src: picture, alt: "", loading: "lazy", decoding: "async", draggable: "false" })
      : h("div", { class: "no-picture", style: { background: edition.colour } }),
    h("b", {}, app.editionTitle(edition)),
    h("span", {}, app.editionOrigin(edition)),
  );
}

/** A version of the same title for another system: choosing it opens its settings. */
export function versionButton(app: App, game: Game): HTMLElement {
  const edition = app.edition(game);
  const picture = app.picture(edition.front);
  return h(
    "button",
    {
      type: "button", class: "edition-choice", "aria-pressed": "false",
      tip: app.text("settings.versionTip", { system: systemOf(game) }),
      on: { click: () => app.choose(game.id) },
    },
    picture
      ? h("img", { src: picture, alt: "", loading: "lazy", decoding: "async", draggable: "false" })
      : h("div", { class: "no-picture", style: { background: edition.colour } }),
    h("b", {}, systemOf(game)),
    h("span", {}, String(game.look.year ?? "")),
  );
}

function look(app: App): HTMLElement {
  const { effects, screen, startScreen, language, dailyVersions } = app.state;
  const screenRow = row(
    app.text("settings.screen"),
    app.text("settings.screenText"),
    segment<"fullscreen" | "window" | "ask">(
      app.text("settings.screen"),
      [
        { value: "fullscreen", label: app.text("screen.fullscreen") },
        { value: "window", label: app.text("screen.window") },
        { value: "ask", label: app.text("settings.screenAsk") },
      ],
      screen ?? "ask",
      (value) => app.setScreen(value === "ask" ? null : value),
    ),
  );
  return h(
    "div",
    { class: "glass rows" },
    row(
      app.text("settings.effects"),
      app.text("settings.effectsText"),
      segment(
        app.text("settings.effects"),
        [
          { value: "full", label: app.text("settings.effectsFull"), tip: app.text("settings.effectsFullTip") },
          { value: "light", label: app.text("settings.effectsLight"), tip: app.text("settings.effectsLightTip") },
        ],
        effects,
        (value) => app.setEffects(value),
      ),
    ),
    screenRow,
    row(
      app.text("settings.start"),
      app.text("settings.startText"),
      segment(
        app.text("settings.start"),
        [
          { value: "carousel", label: app.text("settings.startCarousel"), tip: app.text("settings.startCarouselTip") },
          { value: "last", label: app.text("settings.startLast"), tip: app.text("settings.startLastTip") },
        ],
        startScreen,
        (value) => app.setStartScreen(value),
      ),
    ),
    row(
      app.text("settings.daily"),
      app.text("settings.dailyText"),
      segment<"on" | "off">(
        app.text("settings.daily"),
        [
          { value: "on", label: app.text("settings.dailyOn") },
          { value: "off", label: app.text("settings.dailyOff") },
        ],
        dailyVersions ? "on" : "off",
        (value) => app.setDailyVersions(value === "on"),
      ),
    ),
    h(
      "div",
      { class: "row wide" },
      h("div", {}, h("b", {}, app.text("settings.language"))),
      segment<string>(
        app.text("settings.language"),
        [
          { value: "", label: app.text("settings.languageSystem") },
          ...LANGUAGES.map(([value, label]) => ({ value, label })),
        ],
        language ?? "",
        (value) => void app.setLanguage(value || null),
      ),
    ),
  );
}

function about(app: App): HTMLElement {
  const { build, catalog } = app.start;
  const { i18n } = app.state;
  const notes = catalog.notes.map((note) => i18n.code("note", note.code) ?? note.message);
  return h(
    "div",
    { class: "glass rows" },
    h(
      "div",
      { class: "row" },
      h(
        "div",
        {},
        h("div", { class: "about-name" }, wordmark(20), h("em", {}, app.text("app.unofficial"))),
        h("span", {}, app.text("about.text")),
      ),
      h(
        "div",
        { class: "about-version" },
        h("b", {}, app.text("about.version", { version: build.app_version })),
        newerBadge(app),
        build.accepts_test_key && testBadge(app),
        h(
          "span",
          {},
          app.text("about.catalog", { number: catalog.sequence, date: i18n.date(catalog.published) }),
        ),
      ),
    ),
    ...notes.map((note) => h("p", { class: "row note" }, note)),
    row(
      app.text("diagnostics.title"),
      app.text("diagnostics.text"),
      h(
        "div",
        { class: "actions" },
        button({
          label: app.text("diagnostics.show"),
          small: true,
          onClick: () => void showDiagnostics(app),
        }),
        button({
          label: app.text("diagnostics.copy"),
          icon: "copy",
          small: true,
          onClick: () => void copyDiagnostics(app),
        }),
        button({
          label: app.text("diagnostics.save"),
          icon: "download",
          small: true,
          onClick: () => void saveReport().catch((thrown: unknown) => toast(app.errorText(thrown))),
        }),
      ),
    ),
    drivers(app),
    row(
      app.text("about.licenses"),
      app.text("about.license"),
      button({
        label: app.text("about.licensesShow"),
        small: true,
        onClick: () => void showLicenses(app),
      }),
    ),
    h(
      "div",
      { class: "row" },
      h("div", {}, h("b", {}, app.text("about.fanContent")), h("span", { lang: "en" }, EPIC_NOTICE)),
      button({
        label: app.text("about.fanContentLink"),
        small: true,
        onClick: () => void app.openLink("epic-fan-content-policy"),
      }),
    ),
  );
}

export function testBadge(app: App): HTMLElement {
  return h("span", { class: "badge test", tip: app.text("app.testBuildTip") }, app.text("app.testBuild"));
}

/**
 * Says that there is a newer Deck16 and leads to its page. Nothing is
 * fetched: the page is where a new version is got. Null if none is known.
 */
export function newerBadge(app: App): HTMLElement | null {
  const version = app.start.newer_version;
  if (!version) return null;
  return h(
    "button",
    {
      type: "button",
      class: "badge newer",
      tip: app.text("app.newerTip", { version }),
      on: { click: () => void app.openLink("deck16") },
    },
    app.text("app.newer"),
  );
}

function connections(app: App): HTMLElement {
  const table = (connections: Connection[]) =>
    h(
      "dl",
      {},
      ...connections.flatMap(([who, why]) => [
        h("dt", {}, typeof who === "string" ? who : app.text(who.text)),
        h("dd", {}, app.text(why)),
      ]),
    );
  return h(
    "div",
    { class: "glass connections" },
    h("p", {}, app.text("connections.text")),
    h("p", {}, h("b", {}, app.text("connections.daily"))),
    table(DAILY_CONNECTIONS),
    h("p", {}, h("b", {}, app.text("connections.now"))),
    table(CONNECTIONS),
    app.start.installs && h("p", {}, h("b", {}, app.text("connections.install"))),
    app.start.installs && table(INSTALL_CONNECTIONS),
    h("p", {}, h("b", {}, app.text("connections.later"))),
    table(app.start.installs ? LATER_CONNECTIONS : [...INSTALL_CONNECTIONS, ...LATER_CONNECTIONS]),
  );
}

// ------------------------------------------------------------- reports

/** A word about the driver, if no card has one to trust. */
function drivers(app: App): HTMLElement {
  const note = h("p", { class: "row note", hidden: true });
  graphicsCards().then((cards) => {
    const [first] = cards;
    if (!first || cards.some(({ advice }) => advice === null)) return;
    const { name, date } = cards.find(({ advice }) => advice === "old") ?? first;
    note.textContent = date && cards.some(({ advice }) => advice === "old")
      ? app.text("diagnostics.driverOld", { card: name, date: app.state.i18n.date(date) })
      : app.text("diagnostics.driverMissing");
    note.hidden = false;
  }, () => {});
  return note;
}

async function report(app: App): Promise<string | null> {
  try {
    return JSON.stringify(await diagnosticsReport(), null, 2);
  } catch (thrown) {
    toast(app.errorText(thrown));
    return null;
  }
}

async function copyDiagnostics(app: App): Promise<void> {
  const text = await report(app);
  if (text === null) return;
  if (await copyText(text)) toast(app.text("diagnostics.copied"));
  else openReport(app, text, app.text("diagnostics.copyFailed"));
}

async function showDiagnostics(app: App): Promise<void> {
  const text = await report(app);
  if (text !== null) openReport(app, text, app.text("diagnostics.text"));
}

function openReport(app: App, text: string, lead: string): void {
  openDialog(
    app,
    app.text("diagnostics.title"),
    h("p", { class: "lead" }, lead),
    h("pre", { class: "long-text", tabindex: "0" }, text),
    button({
      label: app.text("diagnostics.copy"),
      icon: "copy",
      small: true,
      onClick: () =>
        void copyText(text).then((copied) =>
          toast(app.text(copied ? "diagnostics.copied" : "diagnostics.copyFailed")),
        ),
    }),
  );
}

async function showLicenses(app: App): Promise<void> {
  try {
    const text = await thirdPartyLicenses();
    openDialog(
      app,
      app.text("about.licenses"),
      h("pre", { class: "long-text", tabindex: "0" }, text),
    );
  } catch (thrown) {
    toast(app.errorText(thrown));
  }
}
