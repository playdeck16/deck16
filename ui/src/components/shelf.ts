// SPDX-License-Identifier: GPL-3.0-only

// Boxes in a row, the chosen one large in the middle. Where the row is and
// what can be done with a box is up to the view around it.

import type { App } from "../app.ts";
import { createBox } from "./box.ts";
import { createPad, dark, light } from "./pad.ts";
import { css, h } from "../design/dom.ts";
import { icon, symbol, wordmark } from "../design/icons.ts";
import { BoxMotion } from "../motion/box-motion.ts";
import { anglesOf, carouselPlace, clamp, nearness, swipeTarget } from "../motion/physics.ts";
import type { Game } from "../data/games.ts";
import type { View } from "../views/view.ts";

/** How the boxes at the side are turned: towards the middle. */
const SIDE_TURN = 14;
const LEAN = -5;

interface Item {
  element: HTMLElement;
  body: HTMLElement;
  box: HTMLElement;
  pad: HTMLElement;
}

export interface ShelfOptions {
  label: string;
  games: readonly Game[];
  first: Game;
  /** Goes below the boxes. */
  info: HTMLElement;
  /** Whatever else is in the corners. */
  extras?: HTMLElement[];
  onFront: (game: Game) => void;
  /** The box in front was clicked. `turn` shows its other side. */
  onOpen: (game: Game, turn: () => void) => void;
}

export interface Shelf extends View {
  /** Brings a game to the front. */
  bring: (game: Game) => void;
}

export function shelf(app: App, options: ShelfOptions): Shelf {
  const { games } = options;
  const last = games.length - 1;
  let index = Math.max(0, games.indexOf(options.first));
  let items: Item[] = [];
  let height = 300;
  let motion: BoxMotion | null = null;
  const listeners = new AbortController();
  const on = { signal: listeners.signal };

  const stage = h("div", { class: "carousel-stage" });
  const title = h("div", { class: "carousel-title" });
  const arrow = (direction: -1 | 1) =>
    h(
      "button",
      {
        type: "button",
        class: `carousel-arrow ${direction < 0 ? "left" : "right"}`,
        "aria-label": app.text(direction < 0 ? "carousel.previous" : "carousel.next"),
        on: { click: () => move(index + direction) },
      },
      icon(direction < 0 ? "before" : "after", 28),
    );
  const [previous, next] = [arrow(-1), arrow(1)];

  const element = h(
    "section",
    { class: "screen carousel", "aria-label": options.label },
    h("div", { class: "brand", role: "img", "aria-label": "Deck16" }, wordmark(25), symbol(42)),
    title,
    stage,
    options.info,
    previous,
    next,
    ...(options.extras ?? []),
  );

  let turned = false;
  let movesUntil = 0;
  let lightTimer = 0;
  let stopLight = () => {};

  /**
   * The light changes pads when the row has almost arrived: switching it
   * takes the machine a few frames, which the start of the move would lose.
   */
  const lightFront = (after: number) => {
    clearTimeout(lightTimer);
    stopLight();
    lightTimer = window.setTimeout(() => {
      items.forEach(({ pad }, i) => i !== index && dark(pad));
      const front = items[index];
      if (front) stopLight = light(front.pad);
    }, after);
  };
  const enter = () =>
    options.onOpen(games[index]!, () => {
      turned = !turned;
      motion?.show(turned ? 164 : 0);
    });

  const move = (to: number) => {
    const target = clamp(to, 0, last);
    if (target === index) return;
    index = target;
    options.onFront(games[index]!);
    arrange();
  };

  // ---------------------------------------------------------- the boxes

  const build = () => {
    motion?.destroy();
    motion = null;
    const room = stage.clientHeight || innerHeight * 0.6;
    height = Math.round(clamp(room * 0.66, 150, 480));
    stage.style.paddingTop = `${Math.round(room * 0.11)}px`;
    const padWidth = height;
    items = games.map((game, i): Item => {
      const { pad: look } = game.look;
      const box = createBox(app, game, height);
      const body = h("div", { class: "sway" }, box);
      const pad = createPad(app, look, Math.round(padWidth * 0.62));
      const item = h(
        "div",
        {
          class: "item",
          role: "button",
          tabindex: "0",
          "aria-label": game.name,
          tip: app.text("carousel.bringTip"),
        },
        body,
        pad,
      );
      css(item, {
        "--sway-delay": `${(-i * 1.7).toFixed(1)}s`,
        "--pad-top": `${Math.round(height * 1.13 - padWidth * look.ratio * look.centre)}px`,
        "--pad-width": `${padWidth}px`,
      });
      return { element: item, body, box, pad };
    });
    // In their places before they are in the window: otherwise all of them
    // would travel there from the middle.
    place(index);
    stage.replaceChildren(...items.map((item) => item.element));
    arrange();
    lightFront(0);
  };

  /** Puts the row so that position `middle` (may be a fraction) is in front. */
  const place = (middle: number) => {
    const width = Math.round(height * 0.8);
    const edge = stage.clientWidth / 2 + height * 0.6;
    items.forEach(({ element: item, pad }, i) => {
      const { x, z, scale } = carouselPlace(i - middle, width);
      item.style.transform = `translateX(${x.toFixed(1)}px) translateZ(${z.toFixed(1)}px) scale(${scale.toFixed(3)})`;
      // Far pads are seen from the middle, so they seem to shift outwards.
      // Set on the pad alone and not handed down (see carousel.css): what
      // every spark of the light inherits is worked out anew for each one.
      pad.style.setProperty("--pad-shift", `${((x * 0.42 * height) / (2600 - z)).toFixed(1)}px`);
      // What is outside the window is not drawn, but still travels along.
      item.classList.toggle("far", (Math.abs(x) * 2600) / (2600 - z) > edge);
      item.style.zIndex = String(10 - Math.round(Math.abs(i - middle)));
    });
  };

  const sideTurn = (i: number) => (i < index ? SIDE_TURN : -SIDE_TURN);

  const arrange = () => {
    place(index);
    movesUntil = performance.now() + 900;
    lightFront(700);
    // Pulled a little and let go: the same box stays in front as it is.
    if (!motion || !items[index]?.element.classList.contains("on")) {
      motion?.destroy();
      motion = null;
      turned = false;
      // Each box goes on from the pose it is seen in, also in the middle of
      // a turn. All are read first: a change in between would make each slow.
      const poses = items.map(({ element: item, box }, i) =>
        box.style.transform && (i === index || item.classList.contains("on")) ? poseOf(box) : null,
      );
      items.forEach(({ element: item, box, body, pad }, i) => {
        const pose = poses[i];
        if (i === index) {
          item.classList.add("on");
          item.removeAttribute("data-tip");
          motion = new BoxMotion(
            { box, body, grip: body, pad: pad.querySelector(".pad-picture"), padWidth: height },
            { x: LEAN, y: SIDE_TURN },
            { x: (pose?.x ?? LEAN) - LEAN, y: (pose?.y ?? 0) - SIDE_TURN },
          );
          return;
        }
        if (pose) {
          // Thrown round several times, it would unwind all of them on its
          // way to the side. So it starts there without the full turns.
          box.style.transform = turnedTo(pose.x, pose.y);
          box.getBoundingClientRect();
        }
        item.classList.remove("on");
        item.dataset["tip"] = app.text("carousel.bringTip");
        box.style.transform = turnedTo(LEAN, sideTurn(i));
      });
    }

    const game = games[index]!;
    const logo = app.picture(game.look.logo);
    title.replaceChildren(
      logo
        ? h("img", { src: logo, alt: game.name, draggable: "false" })
        : h("h1", {}, game.name),
    );
    previous.disabled = index === 0;
    next.disabled = index === last;
  };

  /** The boxes at the side notice the pointer too, a little. */
  let hover = 0;
  const notice = (event: PointerEvent) => {
    if (hover) return;
    hover = requestAnimationFrame(() => {
      hover = 0;
      // While the row moves, it has the machine for itself.
      if (performance.now() < movesUntil) return;
      // All questions first: a change in between would make each one slow.
      const places = items.map(({ element: item, box }, i) =>
        i === index || item.classList.contains("far") ? null : box.getBoundingClientRect(),
      );
      items.forEach(({ box }, i) => {
        const at = places[i];
        if (!at) return;
        const dx = (event.clientX - at.left - at.width / 2) / at.width;
        const dy = (event.clientY - at.top - at.height / 2) / at.height;
        const near = nearness(Math.hypot(dx, dy * 0.8), 1.2);
        const x = LEAN - clamp(dy, -1, 1) * 7 * near;
        const y = sideTurn(i) + clamp(dx, -1, 1) * 16 * near;
        box.style.transform = turnedTo(x, y);
      });
    });
  };
  element.addEventListener("pointermove", (event) => {
    motion?.follow(event);
    if (!swipe?.moved) notice(event);
  });

  // ------------------------------------------------------------- clicks

  /**
   * The boxes further back lie behind the plane of the stage, where the
   * browser does not find them. So look for them by their outline.
   */
  const itemAt = (x: number, y: number): number => {
    let best = -1;
    items.forEach(({ box, pad }, i) => {
      const a = box.getBoundingClientRect();
      const b = (pad.querySelector(".pad-picture") ?? box).getBoundingClientRect();
      const inside =
        x >= Math.min(a.left, b.left) && x <= Math.max(a.right, b.right) &&
        y >= a.top && y <= Math.max(a.bottom, b.bottom);
      if (inside && (best < 0 || Math.abs(i - index) < Math.abs(best - index))) best = i;
    });
    return best;
  };
  stage.addEventListener("click", (event) => {
    if (performance.now() - swipedAt < 300) return;
    const direct = items.findIndex((item) => item.element.contains(event.target as Node));
    const hit = direct === index ? direct : itemAt(event.clientX, event.clientY);
    if (hit < 0) return;
    if (hit !== index) move(hit);
    else if (!motion?.dragged) enter();
  });

  // ----------------------------------------------------- keys and wheel

  addEventListener(
    "keydown",
    (event) => {
      if (document.querySelector("dialog[open]")) return;
      // A slider, such as the volume, takes its own keys.
      if (event.target instanceof HTMLInputElement) return;
      if (event.key === "ArrowLeft") move(index - 1);
      else if (event.key === "ArrowRight") move(index + 1);
      else if (event.key === "Home") move(0);
      else if (event.key === "End") move(last);
      else if (event.key === "Enter" || event.key === " ") {
        // A focused button does its own thing.
        if (event.target instanceof HTMLButtonElement) return;
        event.preventDefault();
        const focused = items.findIndex((item) => item.element === document.activeElement);
        if (focused >= 0 && focused !== index) move(focused);
        else if (!event.repeat) enter();
      }
    },
    on,
  );
  let wheelRest = 0;
  element.addEventListener(
    "wheel",
    (event) => {
      if (event.target instanceof HTMLInputElement) return;
      const turn = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
      if (performance.now() < wheelRest || Math.abs(turn) < 8) return;
      wheelRest = performance.now() + 450;
      move(index + Math.sign(turn));
    },
    { passive: true },
  );

  // ------------------------------------------------------------ swiping

  let swipe: { id: number; x: number; lastX: number; lastTime: number; speed: number; moved: boolean } | null = null;
  let swipedAt = -Infinity;
  const spacing = () => Math.round(height * 0.8) * 1.3;

  element.addEventListener("pointerdown", (event) => {
    const target = event.target as Element;
    if (event.button !== 0 || target.closest(".item.on .sway,button,input")) return;
    event.preventDefault();
    const now = performance.now();
    swipe = { id: event.pointerId, x: event.clientX, lastX: event.clientX, lastTime: now, speed: 0, moved: false };
  });
  const endSwipe = (x: number) => {
    const done = swipe;
    swipe = null;
    if (!done?.moved) return;
    swipedAt = performance.now();
    stage.classList.remove("dragged");
    const target = swipeTarget(index, x - done.x, done.speed, spacing(), last);
    if (target === index) arrange();
    else move(target);
  };
  addEventListener(
    "pointermove",
    (event) => {
      if (!swipe || event.pointerId !== swipe.id) return;
      if (event.pointerType === "mouse" && !(event.buttons & 1)) {
        endSwipe(swipe.lastX);
        return;
      }
      const moved = event.clientX - swipe.x;
      if (!swipe.moved && Math.abs(moved) < 6) return;
      swipe.moved = true;
      stage.classList.add("dragged");
      const now = performance.now();
      if (now > swipe.lastTime) {
        const speed = (event.clientX - swipe.lastX) / (now - swipe.lastTime);
        swipe.speed = swipe.speed * 0.6 + speed * 0.4;
      }
      swipe.lastX = event.clientX;
      swipe.lastTime = now;
      // Past either end it gets heavy.
      let middle = index - moved / spacing();
      if (middle < 0) middle *= 0.35;
      if (middle > last) middle = last + (middle - last) * 0.35;
      place(middle);
    },
    on,
  );
  addEventListener("pointerup", (event) => event.pointerId === swipe?.id && endSwipe(event.clientX), on);
  addEventListener("pointercancel", () => swipe && endSwipe(swipe.x), on);
  addEventListener("blur", () => swipe && endSwipe(swipe.lastX), on);

  // --------------------------------------------------------------- life

  let resizeTimer = 0;
  let builtFor = "";
  const observer = new ResizeObserver(() => {
    clearTimeout(resizeTimer);
    resizeTimer = window.setTimeout(() => {
      const size = `${stage.clientWidth}x${stage.clientHeight}`;
      if (size === builtFor) return;
      builtFor = size;
      build();
    }, 200);
  });

  return {
    element,
    bring: (game) => {
      const at = games.indexOf(game);
      if (at >= 0) move(at);
    },
    shown: () => {
      builtFor = `${stage.clientWidth}x${stage.clientHeight}`;
      build();
      observer.observe(stage);
    },
    destroy: () => {
      listeners.abort();
      observer.disconnect();
      clearTimeout(resizeTimer);
      clearTimeout(lightTimer);
      stopLight();
      cancelAnimationFrame(hover);
      motion?.destroy();
    },
  };
}

/** Written the same way everywhere, so that the browser can go from one to
 *  the other angle by angle. */
const turnedTo = (x: number, y: number): string =>
  `translateZ(0) rotateX(${x.toFixed(2)}deg) rotateY(${y.toFixed(2)}deg)`;

/** How the box is turned on the screen right now. */
const poseOf = (box: HTMLElement) =>
  anglesOf(new DOMMatrixReadOnly(getComputedStyle(box).transform));
