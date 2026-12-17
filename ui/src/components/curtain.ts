// SPDX-License-Identifier: GPL-3.0-only

// A calm, dark screen between Deck16 and a game that is starting, so the way
// from one to the other does not flash. It goes when the user is back here,
// and by itself if no game ever came to the front.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";

/** A start that takes longer than this has not covered the window. */
const LONGEST = 25_000;
const FADE = 260;

/**
 * Lowers the curtain for a game. It shows the logo of the game, the one
 * from its box, and its name in letters only where Deck16 has no logo. The
 * answer lifts it again.
 */
export function lowerCurtain(app: App, name: string, logo?: string | null): () => void {
  document.querySelector(".curtain")?.remove();
  const title = logo
    ? h("img", { src: logo, alt: name, draggable: "false" })
    : h("b", {}, name);
  const curtain = h(
    "div",
    { class: "curtain", role: "status" },
    h("div", {}, title, h("span", {}, app.text("game.curtain")), h("i", {})),
  );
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
  const timer = setTimeout(lift, LONGEST);
  // The game took the screen: from now on, being back means it is over or
  // the user asked for Deck16.
  addEventListener("blur", () => (away = true), on);
  addEventListener("focus", () => away && lift(), on);
  document.addEventListener("visibilitychange", () => document.hidden && (away = true), on);
  // An open dialog covers the rest of the page.
  (document.querySelector("dialog[open]") ?? document.body).append(curtain);
  return lift;
}
