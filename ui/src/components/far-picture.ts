// SPDX-License-Identifier: GPL-3.0-only

// Pictures of The Vault. The core gets them from the Internet Archive the
// first time, which takes a moment and can fail.

import type { App } from "../app.ts";
import { artAddress } from "../core/bridge.ts";
import { drawKept, h } from "../design/dom.ts";
import { button } from "./controls.ts";

let tries = 0;

/** Waits until the picture is there. `again`: asks anew after a failure. */
export async function farPicture(name: string, again = false): Promise<HTMLImageElement> {
  const picture = new Image();
  picture.src = artAddress(`vault/${name}`) + (again ? `?again=${(tries += 1)}` : "");
  await picture.decode();
  return picture;
}

/**
 * The picture, no larger than it is shown. Large scans get smooth this way,
 * and turning them costs next to nothing.
 */
export function drawn(picture: HTMLImageElement, width: number, height: number): HTMLCanvasElement {
  const canvas = h("canvas", { "aria-hidden": "true" });
  const sharp = Math.min(devicePixelRatio || 1, 2);
  canvas.width = Math.min(Math.round(width * sharp), picture.naturalWidth);
  canvas.height = Math.min(Math.round(height * sharp), picture.naturalHeight);
  drawKept(canvas, () => {
    const context = canvas.getContext("2d");
    if (!context) return;
    context.imageSmoothingQuality = "high";
    context.drawImage(picture, 0, 0, canvas.width, canvas.height);
  });
  return canvas;
}

/** Says that it is on its way. */
export const coming = (app: App): HTMLElement =>
  h(
    "p",
    { class: "far-note", role: "status" },
    h("i", { class: "work-spin", "aria-hidden": "true" }),
    app.text("vault.loading"),
  );

/** Says that it did not come, with a way to ask again. Those of mods come
 *  from other places than the scans of The Vault. */
export const missing = (app: App, again: () => void, ofMod = false): HTMLElement =>
  h(
    "div",
    { class: "far-note", role: "status" },
    h("p", {}, app.text(ofMod ? "mods.pictureMissing" : "vault.missing")),
    button({ label: app.text("activity.again"), small: true, onClick: again }),
  );
