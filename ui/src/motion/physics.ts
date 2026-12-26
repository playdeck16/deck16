// SPDX-License-Identifier: GPL-3.0-only

// The calculations behind the moving boxes, without any element in sight.

export interface Spring {
  position: number;
  velocity: number;
}

/** One step of a damped spring towards `target`. */
export function springStep(
  spring: Spring,
  target: number,
  stiffness: number,
  damping: number,
  seconds: number,
): void {
  spring.velocity +=
    ((target - spring.position) * stiffness - spring.velocity * damping) * seconds;
  spring.position += spring.velocity * seconds;
}

/** The share of the way to go in `seconds`, the same at every frame rate. */
export const approach = (seconds: number, speed = 7): number => 1 - Math.exp(-seconds * speed);

export const clamp = (value: number, low: number, high: number): number =>
  Math.max(low, Math.min(high, value));

/** The angle equal to `rest` (plus full turns) that is closest to `angle`. */
export const nearestTurn = (angle: number, rest: number): number =>
  rest + Math.round((angle - rest) / 360) * 360;

/** The shortest way from `angle` to the direction of `target`. */
export const shortestTo = (angle: number, target: number): number =>
  angle + ((((target - angle) % 360) + 540) % 360) - 180;

/**
 * The two angles of a box in degrees, read from what is on the screen: the
 * matrix of `rotateX(x) rotateY(y)`. Both between -180 and 180.
 */
export function anglesOf(matrix: { m11: number; m22: number; m23: number; m31: number }) {
  const degrees = (sine: number, cosine: number) => (Math.atan2(sine, cosine) * 180) / Math.PI;
  return { x: degrees(matrix.m23, matrix.m22), y: degrees(matrix.m31, matrix.m11) };
}

/** From 1 close to a point down to 0 further away, with soft ends. */
export function nearness(distance: number, reach: number): number {
  const near = clamp(reach - distance, 0, 1);
  return near * near * (3 - 2 * near);
}

/**
 * Where the box at `offset` from the middle of the carousel goes. Works with
 * fractions, so the row can follow a finger.
 */
export function carouselPlace(offset: number, boxWidth: number) {
  const distance = Math.abs(offset);
  const x =
    distance < 1
      ? offset * boxWidth * 1.3
      : Math.sign(offset) * (boxWidth * 1.3 + (distance - 1) * boxWidth * 1.15);
  return {
    x,
    z: -distance * 340,
    scale: 1 - Math.min(distance, 1) * 0.17 - Math.max(distance - 1, 0) * 0.04,
  };
}

/** The index a released swipe settles on. `speed` in pixels per millisecond. */
export function swipeTarget(
  index: number,
  moved: number,
  speed: number,
  spacing: number,
  last: number,
): number {
  return clamp(Math.round(index - moved / spacing - (speed * 75) / spacing), 0, last);
}

/** What a box has had enough of: being shaken, or being spun. */
export type Upset = "angry" | "dizzy";

/** Less than this is a trembling hand and no change of direction. In degrees. */
const SWING = 18;
/** Turning slower than this is looking. In degrees per second. */
const FAST = 300;
/** So long it may be slower without being forgotten: a finger has to lift. */
const PAUSE = 500;
/** Two full turns, less what is missing when somebody lets go early. */
const TURNS = 2 * 360 - 20;
/** The third time to and fro is under way: five changes of direction. */
const CHANGES = 5;

/**
 * Notices when a box is spun or shaken instead of looked at. Two fast full
 * turns the same way make it dizzy, over several grabs too, since a phone is
 * too narrow for them in one go. Three times to and fro make it angry.
 */
export class Temper {
  /** Where this way of turning began, and the furthest it has come. */
  #start = 0;
  #end = 0;
  #way = 0;
  /** Whether a hand turned it this way, and not only the spring back. */
  #turned = true;
  /** When it last was fast, and when each change of direction was. */
  #fast = 0;
  #changed = 0;
  #changes: number[] = [];
  #last = { position: 0, at: 0 };

  /** From here on, with nothing held against anybody. */
  calm(position: number, now: number): void {
    this.#start = this.#end = position;
    this.#way = 0;
    this.#turned = true;
    this.#fast = this.#changed = now;
    this.#changes = [];
    this.#last = { position, at: now };
  }

  /** The box was grabbed: a new shake, but maybe still the same spin. */
  grabbed(): void {
    this.#changes = [];
  }

  /** The box stands at `position` now; `held` while a hand moves it. */
  moved(position: number, now: number, held: boolean): Upset | null {
    const { position: before, at } = this.#last;
    this.#last = { position, at: now };
    if (now > at && (Math.abs(position - before) / (now - at)) * 1000 >= FAST) this.#fast = now;
    if (now - this.#fast > PAUSE) {
      this.calm(position, now);
      return null;
    }

    const step = position - this.#end;
    if (!this.#way || Math.sign(step) === this.#way) {
      if (step) this.#way = Math.sign(step);
      this.#end = position;
    } else if (Math.abs(step) >= SWING) {
      // A quick swing the other way, however short. Only a hand can shake,
      // not the spring.
      if (now - this.#changed < PAUSE) this.#fast = now;
      this.#changed = now;
      const swing = Math.abs(this.#end - this.#start) >= SWING;
      this.#changes = this.#changes.filter((time) => now - time < CHANGES * PAUSE);
      if (held && swing) this.#changes.push(now);
      this.#start = this.#end;
      this.#end = position;
      this.#way = -this.#way;
      this.#turned = held;
    }
    // What the spring does on its way back is nobody's fault, and does not
    // count when a hand goes on with it.
    if (!this.#turned) this.#start = this.#end;
    this.#turned ||= held;
    if (held && this.#changes.length >= CHANGES) return "angry";
    return Math.abs(this.#end - this.#start) >= TURNS ? "dizzy" : null;
  }
}
