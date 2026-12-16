// SPDX-License-Identifier: GPL-3.0-only

// The game's own art behind everything. The pictures are blurred beforehand,
// so nothing has to be blurred while the app runs, and only the one in view
// (and the one fading out) is in memory.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import type { View } from "../views/view.ts";

const FADE = 900;

export function backdrop(app: App): View {
  const element = h("div", { class: "backdrop", "aria-hidden": "true" });
  let shown = "";

  const draw = () => {
    const { page } = app.state;
    element.dataset["mood"] = page === "play" ? page : page === "carousel" || page === "more" ? "carousel" : "page";
    // The game view shows the sharper version, all others the soft one.
    const name = (page === "more" ? app.coming : app.game).look.backdrop;
    const picture =
      app.picture(page === "play" ? `bgb/${name}.jpg` : `bgs/${name}.jpg`) ??
      app.picture(`bgb/${name}.jpg`);
    if (shown === (picture ?? "")) return;
    shown = picture ?? "";
    const old = [...element.children];
    if (picture) {
      const layer = h("i");
      layer.style.backgroundImage = `url("${picture}")`;
      element.append(layer);
      const appear = () => layer.classList.add("on");
      const image = new Image();
      image.src = picture;
      image.decode().then(appear, appear);
    }
    setTimeout(() => old.forEach((layer) => layer.remove()), FADE + 300);
    if (!picture) old.forEach((layer) => layer.classList.remove("on"));
  };
  draw();
  return {
    element,
    update: (_, changed) => {
      if (changed.has("page") || changed.has("game") || changed.has("coming")) draw();
    },
  };
}
