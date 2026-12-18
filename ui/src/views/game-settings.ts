// SPDX-License-Identifier: GPL-3.0-only

// The settings of the game chosen on the left: what matters when it starts
// at the top, what it looks like on the shelf at the bottom. Deck16's own
// settings are behind the gear in the rail.

import type { App } from "../app.ts";
import { controllerRows, LOOK_SPEED_GAMES } from "../components/controller.ts";
import { expertRows } from "../components/expert.ts";
import { button, segment } from "../components/controls.ts";
import { levelChoices, levelOf, levelTuning, openRemastered, type Preset } from "../components/remastered.ts";
import { askToRemove } from "../components/uninstall.ts";
import type { Screen } from "../core/types.ts";
import { systemOf } from "../data/titles.ts";
import { h } from "../design/dom.ts";
import { editionButton } from "./settings.ts";
import type { View } from "./view.ts";

/** The games whose own driver can read the mouse past the system. */
const RAW_INPUT = ["ut2004"];
/** The games that open the microphone as soon as they start. */
const VOICE_CHAT = ["ut3"];

const block = (title: string, ...content: (HTMLElement | null | false)[]) =>
  h("section", { class: "block" }, h("h3", {}, title), ...content);

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

export function gameSettingsView(app: App): View {
  const element = h("section", { class: "page game-settings" });

  const draw = () => {
    const { game } = app;
    const { look } = game;
    const installed = app.state.installed[game.id];
    const offer = app.state.styles.games[game.id];
    const running = app.state.playing === game.id;

    // ----------------------------------------------------- how it starts
    const start: HTMLElement[] = [];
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
    const own = app.state.gameScreens[game.id];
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
          own ?? "all",
          (value) => app.setGameScreen(game.id, value === "all" ? null : value),
        ),
      ),
    );
    if (app.start.build.os === "macos" && RAW_INPUT.includes(game.id)) {
      start.push(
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
      start.push(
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
    const box =
      look.editions.length > 1
        ? block(
            app.text("settings.boxArt"),
            h("p", { class: "note" }, app.text(app.hasArt ? "settings.boxArtText" : "about.art")),
            h("div", { class: "glass rows" },
              h("div", { class: "editions" }, ...look.editions.map((e) => editionButton(app, game, e)))),
          )
        : null;

    element.replaceChildren(
      h("p", { class: "room" }, app.text("nav.settings")),
      h("h2", {}, game.name),
      h("p", { class: "lead" }, [systemOf(game), look.year].filter(Boolean).join(" · ")),
      block(app.text("gameSettings.start"), h("div", { class: "glass rows" }, ...start)),
      app.state.consoles[game.id] || LOOK_SPEED_GAMES.includes(game.id) ? block(app.text("pad.title"), controllerRows(app, game.id)) : "",
      here ?? "",
      box ?? "",
      installed || app.state.consoles[game.id]
        ? block(app.text("expert.title"), h("p", { class: "note" }, app.text("expert.lead")), expertRows(app, game.id))
        : "",
      h(
        "p",
        { class: "note app-link" },
        `${app.text("gameSettings.appText")} `,
        h("button", { type: "button", class: "link", on: { click: () => app.go("app") } }, app.text("nav.app")),
      ),
    );
  };
  draw();

  return {
    element,
    update: (_, changed) => {
      const watched = ["game", "boxes", "styles", "installed", "playing", "gameScreens", "rawInput", "voiceChat"] as const;
      if (watched.some((key) => changed.has(key))) {
        const scrolled = element.scrollTop;
        draw();
        element.scrollTop = scrolled;
      }
    },
  };
}
