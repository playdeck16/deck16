// SPDX-License-Identifier: GPL-3.0-only

// The small player at the top: the music of the user's own games, half see-
// through until it is touched. A list per game opens below it.

import "./music-player.css";

import type { App } from "../app.ts";
import { type MusicState, playable } from "../core/music.ts";
import { h } from "../design/dom.ts";
import { icon, type IconName } from "../design/icons.ts";
import type { View } from "../views/view.ts";

/** Short names, for the tabs of the list. */
const SHORT: Record<string, string> = { unreal: "Unreal", ut99: "UT", ut2003: "UT2003", ut2004: "UT2004", ut3: "UT3", ut4: "UT4" };

export function musicPlayer(app: App): View {
  const { music } = app;
  const listeners = new AbortController();
  const on = { signal: listeners.signal };

  const control = (name: IconName, label: string, click: () => void) =>
    h("button", { type: "button", class: "music-control", "aria-label": label, tip: label, on: { click } }, icon(name, 14));

  const title = h("span", { class: "music-title" });
  const listButton = h(
    "button",
    {
      type: "button",
      class: "music-list",
      "aria-expanded": "false",
      tip: app.text("music.list"),
      on: { click: () => open(Boolean(menu.hidden)) },
    },
    icon("music", 14),
    title,
  );
  const previous = control("previous", app.text("music.previous"), () => void music.previous());
  const toggle = control("play", app.text("music.play"), () => void music.toggle());
  const next = control("next", app.text("music.next"), () => void music.next());
  const mute = control("sound", app.text("music.mute"), () => music.toggleMute());

  /** The same as the mute button above, beside the volume. */
  const quiet = h("button", { type: "button", class: "music-quiet", on: { click: () => music.toggleMute() } });
  const tabs = h("div", { class: "music-games", role: "group", "aria-label": app.text("music.games") });
  const tracks = h("ol", { class: "music-tracks" });
  const volume = h("input", {
    type: "range",
    min: "0",
    max: "100",
    "aria-label": app.text("music.volume"),
    on: { input: () => music.setVolume(Number(volume.value) / 100) },
  }) as HTMLInputElement;
  const menu = h(
    "div",
    { class: "glass music-menu", hidden: true },
    tabs,
    tracks,
    h("div", { class: "music-volume" }, quiet, volume),
  );
  /** The game whose list is open; not necessarily the one that plays. */
  let shown: string | null = null;

  const open = (wanted: boolean) => {
    menu.hidden = !wanted;
    listButton.setAttribute("aria-expanded", String(wanted));
    element.toggleAttribute("data-open", wanted);
    if (wanted) {
      shown = music.state.game;
      drawMenu(music.state);
      tracks.querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" });
    }
  };

  const drawMenu = (state: MusicState) => {
    tabs.replaceChildren(
      ...state.lists.map((list) =>
        h(
          "button",
          {
            type: "button",
            "aria-pressed": String(list.game === shown),
            tip: app.nameOf(list.game),
            on: {
              click: () => {
                shown = list.game;
                drawMenu(music.state);
              },
            },
          },
          SHORT[list.game] ?? app.nameOf(list.game),
        ),
      ),
    );
    const list = state.lists.find((one) => one.game === shown);
    tracks.replaceChildren(
      ...(list ? playable(list) : []).map((track, index) => {
        const current = list!.game === state.game && index === state.index;
        return h(
          "li",
          {},
          h(
            "button",
            {
              type: "button",
              ...(current && { "aria-current": "true" }),
              on: { click: () => void music.play(list!.game, index) },
            },
            h("span", {}, track.title),
            track.composer ? h("small", {}, track.composer) : null,
          ),
        );
      }),
    );
    volume.value = String(Math.round(state.volume * 100));
    volume.style.setProperty("--level", `${Math.round(state.volume * 100)}%`);
  };

  const element = h("div", { class: "music" }, listButton, previous, toggle, next, mute, menu);

  const draw = (state: MusicState) => {
    element.hidden = state.lists.length === 0;
    element.toggleAttribute("data-playing", state.playing);
    const track = music.track;
    title.textContent = track?.title ?? "";
    listButton.setAttribute("aria-label", `${app.text("music.list")}${track ? `: ${track.title}` : ""}`);
    const label = app.text(state.playing ? "music.pause" : "music.play");
    toggle.replaceChildren(icon(state.playing ? "pause" : "play", 14));
    toggle.setAttribute("aria-label", label);
    toggle.setAttribute("data-tip", label);
    toggle.toggleAttribute("aria-busy", state.waiting);
    const muteLabel = app.text(state.muted ? "music.unmute" : "music.mute");
    mute.replaceChildren(icon(state.muted ? "muted" : "sound", 14));
    mute.setAttribute("aria-label", muteLabel);
    mute.setAttribute("data-tip", muteLabel);
    mute.setAttribute("aria-pressed", String(state.muted));
    quiet.replaceChildren(icon(state.muted ? "muted" : "sound", 15));
    quiet.setAttribute("aria-label", muteLabel);
    quiet.setAttribute("data-tip", muteLabel);
    quiet.setAttribute("aria-pressed", String(state.muted));
    element.toggleAttribute("data-muted", state.muted);
    if (!menu.hidden) drawMenu(state);
  };
  draw(music.state);
  const stop = music.subscribe(draw);

  document.addEventListener("pointerdown", (event) => {
    if (!element.contains(event.target as Node)) open(false);
  }, on);
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") open(false);
  }, on);

  return {
    element,
    destroy: () => {
      stop();
      listeners.abort();
    },
  };
}

/**
 * Sound on or off and how loud, for the start screen's title: the same
 * setting as the player's.
 */
export function soundControl(app: App): View {
  const { music } = app;
  const quiet = h("button", { type: "button", class: "music-quiet", on: { click: () => music.toggleMute() } });
  const volume = h("input", {
    type: "range",
    min: "0",
    max: "100",
    "aria-label": app.text("music.volume"),
    on: { input: () => music.setVolume(Number(volume.value) / 100) },
  }) as HTMLInputElement;
  const element = h("div", { class: "music-volume music-sound" }, quiet, volume);
  const draw = (state: MusicState) => {
    const label = app.text(state.muted ? "music.unmute" : "music.mute");
    quiet.replaceChildren(icon(state.muted ? "muted" : "sound", 16));
    quiet.setAttribute("aria-label", label);
    quiet.setAttribute("data-tip", label);
    quiet.setAttribute("aria-pressed", String(state.muted));
    element.toggleAttribute("data-muted", state.muted);
    volume.value = String(Math.round(state.volume * 100));
    volume.style.setProperty("--level", `${Math.round(state.volume * 100)}%`);
  };
  draw(music.state);
  const stop = music.subscribe(draw);
  return { element, destroy: stop };
}
