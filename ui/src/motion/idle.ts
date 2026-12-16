// SPDX-License-Identifier: GPL-3.0-only

// Left alone, the box gets bored: now and then it looks around or hops.

import { reducedMotion } from "./reduced.ts";

const MOVES: [Keyframe[], number][] = [
  [[{ transform: "none" }, { transform: "rotateY(26deg)", offset: 0.3 }, { transform: "rotateY(26deg)", offset: 0.6 }, { transform: "none" }], 2600],
  [[{ transform: "none" }, { transform: "scale(1.025)", offset: 0.5 }, { transform: "none" }], 3200],
  [[{ transform: "none" }, { transform: "translateX(16px) rotateZ(4deg)", offset: 0.35 }, { transform: "translateX(16px) rotateZ(4deg)", offset: 0.65 }, { transform: "none" }], 2400],
  [[{ transform: "none" }, { transform: "translateY(-24px)", offset: 0.35, easing: "ease-in" }, { transform: "none", offset: 0.6 }, { transform: "translateY(-6px)", offset: 0.75 }, { transform: "none" }], 900],
];
const SPIN: [Keyframe[], number] = [[{ transform: "rotateY(0)" }, { transform: "rotateY(360deg)" }], 1600];

/** Starts the boredom. Returns the function that ends it. */
export function getBored(body: () => HTMLElement | null, mayMove: () => boolean): () => void {
  let timer = 0;
  const wait = () => {
    timer = window.setTimeout(() => {
      const element = body();
      if (element && !document.hidden && !reducedMotion() && mayMove()) {
        const [frames, duration] =
          Math.random() < 0.05 ? SPIN : MOVES[Math.floor(Math.random() * MOVES.length)]!;
        element.animate(frames, { duration, easing: "cubic-bezier(.4,0,.2,1)" });
      }
      wait();
    }, 8000 + Math.random() * 8000);
  };
  wait();
  return () => clearTimeout(timer);
}
