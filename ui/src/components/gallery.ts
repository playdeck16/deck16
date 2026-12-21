// SPDX-License-Identifier: GPL-3.0-only

// Pictures to go through one by one, as large as the window, with all of
// them small below.

import type { App } from "../app.ts";
import type { Extra } from "../data/vault.ts";
import { css, h } from "../design/dom.ts";
import { artAddress } from "../core/bridge.ts";
import { coming, farPicture, missing } from "./far-picture.ts";
import { blade, dialogKeys, swipes } from "./slides.ts";
import { openStage } from "./stage.ts";

export type Shot = NonNullable<Extra["pictures"]>[number];

/** Those of its pictures that came with the app. */
export const shotsOf = (app: App, extra: Extra): Shot[] =>
  (extra.pictures ?? []).filter(({ picture }) => app.picture(`vault/${picture}_show.webp`));

/** Whether the click met the picture itself, not the empty room it leaves
 *  in its own frame. */
function isOn(image: HTMLImageElement, { clientX, clientY }: MouseEvent): boolean {
  const { left, top, width, height } = image.getBoundingClientRect();
  const scale = Math.min(width / image.naturalWidth, height / image.naturalHeight);
  return (
    Math.abs(clientX - left - width / 2) <= (image.naturalWidth * scale) / 2 &&
    Math.abs(clientY - top - height / 2) <= (image.naturalHeight * scale) / 2
  );
}

export function openGallery(app: App, title: string, shots: readonly Shot[]): void {
  let now = 0;
  let turn = 0;
  const place = h("div", { class: "shot" });
  const caption = h("output", { class: "shot-name" });

  const show = async (index: number, again = false) => {
    now = (index + shots.length) % shots.length;
    const mine = (turn += 1);
    const { picture, name } = shots[now]!;
    const count = `${now + 1} / ${shots.length}`;
    caption.value = name ? `${name} · ${count}` : count;
    small.forEach((one, i) => one.setAttribute("aria-pressed", String(i === now)));
    small[now]!.scrollIntoView({ block: "nearest", inline: "center" });
    const slow = setTimeout(() => mine === turn && place.replaceChildren(coming(app)), 200);
    try {
      const image = await farPicture(`${picture}/show`, again);
      if (mine !== turn) return;
      image.alt = name ?? title;
      image.draggable = false;
      // A picture that is small stays small: at most half as large again.
      css(image, { "--most-w": `${image.naturalWidth * 1.5}px`, "--most-h": `${image.naturalHeight * 1.5}px` });
      place.replaceChildren(image);
      // The next one is ready when it is asked for.
      const next = shots[(now + 1) % shots.length]!;
      void farPicture(`${next.picture}/show`).catch(() => {});
    } catch {
      if (mine === turn) place.replaceChildren(missing(app, () => void show(now, true)));
    } finally {
      clearTimeout(slow);
    }
  };

  const small = shots.map(({ picture, name }, index) => {
    const one = h("button", { type: "button", "aria-label": name ?? String(index + 1), on: { click: () => void show(index) } });
    one.style.backgroundImage = `url("${artAddress(`vault/${picture}/small`)}")`;
    return one;
  });
  const arrow = (step: -1 | 1) =>
    blade(app.text(step < 0 ? "vault.previousPicture" : "vault.nextPicture"), step, () => void show(now + step));

  const { element, close } = openStage(
    app, title, "gallery", [],
    h("div", { class: "desk" }, place, arrow(-1), arrow(1), h("footer", {}, caption, h("div", { class: "strip" }, ...small))),
    () => (turn += 1),
  );
  let swiped = -Infinity;
  swipes(place, (step) => {
    swiped = performance.now();
    void show(now + step);
  });
  // The click that ends a swipe is none.
  element.addEventListener("click", (event) => {
    if (performance.now() - swiped < 300) return;
    const { target } = event;
    if (target instanceof HTMLImageElement && isOn(target, event)) void show(now + 1);
    // Beside the picture, and beside everything that can be clicked.
    else if (!(target as Element).closest("button,a,.strip,.shot-name,.far-note")) close();
  });
  dialogKeys(element, {
    ArrowLeft: () => void show(now - 1),
    ArrowRight: () => void show(now + 1),
    Home: () => void show(0),
    End: () => void show(shots.length - 1),
  });
  void show(0);
}
