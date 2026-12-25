// SPDX-License-Identifier: GPL-3.0-only

// The game's own art behind everything. The pictures are blurred beforehand,
// so nothing has to be blurred while the app runs, and only the one in view
// (and the one fading out) is in memory.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { reducedMotion } from "../motion/reduced.ts";
import type { View } from "../views/view.ts";

const FADE = 900;

/** The soft picture of a game that stands behind every page. */
export function softPicture(app: App, name: string | undefined): string | null {
  if (!name) return null;
  return app.picture(`bgs/${name}.jpg`) ?? app.picture(`bgb/${name}.jpg`);
}

/** That picture for a screen of its own, dark as on the page of the game. */
export function behind(picture: string): HTMLElement {
  const layer = h("img", { src: picture, alt: "", draggable: "false", decoding: "sync" });
  const element = h("s", { class: "backdrop", "aria-hidden": "true" }, layer);
  element.dataset["mood"] = "play";
  return element;
}

export function backdrop(app: App): View {
  const element = h("div", { class: "backdrop", "aria-hidden": "true" });
  let shown = "";
  let turn = 0;

  const draw = () => {
    const { page } = app.state;
    element.dataset["mood"] = page === "play" || page === "carousel" ? page : "page";
    // The soft version on every page, also on the game's own: a sharper one
    // is restless there. Each game still has its own picture.
    const picture = softPicture(app, app.game.look.backdrop);
    if (shown === (picture ?? "")) return;
    shown = picture ?? "";
    const mine = ++turn;
    const layer = h("img", { src: shown || null, alt: "", draggable: "false" });
    const appear = () => {
      // Another one was wanted while this one was being unpacked.
      if (mine !== turn) return;
      // What is below stays whole until this one covers it, also when several
      // follow each other quickly. So the dark never shows through.
      const below = [...element.children];
      element.append(layer);
      const fading = layer.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: reducedMotion() ? 0 : FADE,
        easing: "ease",
      });
      fading.onfinish = () => below.forEach((old) => old.remove());
    };
    // The very element that is shown is unpacked first: it never comes in empty.
    if (picture) layer.decode().then(appear, appear);
    else appear();
  };
  draw();
  return {
    element,
    update: (_, changed) => {
      if (changed.has("page") || changed.has("game")) draw();
    },
  };
}
