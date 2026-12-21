// SPDX-License-Identifier: GPL-3.0-only

// A scan as large as the window. A click goes nearer, to where it was made.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { coming, farPicture, missing } from "./far-picture.ts";
import { openStage } from "./stage.ts";

export function lookCloser(app: App, title: string, name: string): void {
  const room = h("div", { class: "closer" }, coming(app));
  const stage = openStage(app, title, "closer-window", [], room);

  const show = async (again: boolean) => {
    let picture: HTMLImageElement;
    try {
      // The one of the showcase is there already; the scan takes its place.
      picture = await farPicture(`${name}/show`, again);
      farPicture(name, again).then(({ src }) => (picture.src = src), () => undefined);
    } catch {
      room.replaceChildren(
        missing(app, () => {
          room.replaceChildren(coming(app));
          void show(true);
        }, name.startsWith("mods/")),
      );
      return;
    }
    if (!stage.element.open) return;
    picture.alt = title;
    picture.draggable = false;
    picture.dataset["tip"] = app.text("vault.closerTip");
    room.replaceChildren(picture);
    let near = false;
    let held: { x: number; y: number; left: number; top: number } | null = null;
    let moved = false;
    const go = (event: MouseEvent) => {
      if (moved) return;
      const before = picture.getBoundingClientRect();
      const at = {
        x: (event.clientX - before.left) / before.width,
        y: (event.clientY - before.top) / before.height,
      };
      near = !near;
      room.classList.toggle("near", near);
      if (!near) return;
      const after = picture.getBoundingClientRect();
      room.scrollLeft = at.x * after.width - room.clientWidth / 2;
      room.scrollTop = at.y * after.height - room.clientHeight / 2;
    };
    picture.addEventListener("click", go);
    // Pulled about like a map.
    room.addEventListener("pointerdown", (event) => {
      moved = false;
      if (!near || event.button !== 0) return;
      held = { x: event.clientX, y: event.clientY, left: room.scrollLeft, top: room.scrollTop };
    });
    room.addEventListener("pointermove", (event) => {
      if (!held || !(event.buttons & 1)) {
        held = null;
        return;
      }
      const [x, y] = [event.clientX - held.x, event.clientY - held.y];
      if (Math.abs(x) + Math.abs(y) > 5) moved = true;
      room.scrollLeft = held.left - x;
      room.scrollTop = held.top - y;
    });
  };
  void show(false);
}
