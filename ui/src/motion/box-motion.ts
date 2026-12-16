// SPDX-License-Identifier: GPL-3.0-only

// Turns a box: follows the pointer a little, can be grabbed and thrown, and
// settles like a real thing. Draws only while something moves.

import { approach, clamp, nearestTurn, nearness, shortestTo, springStep } from "./physics.ts";
import { reducedMotion } from "./reduced.ts";
import { falls, shies, stomps } from "./tantrums.ts";

const TURN = { stiffness: 170, damping: 11.5 };
const TILT = { stiffness: 150, damping: 10 };
/** Degrees per pixel while dragging. */
const DRAG_TURN = 0.72;
const DRAG_TILT = 0.4;

export interface BoxParts {
  /** The box itself; gets the rotation. */
  box: HTMLElement;
  /** What can be grabbed: the box and some air around it. */
  grip: HTMLElement;
  /** What hops and falls over. */
  body: HTMLElement;
  /** The picture of the platform, if there is one. */
  pad: HTMLElement | null;
  /** In the carousel the pad is wider than the box; its width in pixels. */
  padWidth?: number;
  /** The element the fallen box lies in, to swap its drawing order. */
  scene?: HTMLElement | null;
}

export class BoxMotion {
  /** True after a drag, until the next press: a drag is not a click. */
  dragged = false;

  readonly #parts: BoxParts;
  readonly #base: { x: number; y: number };
  #rest = 0;
  #turn = { position: 0, velocity: 0 };
  #turnTarget = 0;
  #tilt = { position: 0, velocity: 0 };
  #look = { x: 0, y: 0 };
  #lookTarget = { x: 0, y: 0 };
  #drag: { x: number; y: number; turn: number; tilt: number } | null = null;
  #springing = false;
  #busy = false;
  #frame = 0;
  #lastFrame = 0;
  #listeners = new AbortController();
  #bounds: { rect: DOMRect; at: number } | null = null;

  // For the surprises: direction changes and speed of the current drag.
  #lastX = 0;
  #lastMove = 0;
  #direction = 0;
  #changes: number[] = [];
  #peak = 0;
  #grabbedAt = 0;
  #pressedAt = 0;

  constructor(parts: BoxParts, base: { x: number; y: number }, look = { x: 0, y: 0 }) {
    this.#parts = parts;
    this.#base = base;
    this.#look = { ...look };
    const on = { signal: this.#listeners.signal };
    parts.grip.addEventListener("pointerdown", (event) => this.#grab(event), on);
    parts.grip.addEventListener("pointermove", (event) => this.#pull(event), on);
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"] as const) {
      parts.grip.addEventListener(type, () => this.#release(type === "pointerup"), on);
    }
    addEventListener("blur", () => this.#release(), on);
    this.#wake();
  }

  /** Must be called when the box goes away. */
  destroy(): void {
    this.#listeners.abort();
    cancelAnimationFrame(this.#frame);
    this.#frame = 0;
    this.#drag = null;
    this.#springing = false;
  }

  get resting(): boolean {
    return !this.#drag && !this.#springing && !this.#busy && this.#rest === 0;
  }

  /** Turns the short way round to show another side, and stays there. */
  show(angle: number): void {
    this.#rest = angle;
    this.#turnTo(shortestTo(this.#turn.position, angle));
  }

  /** Leans towards the pointer: not at all from afar, more when it is close. */
  follow(event: PointerEvent): void {
    if (this.#drag || this.#busy) return;
    const now = performance.now();
    if (!this.#bounds || now - this.#bounds.at > 500) {
      this.#bounds = { rect: this.#parts.box.getBoundingClientRect(), at: now };
    }
    const { rect } = this.#bounds;
    const dx = event.clientX - rect.left - rect.width / 2;
    const dy = event.clientY - rect.top - rect.height / 2;
    const near = nearness(Math.hypot(dx, dy) / (Math.max(rect.width, rect.height) * 1.05), 1.15);
    this.#lookTarget = {
      x: -clamp(dy / (rect.height * 0.7), -1, 1) * 8 * near,
      y: clamp(dx / (rect.width * 0.9), -1, 1) * 21 * near,
    };
    this.#wake();
  }

  #turnTo(target: number): void {
    this.#turnTarget = target;
    if (reducedMotion()) {
      this.#turn = { position: target, velocity: 0 };
      this.#tilt = { position: 0, velocity: 0 };
    } else {
      this.#springing = true;
    }
    this.#wake();
  }

  // ------------------------------------------------------------- drawing

  #wake(): void {
    if (this.#frame || this.#listeners.signal.aborted) return;
    this.#lastFrame = 0;
    this.#frame = requestAnimationFrame(this.#draw);
  }

  #draw = (now: number): void => {
    const seconds = this.#lastFrame ? Math.min(0.033, (now - this.#lastFrame) / 1000) : 0.016;
    this.#lastFrame = now;

    const share = reducedMotion() ? 1 : approach(seconds);
    this.#look.x += (this.#lookTarget.x - this.#look.x) * share;
    this.#look.y += (this.#lookTarget.y - this.#look.y) * share;
    if (this.#springing && !this.#drag) this.#spring(seconds);

    const x = this.#base.x + this.#look.x + this.#tilt.position;
    const y = this.#base.y + this.#look.y + this.#turn.position;
    this.#parts.box.style.transform = `translateZ(0) rotateX(${x.toFixed(2)}deg) rotateY(${y.toFixed(2)}deg)`;

    const looking =
      Math.abs(this.#lookTarget.x - this.#look.x) + Math.abs(this.#lookTarget.y - this.#look.y) >
      0.02;
    this.#frame =
      this.#drag || this.#springing || looking ? requestAnimationFrame(this.#draw) : 0;
  };

  #spring(seconds: number): void {
    springStep(this.#turn, this.#turnTarget, TURN.stiffness, TURN.damping, seconds);
    springStep(this.#tilt, 0, TILT.stiffness, TILT.damping, seconds);
    const still =
      Math.abs(this.#turnTarget - this.#turn.position) < 0.05 &&
      Math.abs(this.#turn.velocity) < 0.5 &&
      Math.abs(this.#tilt.position) < 0.05 &&
      Math.abs(this.#tilt.velocity) < 0.5;
    if (!still) return;
    // Full turns are invisible; drop them, so that the numbers stay small.
    this.#turn = { position: this.#rest, velocity: 0 };
    this.#turnTarget = this.#rest;
    this.#tilt = { position: 0, velocity: 0 };
    this.#springing = false;
  }

  // ------------------------------------------------------------ grabbing

  #grab(event: PointerEvent): void {
    if (this.#busy || event.button !== 0) return;
    event.preventDefault();
    this.dragged = false;
    this.#changes = [];
    this.#direction = 0;
    this.#peak = 0;
    this.#grabbedAt = this.#turn.position;
    this.#drag = {
      x: event.clientX,
      y: event.clientY,
      turn: this.#turn.position,
      tilt: this.#tilt.position,
    };
    this.#turn.velocity = 0;
    this.#tilt.velocity = 0;
    this.#lastX = event.clientX;
    this.#lastMove = performance.now();
    this.#pressedAt = this.#lastMove;
    this.#parts.grip.setPointerCapture(event.pointerId);
    this.#wake();
  }

  #pull(event: PointerEvent): void {
    if (!this.#drag) return;
    // Let go outside the window: the release never arrived.
    if (event.pointerType === "mouse" && !(event.buttons & 1)) {
      this.#release();
      return;
    }
    const now = performance.now();
    const step = event.clientX - this.#lastX;
    if (now > this.#lastMove) {
      const speed = (step * DRAG_TURN) / ((now - this.#lastMove) / 1000);
      this.#turn.velocity = (this.#turn.velocity + speed) / 2;
    }
    this.#peak = Math.max(this.#peak, Math.abs(this.#turn.velocity));
    if (Math.abs(step) > 2) {
      const direction = Math.sign(step);
      if (this.#direction && direction !== this.#direction && Math.abs(this.#turn.velocity) > 150) {
        this.#changes.push(now);
      }
      this.#direction = direction;
      this.#changes = this.#changes.filter((time) => now - time < 1000);
    }
    this.#lastX = event.clientX;
    this.#lastMove = now;
    if (Math.abs(event.clientX - this.#drag.x) > 5) this.dragged = true;
    this.#turn.position = this.#drag.turn + (event.clientX - this.#drag.x) * DRAG_TURN;
    // Tilting gets heavier the further it goes.
    const tilt = -(event.clientY - this.#drag.y) * DRAG_TILT;
    this.#tilt.position = this.#drag.tilt + 32 * Math.tanh(tilt / 32);
    this.#wake();
  }

  #release(lifted = false): void {
    if (!this.#drag) return;
    this.#drag = null;
    const poked = lifted && !this.dragged && performance.now() - this.#pressedAt < 350;
    // In the carousel a click opens the game instead.
    if (poked && !this.#parts.padWidth && !reducedMotion()) {
      this.#turnTo(nearestTurn(this.#turn.position, this.#rest));
      void this.#surprise(shies);
      return;
    }
    if (performance.now() - this.#lastMove > 90) this.#turn.velocity = 0;
    this.#turn.velocity = clamp(this.#turn.velocity, -2600, 2600);

    let target = nearestTurn(this.#turn.position + this.#turn.velocity * 0.55, this.#rest);
    const angry = this.#changes.length >= 4;
    const dizzy = !angry && Math.abs(target - this.#grabbedAt) >= 1080 && this.#peak > 1000;
    if (angry || dizzy) {
      target = nearestTurn(this.#turn.position, this.#rest);
      this.#turn.velocity *= angry ? 0.3 : 0.5;
    }
    this.#turnTo(target);
    if ((angry || dizzy) && !reducedMotion()) void this.#surprise(angry ? stomps : falls);
  }

  async #surprise(play: (parts: BoxParts) => Promise<void>): Promise<void> {
    this.#busy = true;
    this.#lookTarget = { x: 0, y: 0 };
    try {
      await play(this.#parts);
    } finally {
      this.#busy = false;
    }
  }
}
