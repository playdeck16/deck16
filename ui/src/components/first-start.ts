// SPDX-License-Identifier: GPL-3.0-only

// The very first start: gets ahead what comes from far away, so that from
// then on the title plays at once and nothing has to appear bit by bit.

import type { App } from "../app.ts";
import { artAddress } from "../core/bridge.ts";
import * as commands from "../core/commands.ts";
import { SETTING } from "../core/preferences.ts";
import { PICKS } from "../data/picks.ts";
import { ROOMS } from "../data/vault.ts";
import { h } from "../design/dom.ts";
import { wordmark } from "../design/icons.ts";
import { button } from "./controls.ts";
import { isHere, picturesOf } from "./exhibit.ts";
import { coverName, hasBook } from "./reader.ts";

/** Longer than this nobody waits; the rest comes while the window is used. */
const PATIENCE = 20_000;
const AT_ONCE = 8;
const FADE = 260;

/** The pictures seen first in The Vault and among the mods. */
function pictures(app: App): string[] {
  const rooms = Object.values(ROOMS);
  const pieces = rooms.flatMap(({ exhibits }) => exhibits.flatMap(({ looks }) => looks))
    .filter(({ piece }) => isHere(app, piece));
  const covers = rooms.flatMap(({ books }) => books.filter((book) => hasBook(app, book)).map(coverName));
  const mods = Object.values(PICKS).flat().map(({ cover, entry }) => cover ?? entry.picture);
  return [
    ...new Set([
      ...pieces.map(({ piece }) => `${picturesOf(piece)[0]}/small`),
      ...covers.filter((name) => name !== null),
      ...mods.filter((name) => name !== undefined).map((name) => `mods/${name}/small`),
    ]),
  ];
}

/** Answers when everything is there, or when nobody wants to wait longer. */
export async function firstStart(app: App): Promise<void> {
  if (app.start.settings.interface["first-start"]) return;
  const names = pictures(app);
  const all = names.length + 1;
  let done = 0;
  const bar = h("i", {});
  // The boxes of the games light up one after the other.
  const boxes = app.titles.flatMap(({ versions: [game] }) => {
    const src = app.picture(app.edition(game).front);
    return src ? [h("img", { src, alt: "", draggable: "false" })] : [];
  });
  const curtain = h(
    "div",
    { class: "curtain working first-start", role: "status" },
    h("div", {}, h("div", { class: "first-boxes", "aria-hidden": "true" }, ...boxes), wordmark(44), h("span", {}, app.text("firstStart.title")), bar),
  );
  const scene = app.picture("bgb/ut99.jpg");
  if (scene) {
    const behind = h("s", { "aria-hidden": "true" });
    behind.style.backgroundImage = `url("${scene}")`;
    curtain.prepend(behind);
    // Before anything is shown, so that the picture does not jump in.
    const ready = new Image();
    ready.src = scene;
    await ready.decode().catch(() => {});
  }
  const step = () => {
    done += 1;
    bar.style.setProperty("--done", `${(100 * done) / all}%`);
    boxes.forEach((box, at) => box.classList.toggle("lit", at < (boxes.length * done) / all));
  };
  document.body.append(curtain);
  // The very first window is this one.
  commands.windowReady();

  const next = async (): Promise<void> => {
    for (let name = names.shift(); name; name = names.shift()) {
      // What does not come now is asked for again when it is looked at.
      await fetch(artAddress(`vault/${name}`)).then((answer) => answer.arrayBuffer()).catch(() => {});
      step();
    }
  };
  const work = Promise.all([commands.startTheme().catch(() => false).then(step), ...Array.from({ length: AT_ONCE }, next)]);
  let enough = () => {};
  const patience = new Promise<void>((resolve) => {
    enough = resolve;
    setTimeout(resolve, PATIENCE);
  });
  const skip = button({ label: app.text("firstStart.skip"), small: true, onClick: () => enough() });
  curtain.lastElementChild!.append(
    h("div", { class: "curtain-work" }, h("p", {}, app.text("firstStart.text")), skip),
  );
  await Promise.race([work, patience]);
  // Only once: whoever was offline gets the rest as it is looked at.
  void commands.setSetting(SETTING.firstStart, "true").catch(() => {});
  setTimeout(() => curtain.classList.add("going"));
  setTimeout(() => curtain.remove(), FADE);
}
