// SPDX-License-Identifier: GPL-3.0-only

// A calm, dark screen between Deck16 and a game that is starting, so the way
// from one to the other does not flash. It goes when the user is back here,
// and by itself if no game ever came to the front.

import type { App } from "../app.ts";
import type { InstallProgress } from "../core/types.ts";
import { h } from "../design/dom.ts";
import { STEPS } from "../views/install.ts";
import { button } from "./controls.ts";

/** A start that takes longer than this has not covered the window. */
const LONGEST = 25_000;
const FADE = 260;

/**
 * Lowers the curtain for a game. It shows the logo of the game, the one
 * from its box, and its name in letters only where Deck16 has no logo,
 * before the picture that stands behind the game everywhere else. The
 * answer lifts it again, and can tell meanwhile of work that has to be done
 * before the start; `stop` is for who does not want to wait for that. `hint`
 * is something quiet below it all.
 */
export function lowerCurtain(
  app: App, name: string, logo?: string | null, picture?: string | null, hint?: string,
): {
  lift: () => void;
  tell: (progress: InstallProgress | null, stop?: () => void) => void;
} {
  document.querySelector(".curtain")?.remove();
  const title = logo
    ? h("img", { src: logo, alt: name, draggable: "false" })
    : h("b", {}, name);
  const line = h("span", {}, app.text("game.curtain"));
  const bar = h("i", {});
  const inner = h("div", {}, title, line, bar, hint ? h("p", { class: "curtain-hint" }, hint) : null);
  const curtain = h("div", { class: "curtain", role: "status" }, inner);
  if (picture) {
    const scene = h("s", { "aria-hidden": "true" });
    scene.style.backgroundImage = `url("${picture}")`;
    curtain.prepend(scene);
  }
  let work: HTMLElement | null = null;
  const life = new AbortController();
  const on = { signal: life.signal };
  let away = !document.hasFocus();
  const lift = () => {
    if (life.signal.aborted) return;
    life.abort();
    clearTimeout(timer);
    curtain.classList.add("going");
    setTimeout(() => curtain.remove(), FADE);
  };
  let timer = setTimeout(lift, LONGEST);
  const tell = (progress: InstallProgress | null, stop?: () => void) => {
    if (life.signal.aborted) return;
    clearTimeout(timer);
    if (!progress) {
      work?.remove();
      work = null;
      line.textContent = app.text("game.curtain");
      curtain.classList.remove("working");
      away = !document.hasFocus();
      timer = setTimeout(lift, LONGEST);
      return;
    }
    if (!work) {
      work = h(
        "div",
        { class: "curtain-work" },
        h("p", {}, app.text("game.newWine", { game: name })),
        stop ? button({ label: app.text("game.newWineLater"), kind: "secondary", small: true, onClick: stop }) : null,
      );
      inner.append(work);
      curtain.classList.add("working");
    }
    line.textContent = app.text(STEPS[progress.step]);
    bar.style.setProperty("--done", `${progress.overall / 10}%`);
  };
  // The game took the screen: from now on, being back means it is over or
  // the user asked for Deck16.
  addEventListener("blur", () => (away = true), on);
  addEventListener("focus", () => away && !work && lift(), on);
  document.addEventListener("visibilitychange", () => document.hidden && (away = true), on);
  // An open dialog covers the rest of the page.
  (document.querySelector("dialog[open]") ?? document.body).append(curtain);
  return { lift, tell };
}
