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
