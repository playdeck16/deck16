// SPDX-License-Identifier: GPL-3.0-only

// A box turned by a hand, without a window: the few things it asks a page
// for are played here, and so is the time.

import assert from "node:assert/strict";
import { test } from "node:test";

let now = 0;
let frame: ((now: number) => void) | null = null;
Object.assign(globalThis, {
  matchMedia: () => ({ matches: false, addEventListener: () => {} }),
  requestAnimationFrame: (draw: (now: number) => void) => ((frame = draw), 1),
  cancelAnimationFrame: () => (frame = null),
  addEventListener: () => {},
  getComputedStyle: () => ({ transform: "none", getPropertyValue: () => "" }),
  DOMMatrix: class {},
});
performance.now = () => now;
const { BoxMotion } = await import("../src/motion/box-motion.ts");

/** A box, and a hand for it. `upset` once it stomps its foot or falls. */
function box() {
  const heard = new Map<string, (event: object) => void>();
  const seen = { upset: false, angle: 0 };
  const animation = { finished: new Promise(() => {}), cancel: () => {} };
  const element = {
    style: {
      set transform(value: string) {
        seen.angle = Number(/rotateY\((.+)deg/.exec(value)?.[1]);
      },
    },
    classList: { add: () => {}, remove: () => {}, toggle: () => {} },
    animate: () => ((seen.upset = true), animation),
    addEventListener: (type: string, run: (event: object) => void) => heard.set(type, run),
    setPointerCapture: () => {},
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 300, height: 400 }),
  } as unknown as HTMLElement;
  const motion = new BoxMotion({ box: element, grip: element, body: element, pad: null }, { x: 0, y: 0 });
  let x = 0;
  const event = () => ({
    button: 0, buttons: 1, clientX: x, clientY: 0, pointerId: 1, pointerType: "mouse", preventDefault: () => {},
  });
  const pass = () => {
    now += 16;
    const draw = frame;
    frame = null;
    draw?.(now);
  };
  return {
    seen,
    motion,
    grab: () => heard.get("pointerdown")!(event()),
    let_go: () => heard.get("pointerup")!(event()),
    /** Turns it by so many degrees in so many milliseconds. */
    turn: (degrees: number, time: number) => {
      const steps = Math.round(time / 16);
      for (let i = 0; i < steps && !seen.upset; i++) {
        x += degrees / 0.72 / steps;
        pass();
        heard.get("pointermove")!(event());
      }
    },
    wait: (time: number) => {
      for (let i = 0; i < time / 16; i++) pass();
    },
    /** Waits until it stands still after a throw. */
    settle: () => {
      for (let i = 0; i < 600 && !motion.resting; i++) pass();
      assert.ok(motion.resting);
    },
  };
}

test("a hand that turns a box twice around makes it dizzy", () => {
  const { seen, grab, turn } = box();
  grab();
  turn(700, 700);
  assert.equal(seen.upset, false);
  turn(40, 48);
  assert.equal(seen.upset, true);
});

test("a throw that has come to rest does not count for the next hand", () => {
  for (const back of [-1, 1]) {
    const { seen, grab, turn, let_go, settle } = box();
    grab();
    turn(160, 300);
    let_go();
    settle();
    assert.equal(seen.upset, false);
    grab();
    turn(back * 700, 700);
    assert.equal(seen.upset, false, `turned ${back * 700} degrees`);
    turn(back * 40, 48);
    assert.equal(seen.upset, true);
  }
});
