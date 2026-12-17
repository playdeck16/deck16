// SPDX-License-Identifier: GPL-3.0-only

// Left alone, the box gets bored: it looks around a little, and once in a
// while it turns all the way round.

import { reducedMotion } from "./reduced.ts";
import { atRest } from "./rest.ts";

type Move = [Keyframe[], number];

const still = { transform: "none" };
const at = (transform: string, offset: number): Keyframe => ({ transform, offset });

const MOVES: Move[] = [
  // Left, then right.
  [[still, at("rotateY(-24deg)", 0.2), at("rotateY(-24deg)", 0.36), at("rotateY(20deg)", 0.62), at("rotateY(20deg)", 0.78), still], 4600],
  // Only one way.
  [[still, at("rotateY(26deg)", 0.3), at("rotateY(26deg)", 0.6), still], 2800],
  // Up, curious.
  [[still, at("rotateX(9deg) rotateY(-12deg)", 0.3), at("rotateX(9deg) rotateY(-12deg)", 0.65), still], 3000],
  // Leans over.
  [[still, at("translateX(14px) rotateZ(3.5deg)", 0.35), at("translateX(14px) rotateZ(3.5deg)", 0.65), still], 2600],
];
const SPIN: Move = [[{ transform: "rotateY(0)" }, { transform: "rotateY(360deg)" }], 2200];

/** After how many moves the box turns round: four to six. */
const untilSpin = () => 4 + Math.floor(Math.random() * 3);

/** Starts the boredom. Returns the function that ends it. */
export function getBored(body: () => HTMLElement | null, mayMove: () => boolean): () => void {
  let timer = 0;
  let left = untilSpin();
  let last = -1;
  const move = (element: HTMLElement) => {
    let chosen = SPIN;
    if (left-- <= 0) {
      left = untilSpin();
    } else {
      // Never the same one twice in a row.
      last = (last + 1 + Math.floor(Math.random() * (MOVES.length - 1))) % MOVES.length;
      chosen = MOVES[last]!;
    }
    element.animate(chosen[0], { duration: chosen[1], easing: "ease-in-out" });
  };
  const wait = () => {
    timer = window.setTimeout(() => {
      const element = body();
      const free = element && element.getAnimations().length === 0;
      if (free && !atRest() && !reducedMotion() && mayMove()) move(element);
      wait();
    }, 8000 + Math.random() * 8000);
  };
  wait();
  return () => clearTimeout(timer);
}
