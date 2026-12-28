// SPDX-License-Identifier: GPL-3.0-only

// The settings of the game chosen on the left, what matters most at the
// top: the picture, the mouse, the sound. What only those want who know
// exactly is folded up below, and the choice of the box comes last. Deck16's
// own settings, which are for all games, stand small below them.

import type { App } from "../app.ts";
import { controllerRows, LOOK_SPEED_GAMES } from "../components/controller.ts";
import { MEASURE_GAMES, measureRows } from "../components/measure.ts";
import { expertRows } from "../components/expert.ts";
import { countsPictures, FINE_GAMES, fineGroups } from "../components/fine.ts";
import { button, segment } from "../components/controls.ts";
import { consoleLevelText, consoleSwitch, formerSwitch, LEVEL_GAMES, levelChoices, levelOf, levelSwitch, levelTuning, openRemastered, type Preset, triedSwitch } from "../components/remastered.ts";
import { askToRemove } from "../components/uninstall.ts";
import type { Screen } from "../core/types.ts";
import { systemOf } from "../data/titles.ts";
import { h } from "../design/dom.ts";
import { appSettings, editionButton, versionButton } from "./settings.ts";
import type { View } from "./view.ts";

/** The games whose own driver can read the mouse past the system. */
const RAW_INPUT = ["ut2004"];
/** The games that open the microphone as soon as they start. */
const VOICE_CHAT = ["ut3"];

const block = (title: string, ...content: (HTMLElement | null | false)[]) =>
  h("section", { class: "block" }, h("h3", {}, title), ...content);

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/** The part with the settings files, for the ways that lead there. */
const FILES = "settings-files";

/** Goes to the settings files of the game that is chosen. */
export function showFiles(app: App): void {
  app.go("settings");
  // The page is built first, and its rows a little later.
  setTimeout(() => document.getElementById(FILES)?.scrollIntoView({ block: "start" }), 250);
}

/** Whether the part for experts is open: it stays so from game to game. */
let exactOpen = false;

export function gameSettingsView(app: App): View {
  const own = h("div", {});
  const element = h("section", { class: "page game-settings" }, own, appSettings(app));

  const draw = () => {
    const { game } = app;
    const { look } = game;
    const installed = app.state.installed[game.id];
    const offer = app.state.styles.games[game.id];
    const running = app.state.playing === game.id;

    // ----------------------------------------------------- how it starts
    const start: HTMLElement[] = [];
    const sound: HTMLElement[] = [];
    const exact: HTMLElement[] = [];
    if (offer) {
      const original = app.styleOf(game.id) === "original";
      const level = original ? "original" : levelOf(offer);
      start.push(
        row(
          app.text("gameSettings.level"),
          app.text("gameSettings.levelText"),
          h(
            "div",
            { class: "actions" },
            segment<Preset | "original" | "">(
              app.text("style.label"),
              [{ value: "original", label: app.text("style.original") }, ...levelChoices(app)],
              level ?? "",
              (value) => {
                if (value === "original" || value === "") app.setStyle(game.id, "original");
                else {
                  app.setTuning(game.id, levelTuning(value, offer.tuning));
                  app.setStyle(game.id, "remastered");
                }
              },
            ),
            !original &&
              button({
                label: app.text("style.tune"), icon: "tune", small: true, onClick: () => openRemastered(app, game),
              }),
          ),
        ),
      );
    }
    if (installed && LEVEL_GAMES.includes(game.id)) {
      const level = app.state.levels[game.id] ?? "original";
      start.push(row(app.text("gameSettings.level"), app.text(`level.${level}`), levelSwitch(app, game.id)));
    }
    const title = app.state.consoles[game.id];
    if (installed && title?.levels) {
      start.push(row(app.text("gameSettings.level"), consoleLevelText(app, title), consoleSwitch(app, title)));
    }
    // Also while the other one of the two is not set up: else nothing would
    // lead back to the one that is.
    const tried = title?.port ? title.tried : undefined;
    const patch = !title && installed?.tried;
    if (patch) {
      const known = game.availability.kind === "available" ? game.availability.build.version_name.replace(/^v/, "") : "";
      start.push(row(app.text("game.patch"), app.text("trial.text"), triedSwitch(app, game.id, { ...patch, tested: known })));
    }
    const former = installed && title?.port ? title.former : undefined;
    // The one without the user's release is the one that is really played.
    if (tried) start.push(row(app.text("trial.title"), app.text("trial.text"), triedSwitch(app, game.id, { ...tried, tested: former?.used ? former.version : tried.tested })));
    // Not while it runs: its files are in use.
    if (former && !running) start.push(row(app.text("trial.title"), app.text("former.text"), formerSwitch(app, game.id, former)));
    const screen = app.state.gameScreens[game.id];
    start.push(
      row(
        app.text("gameSettings.screen"),
        app.text("gameSettings.screenText"),
        segment<Screen | "all">(
          app.text("gameSettings.screen"),
          [
            { value: "fullscreen", label: app.text("screen.fullscreen") },
            { value: "window", label: app.text("screen.window") },
            { value: "all", label: app.text("gameSettings.screenAll"), tip: app.text("gameSettings.screenAllTip") },
          ],
          screen ?? "all",
          (value) => app.setGameScreen(game.id, value === "all" ? null : value),
        ),
      ),
    );
    if (app.start.build.os === "macos" && RAW_INPUT.includes(game.id)) {
      exact.push(
        row(
          app.text("gameSettings.rawInput"),
          app.text("gameSettings.rawInputText"),
          segment<"off" | "on">(
            app.text("gameSettings.rawInput"),
            [
              { value: "off", label: app.text("gameSettings.rawInputOff") },
              { value: "on", label: app.text("gameSettings.rawInputOn") },
            ],
            app.state.rawInput[game.id] ? "on" : "off",
            (value) => app.setRawInput(game.id, value === "on"),
          ),
        ),
      );
    }

    if (app.start.build.os === "macos" && VOICE_CHAT.includes(game.id)) {
      sound.push(
        row(
          app.text("gameSettings.voiceChat"),
          app.text("gameSettings.voiceChatText"),
          segment<"off" | "on">(
            app.text("gameSettings.voiceChat"),
            [
              { value: "off", label: app.text("gameSettings.rawInputOff") },
              { value: "on", label: app.text("gameSettings.rawInputOn") },
            ],
            app.state.voiceChat[game.id] ? "on" : "off",
            (value) => app.setVoiceChat(game.id, value === "on"),
          ),
        ),
      );
    }

    // ------------------------------------------------- on this computer
    const here = installed
      ? block(
          app.text("gameSettings.here"),
          h(
            "div",
            { class: "glass rows" },
            installed.version ? row(app.text("game.yourVersion"), installed.version) : null,
            row(
              app.text("remove.button"),
              app.text("gameSettings.removeText"),
              button({
                label: app.text("remove.button"),
                small: true,
                disabled: running,
                onClick: () => askToRemove(app, game.id),
              }),
            ),
          ),
        )
      : null;

    // ----------------------------------------------------------- the box
    // Every box of this title: the editions of the chosen version, and one
    // for each of its versions for another system.
    const boxes = app.title.versions.flatMap((version) =>
      version.id === game.id
        ? look.editions.map((edition) => editionButton(app, game, edition))
        : [versionButton(app, version)],
    );
    const box =
      boxes.length > 1
        ? h("div", { class: "editions box-strip", role: "group", "aria-label": app.text("settings.boxArt") }, ...boxes)
        : null;

    const fine = installed && (FINE_GAMES.includes(game.id) || countsPictures(app, game.id)) ? fineGroups(app, game.id, { sound, exact }) : null;
    const playable = Boolean(installed || app.state.consoles[game.id]);
    const experts = h(
      "details",
      { class: "block more-about", open: exactOpen, on: { toggle: () => (exactOpen = experts.open) } },
      h("summary", {}, app.text("expert.title"), h("span", {}, app.text("expert.about"))),
      fine && FINE_GAMES.includes(game.id) && block(app.text("fine.title"), h("p", { class: "note" }, app.text("fine.lead")), fine.exact),
      installed && app.start.build.os !== "linux" && MEASURE_GAMES.includes(game.id)
        && block(app.text("measure.title"), h("p", { class: "note" }, app.text("measure.lead")), measureRows(app, game.id)),
    ) as HTMLDetailsElement;
    const files = playable &&
      block(app.text("expert.files"), h("p", { class: "note" }, app.text("expert.lead")), expertRows(app, game.id));
    if (files) files.id = FILES;

    own.replaceChildren(
      h("p", { class: "room" }, app.text("nav.settings")),
      h("h2", {}, game.name),
      h("p", { class: "lead" }, [systemOf(game), look.year].filter(Boolean).join(" · ")),
      playable
        ? h("div", { class: "actions" }, button({ label: app.text("expert.files"), icon: "tune", small: true, onClick: () => showFiles(app) }))
        : "",
      fine ? h("p", { class: "note" }, app.text("gameSettings.lead")) : "",
      block(app.text("gameSettings.picture"), h("div", { class: "glass rows" }, ...start)),
      ...(fine?.blocks ?? []),
      app.state.consoles[game.id] || LOOK_SPEED_GAMES.includes(game.id)
        ? block(app.text("pad.title"), controllerRows(app, game.id))
        : "",
      files || "",
      playable ? experts : "",
      here ?? "",
      box ? block(app.text("settings.boxArt"), box) : "",
    );
  };
  draw();

  return {
    element,
    update: (_, changed) => {
      const watched = ["game", "boxes", "styles", "levels", "consoles", "installed", "playing", "gameScreens", "rawInput", "voiceChat"] as const;
      if (watched.some((key) => changed.has(key))) {
        // Another game begins at the top, the same one stays where it is.
        const scrolled = changed.has("game") ? 0 : element.scrollTop;
        draw();
        element.scrollTop = scrolled;
      }
    },
  };
}
