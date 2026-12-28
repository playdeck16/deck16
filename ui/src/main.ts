// SPDX-License-Identifier: GPL-3.0-only

// Starts the interface: asks the core for everything once, then puts the
// window together and keeps it in step with the state.

import "./design/fonts.css";
import "./design/tokens.css";
import "./design/base.css";
import "./design/controls.css";
import "./design/box.css";
import "./design/pad.css";
import "./layouts/rail.css";
import "./views/carousel.css";
import "./views/game.css";
import "./views/pages.css";
import "./views/servers.css";

import { App, type Page, type State } from "./app.ts";
import { showActivity } from "./components/activity.ts";
import { lookAtDisc } from "./components/inserted.ts";
import { backdrop } from "./components/backdrop.ts";
import { preparePictures } from "./components/pictures.ts";
import { installTips } from "./components/tips.ts";
import { setRest } from "./motion/rest.ts";
import { askToLeave } from "./components/leave.ts";
import { firstStart } from "./components/first-start.ts";
import { hideDropZone, showDropZone } from "./components/drop-zone.ts";
import { refreshMods } from "./components/mod-work.ts";
import { toast } from "./components/toast.ts";
import { windowControls } from "./components/window-controls.ts";
import { PICKS } from "./data/picks.ts";
import * as commands from "./core/commands.ts";
import type { PadButton } from "./core/types.ts";
import { css, h } from "./design/dom.ts";
import { wordmark } from "./design/icons.ts";
import { loadLanguage, pickLanguage, type Translator } from "./i18n/index.ts";
import { type Layout, railLayout } from "./layouts/rail.ts";
import { carousel } from "./views/carousel.ts";
import { gameView } from "./views/game.ts";
import { gameSettingsView } from "./views/game-settings.ts";
import { serversView } from "./views/servers.ts";
import { modsView } from "./views/mods.ts";
import { musicView } from "./views/music.ts";
import type { MakeView, View } from "./views/view.ts";
import { vault } from "./views/vault.ts";

const PAGES: Record<Exclude<Page, "carousel">, MakeView> = {
  play: gameView,
  servers: serversView,
  mods: modsView,
  music: musicView,
  vault,
  settings: gameSettingsView,
};

/** How long a screen fades out; the same as in base.css. */
const FADE = 450;

class Window {
  readonly #app: App;
  readonly #root: HTMLElement;
  readonly #backdrop: View;
  #layout: Layout | null = null;
  #shelf: { name: Page; view: View } | null = null;
  #page: { name: Page; view: View } | null = null;

  constructor(app: App) {
    this.#app = app;
    this.#backdrop = backdrop(app);
    this.#root = h("div", { class: "app" }, this.#backdrop.element);
    this.#applyEffects();
    document.body.append(this.#root);
    this.#show();
    app.store.subscribe((state, changed) => this.#changed(state, changed));
  }

  #changed(state: Readonly<State>, changed: ReadonlySet<keyof State>): void {
    if (changed.has("effects")) this.#applyEffects();
    if (changed.has("i18n")) {
      // New words everywhere: build everything anew.
      document.documentElement.lang = state.i18n.language;
      const scrolled = this.#layout?.content.firstElementChild?.scrollTop ?? 0;
      this.#drop(false);
      this.#show();
      const page = this.#layout?.content.firstElementChild;
      if (page) page.scrollTop = scrolled;
    }
    for (const view of [this.#backdrop, this.#layout, this.#shelf?.view, this.#page?.view]) {
      view?.update?.(state, changed);
    }
    if (changed.has("page")) this.#show();
  }

  #applyEffects(): void {
    this.#root.classList.toggle("light-effects", this.#app.state.effects === "light");
  }

  #show(): void {
    const { page } = this.#app.state;
    if (page === "carousel") {
      if (this.#shelf?.name === page) return;
      this.#drop(true);
      const view = carousel(this.#app);
      this.#shelf = { name: page, view };
      this.#root.append(view.element);
      view.shown?.();
      return;
    }
    if (!this.#layout) {
      this.#drop(true);
      this.#layout = railLayout(this.#app);
      this.#root.append(this.#layout.element);
      this.#layout.shown?.();
    }
    if (this.#page?.name === page) return;
    this.#page?.view.destroy?.();
    const view = PAGES[page](this.#app);
    this.#page = { name: page, view };
    this.#layout.content.replaceChildren(view.element);
    view.shown?.();
  }

  /** Takes out whatever covers the window now. */
  #drop(fade: boolean): void {
    this.#page?.view.destroy?.();
    for (const screen of [this.#layout, this.#shelf?.view]) {
      if (!screen) continue;
      screen.destroy?.();
      if (fade) {
        screen.element.classList.add("leaving");
        screen.element.inert = true;
        setTimeout(() => screen.element.remove(), FADE);
      } else {
        screen.element.remove();
      }
    }
    this.#layout = null;
    this.#shelf = null;
    this.#page = null;
  }
}

/** Anything that goes wrong in here ends up in the app's own log. */
function reportProblems(): void {
  addEventListener("error", (event) => {
    const where = `${event.filename.split("/").pop()}:${event.lineno}`;
    commands.reportProblem(`${event.message} (${where})`).catch(() => {});
  });
  addEventListener("unhandledrejection", (event) => {
    commands.reportProblem(commands.asErrorInfo(event.reason).message).catch(() => {});
  });
}

/** Out of sight, behind another window, or a game needs the computer:
 *  nothing has to move. */
function restWhileAway(app: App): void {
  const update = () => {
    const rest = document.hidden || !document.hasFocus() || app.state.playing !== null;
    document.documentElement.classList.toggle("at-rest", rest);
    setRest(rest);
  };
  document.addEventListener("visibilitychange", update);
  addEventListener("focus", update);
  addEventListener("blur", update);
  app.store.subscribe((_, changed) => changed.has("playing") && update());
  update();
}

/**
 * Games come and go while Deck16 is open; look when the user comes back. Done
 * after the first look: a window made before would offer to set up what is
 * there, and then jump.
 */
function watchGames(app: App): Promise<void> {
  let last = 0;
  const look = async () => {
    if (Date.now() - last < 3000) return;
    last = Date.now();
    await Promise.all([app.refreshInstalled(), app.refreshStyles(), app.refreshRecording()]).catch((thrown: unknown) => {
      commands.reportProblem(commands.asErrorInfo(thrown).message).catch(() => {});
    });
  };
  addEventListener("focus", () => void look());
  // Better a jump than no window.
  return Promise.race([look(), new Promise<void>((resolve) => setTimeout(resolve, 1500))]);
}

/** The controller in a question of Deck16: move between the buttons,
 *  press one, or go back. */
function padInDialog(button: PadButton): void {
  const dialog = [...document.querySelectorAll<HTMLDialogElement>("dialog[open]")].at(-1);
  if (!dialog) return;
  if (button === "back") {
    dialog.close();
    return;
  }
  const buttons = [...dialog.querySelectorAll<HTMLButtonElement>("button:not([disabled])")].filter(
    (one) => one.offsetParent !== null,
  );
  const focused = buttons.indexOf(document.activeElement as HTMLButtonElement);
  // A question may name the button it goes on with. While none has the
  // focus, that one counts as the place: pressed at once, and the next one
  // is the one beside it.
  const at = focused >= 0 ? focused : buttons.findIndex((one) => "goesOn" in one.dataset);
  if (button === "confirm") {
    (buttons[at] ?? buttons[0])?.click();
    return;
  }
  const step = button === "left" || button === "up" ? -1 : 1;
  const next = buttons[at < 0 ? 0 : (at + step + buttons.length) % buttons.length];
  next?.focus({ focusVisible: true } as FocusOptions);
}

/**
 * The window itself: how much of the top is taken, and its keys. Done when
 * the first is known: a screen made before would be made anew with it, which
 * shows as a twitch.
 */
function followWindow(app: App): Promise<void> {
  const root = document.documentElement;
  let measured = () => {};
  const known = new Promise<void>((resolve) => {
    measured = resolve;
    // Better a twitch than no window.
    setTimeout(resolve, 500);
  });
  commands
    .followWindow((news) => {
      if (news.kind === "ask-to-leave") {
        askToLeave(app);
        return;
      }
      if (news.kind === "pad") {
        padInDialog(news.button);
        return;
      }
      if (news.kind === "sound") {
        app.music.renew();
        return;
      }
      if (news.kind === "files-over") {
        showDropZone(app);
        return;
      }
      if (news.kind === "files-gone") {
        hideDropZone();
        return;
      }
      if (news.kind === "files-dropped") {
        hideDropZone();
        void app.dropped();
        return;
      }
      if (news.kind === "disc") {
        lookAtDisc(app);
        return;
      }
      css(root, { "--notch": `${news.notch}px`, "--title": `${news.title}px` });
      if (news.fullscreen !== app.state.fullscreen) app.store.set({ fullscreen: news.fullscreen });
      measured();
    })
    .catch((thrown: unknown) => {
      commands.reportProblem(commands.asErrorInfo(thrown).message).catch(() => {});
    });
  addEventListener("keydown", (event) => {
    const full = event.key === "F11" || (event.key.toLowerCase() === "f" && event.metaKey && event.ctrlKey);
    if (full && !event.repeat) {
      event.preventDefault();
      void commands.setFullscreen(!app.state.fullscreen);
    }
    if (event.key === "Escape" && !document.querySelector("dialog[open]")) askToLeave(app);
  });
  // Where the title bar would be, and between the things in the row below it,
  // the window can be taken hold of. One that covers the screen only follows
  // a real pull, so that a click there does nothing.
  let pulledFrom: number[] | null = null;
  addEventListener("pointerdown", (event) => {
    const height = parseFloat(getComputedStyle(root).getPropertyValue("--title")) || 0;
    const target = event.target as Element;
    if (event.button !== 0 || (event.clientY >= height && !target.closest(".top"))) return;
    if (target.closest("button,a,input,select,label,dialog")) return;
    if (app.state.fullscreen) pulledFrom = [event.clientX, event.clientY];
    else void commands.dragWindow();
  });
  addEventListener("pointerup", () => (pulledFrom = null));
  addEventListener("pointermove", ({ buttons, clientX, clientY }) => {
    if (!pulledFrom) return;
    const far = Math.hypot(clientX - pulledFrom[0]!, clientY - pulledFrom[1]!) > 12;
    if (buttons !== 1 || far) pulledFrom = null;
    if (buttons === 1 && far) void commands.dragWindow();
  });
  return known;
}

/** A desktop app, not a web page: no browser menu, no dragging of pictures. */
function feelNative(): void {
  addEventListener("contextmenu", (event) => {
    const selected = getSelection()?.isCollapsed === false;
    if (!selected && !(event.target as Element).closest("pre")) event.preventDefault();
  });
  addEventListener("dragstart", (event) => event.preventDefault());
  addEventListener("dragover", (event) => event.preventDefault());
  addEventListener("drop", (event) => event.preventDefault());
}

function showFailure(i18n: Translator, thrown: unknown): void {
  const error = commands.asErrorInfo(thrown);
  document.body.append(
    h(
      "div",
      { class: "failure" },
      wordmark(26),
      h("h1", {}, i18n.text("failure.title")),
      h("p", {}, i18n.code("error", error.code) ?? i18n.text("error.unknown")),
      h(
        "details",
        {},
        h("summary", {}, i18n.text("failure.details")),
        h("pre", {}, [error.code, error.message, ...(error.details ?? [])].join("\n")),
      ),
      h(
        "button",
        { type: "button", class: "btn secondary", on: { click: () => location.reload() } },
        h("span", {}, i18n.text("common.retry")),
      ),
    ),
  );
}

async function main(): Promise<void> {
  reportProblems();
  feelNative();
  let start;
  try {
    start = await commands.start();
  } catch (thrown) {
    showFailure(await loadLanguage(pickLanguage(navigator.languages)), thrown);
    commands.windowReady();
    return;
  }
  const i18n = await loadLanguage(pickLanguage([start.settings.language, ...navigator.languages]), start.build.os);
  document.documentElement.lang = i18n.language;
  document.documentElement.dataset["os"] = start.build.os;
  document.documentElement.toggleAttribute("data-flat", start.flat);
  const app = new App(start, i18n);
  // Pictures that patterns in the style sheets need.
  for (const name of ["mist", "grain"]) {
    const address = app.picture(`${name}.webp`);
    if (address) css(document.documentElement, { [`--${name}`]: `url("${address}")` });
  }
  installTips();
  restWhileAway(app);
  await Promise.all([preparePictures(app), followWindow(app), watchGames(app)]);
  void commands.modsRefresh().then(async (name) => {
    if (!name) return;
    await refreshMods(app);
    toast(app.text("mods.renewed", { name }));
  }, () => {});
  await firstStart(app);
  new Window(app);
  document.body.append(windowControls(app));
  showActivity(app);
  // Everything above was done out of sight: the window comes with its first
  // picture in it, and not as a dark pane that fills a moment later.
  commands.windowReady();
  // One that was in the drive before Deck16 was opened.
  lookAtDisc(app);
  // The pictures of The Vault and of the picks come from far away; a little
  // after the window they are fetched ahead, so they are there when looked at.
  setTimeout(() => {
    const picks = Object.values(PICKS).flat();
    const names = [...new Set(picks.flatMap(({ cover, entry }) => [cover, entry.picture]))];
    void commands.warmPictures(names.filter((name) => name !== undefined).map((name) => `mods/${name}`)).catch(() => {});
  }, 6000);

  const problem = start.settings_problem;
  if (problem) toast(i18n.code("error", problem.code) ?? problem.message);
}

void main();
