// SPDX-License-Identifier: GPL-3.0-only

// Scans and pictures as large as the window, one after the other. A click on
// one goes nearer, to where it was made; a click beside it closes.

import type { App } from "../app.ts";
import { h } from "../design/dom.ts";
import { coming, farPicture, missing } from "./far-picture.ts";
import { blade, dialogKeys, swipes } from "./slides.ts";
import { openStage } from "./stage.ts";

/** One picture, by the name the core knows it under, and what it shows. */
export interface Close {
  name: string;
  title: string;
}

/** Begins with number `first`. `seen` hears which one is shown. */
export function lookCloser(
  app: App, pictures: readonly Close[], first = 0, seen: (index: number) => void = () => {},
): void {
  const several = pictures.length > 1;
  let now = first;
  let turn = 0;
  let picture: HTMLImageElement | null = null;
  let near = false;
  let held: { x: number; y: number; left: number; top: number } | null = null;
  /** Until then a click is only the end of a pull. */
  let pulled = -Infinity;

  const room = h("div", { class: "closer" }, coming(app));
  const count = h("output", { class: "closer-count", hidden: !several });
  const step = (by: -1 | 1) => void show((now + by + pictures.length) % pictures.length);
  const stage = openStage(
    app, pictures[first]!.title, "closer-window", [count],
    h("div", { class: "slides-frame closer-frame" }, room, ...(several
      ? [
          blade(app.text("vault.previousPicture"), -1, () => step(-1)),
          blade(app.text("vault.nextPicture"), 1, () => step(1)),
        ]
      : [])),
    () => (turn += 1),
  );

  const setNear = (on: boolean) => {
    near = on;
    room.classList.toggle("near", on);
  };

  const show = async (index: number, again = false) => {
    const mine = (turn += 1);
    now = index;
    const { name, title } = pictures[index]!;
    count.value = `${index + 1} / ${pictures.length}`;
    stage.element.querySelector("h2")!.textContent = title;
    stage.element.setAttribute("aria-label", title);
    const wait = () => {
      if (mine !== turn) return;
      picture = null;
      setNear(false);
      room.replaceChildren(coming(app));
    };
    const slow = setTimeout(wait, 200);
    try {
      const image = await farPicture(`${name}/show`, again);
      if (mine !== turn) return;
      image.alt = title;
      image.draggable = false;
      image.dataset["tip"] = app.text("vault.closerTip");
      picture = image;
      setNear(false);
      room.replaceChildren(image);
      seen(index);
      // The small one is there first; the whole scan takes its place.
      farPicture(name, again).then(({ src }) => (image.src = src), () => undefined);
      // The next one is ready when it is asked for.
      if (several) void farPicture(`${pictures[(index + 1) % pictures.length]!.name}/show`).catch(() => {});
    } catch {
      if (mine !== turn) return;
      picture = null;
      setNear(false);
      room.replaceChildren(missing(app, () => void show(index, true), name.startsWith("mods/")));
    } finally {
      clearTimeout(slow);
    }
  };

  const goNear = (image: HTMLImageElement, event: MouseEvent) => {
    const before = image.getBoundingClientRect();
    const x = (event.clientX - before.left) / before.width;
    const y = (event.clientY - before.top) / before.height;
    setNear(!near);
    if (!near) return;
    const after = image.getBoundingClientRect();
    room.scrollLeft = x * after.width - room.clientWidth / 2;
    room.scrollTop = y * after.height - room.clientHeight / 2;
  };
  // Beside the picture is everything that is no button, the head as well.
  stage.element.addEventListener("click", (event) => {
    if (performance.now() - pulled < 300) return;
    if (picture && event.target === picture) goNear(picture, event);
    else if (!(event.target as Element).closest("button,.far-note")) stage.close();
  });
  // Pulled about like a map.
  room.addEventListener("pointerdown", (event) => {
    held = near && event.button === 0
      ? { x: event.clientX, y: event.clientY, left: room.scrollLeft, top: room.scrollTop }
      : null;
  });
  room.addEventListener("pointermove", (event) => {
    if (!held || !(event.buttons & 1)) {
      held = null;
      return;
    }
    const [x, y] = [event.clientX - held.x, event.clientY - held.y];
    if (Math.abs(x) + Math.abs(y) > 5) pulled = Infinity;
    room.scrollLeft = held.left - x;
    room.scrollTop = held.top - y;
  });
  room.addEventListener("pointerup", () => {
    if (pulled === Infinity) pulled = performance.now();
  });
  if (several) {
    // Near, a swipe moves the picture about.
    swipes(room, (by) => {
      if (near) return;
      pulled = performance.now();
      step(by);
    });
    dialogKeys(stage.element, { ArrowLeft: () => step(-1), ArrowRight: () => step(1) });
  }
  void show(first);
}
