// SPDX-License-Identifier: GPL-3.0-only

// Three small surprises: a box that is shaken to and fro stomps its foot, one
// that is spun twice around gets dizzy, falls over and hops back up, and one
// that is poked shies away.

import type { BoxParts } from "./box-motion.ts";

const finished = (animation: Animation): Promise<void> =>
  animation.finished.then(
    () => undefined,
    () => undefined,
  );

export async function stomps({ body, box, pad }: BoxParts): Promise<void> {
  const pose = (x: number, y: number, turn: number, height: number, offset: number): Keyframe => ({
    transform: `translate(${x}px,${y}px) rotateZ(${turn}deg) scaleY(${height})`,
    offset,
  });
  const shaking = Array.from({ length: 9 }, (_, i) => {
    const swing = (i % 2 ? 5 : -5) * Math.sin((Math.PI * (i + 1)) / 10);
    return pose(swing, 0, swing, 1, 0.04 + i * 0.055);
  });
  body.style.transformOrigin = "50% 100%";
  box.classList.add("angry");
  box.animate(
    [{ "--anger": 0 }, { "--anger": 0.26, offset: 0.18 }, { "--anger": 0.3, offset: 0.6 }, { "--anger": 0 }],
    { duration: 2400, easing: "ease-in-out" },
  );
  pad?.animate(
    [
      { transform: "none" },
      { transform: "none", offset: 0.79 },
      { transform: "translateY(2px)", offset: 0.83 },
      { transform: "none", offset: 0.9 },
      { transform: "none" },
    ],
    { duration: 1500, delay: 120 },
  );
  const stomp = body.animate(
    [
      pose(0, 0, 0, 1, 0),
      ...shaking,
      pose(0, 0, 0, 1, 0.56),
      pose(0, 2, 0, 0.95, 0.62),
      pose(0, -16, 0, 1.03, 0.72),
      pose(0, 0, 0, 1, 0.8),
      pose(0, 1.5, 0, 0.94, 0.85),
      pose(0, 0, 0, 1, 1),
    ],
    { duration: 1500, easing: "ease-in-out", delay: 120 },
  );
  setTimeout(() => box.classList.remove("angry"), 2450);
  await finished(stomp);
}

/** Backs out of the light, looks away ashamed, peeks and comes back. */
export async function shies({ body, box, scene }: BoxParts): Promise<void> {
  const width = parseFloat(getComputedStyle(box).getPropertyValue("--w")) || 250;
  const pose = (
    offset: number, back: number, turn: number, lean: number, easing = "ease-in-out",
  ): Keyframe => ({
    offset,
    easing,
    transform:
      `translate3d(${(-0.62 * width * back).toFixed(1)}px,0,${(-3.4 * width * back).toFixed(1)}px)` +
      ` rotateY(${turn}deg) rotateX(${lean}deg)`,
  });
  const duration = 3000;
  // Behind the platform now, so its light passes in front.
  const behind = setTimeout(() => scene?.classList.add("fallen"), duration * 0.09);
  const before = setTimeout(() => scene?.classList.remove("fallen"), duration * 0.84);
  await finished(
    body.animate(
      [
        pose(0, 0, 0, 0, "cubic-bezier(.2,.8,.3,1)"),
        pose(0.2, 1, -34, -9),
        pose(0.38, 1.05, -38, -11),
        // A look whether the coast is clear.
        pose(0.48, 1.02, -8, -3),
        pose(0.58, 1.02, -8, -3),
        pose(0.88, 0, 4, 0),
        pose(0.95, 0, -1.5, 0),
        pose(1, 0, 0, 0),
      ],
      { duration },
    ),
  );
  clearTimeout(behind);
  clearTimeout(before);
  scene?.classList.remove("fallen");
}

export async function falls({ body, box, pad, padWidth, scene }: BoxParts): Promise<void> {
  const style = getComputedStyle(box);
  const size = (name: string) => parseFloat(style.getPropertyValue(name)) || 30;
  const [width, height, depth] = [size("--w"), size("--h"), size("--d")];
  const boxRect = box.getBoundingClientRect();
  const padRect = pad?.getBoundingClientRect();
  const back = padWidth ? padWidth * 0.56 : width * 0.55;

  let drop = height * 0.3;
  if (padRect) {
    drop = Math.max(20, padRect.top + padRect.height * 0.3 - boxRect.bottom);
    // With its own vanishing point (1700px away, at 45% of the height) the
    // box would float up as it falls back, so it has to drop further.
    const grip = padWidth ? null : body.closest(".float")?.getBoundingClientRect();
    if (grip) {
      const horizon = grip.top + grip.height * 0.45;
      const floor = padRect.top + padRect.height * 0.34 - horizon;
      drop = Math.max(20, (floor * (1700 + back)) / 1700 - (boxRect.bottom - horizon));
    }
  }

  const pose = (
    offset: number, y: number, z: number, lean: number, sway = 0, tall = 1, easing = "ease-in-out",
  ): Keyframe => ({
    offset,
    easing,
    transform: `translateY(${y.toFixed(1)}px) translateZ(${(-z).toFixed(1)}px) rotateX(${lean}deg) rotateZ(${sway}deg) scaleY(${tall})`,
  });
  // Tips over its back edge, so that nothing sinks into the floor.
  body.style.transformOrigin = `50% 100% ${(-depth / 2).toFixed(1)}px`;
  body.classList.add("falling");
  const duration = 3400;
  const under = setTimeout(() => scene?.classList.add("fallen"), duration * 0.15);
  const over = setTimeout(() => scene?.classList.remove("fallen"), duration * 0.62);
  pad?.animate(
    [
      { transform: "none" },
      { transform: "none", offset: 0.75 },
      { transform: "translateY(3px)", offset: 0.77 },
      { transform: "none", offset: 0.82 },
      { transform: "none" },
    ],
    { duration },
  );
  await finished(
    body.animate(
      [
        pose(0, 0, 0, 0),
        pose(0.08, 0, 0, -7),
        pose(0.16, 0, 0, 4, 0, 1, "cubic-bezier(.5,0,1,.5)"),
        pose(0.34, drop, back, 90),
        pose(0.38, drop - 8, back, 84),
        pose(0.42, drop, back, 90),
        pose(0.46, drop, back, 88.6),
        pose(0.5, drop, back, 90.6),
        pose(0.54, drop, back, 89.2),
        pose(0.58, drop, back, 90, 0, 1, "cubic-bezier(.2,.8,.3,1)"),
        pose(0.7, -height * 0.26, 0, -6),
        pose(0.77, 2, 0, 0, 0, 0.95),
        pose(0.81, 0, 0, 0),
        pose(0.84, 0, 0, 0, -4),
        pose(0.87, 0, 0, 0, 4),
        pose(0.9, 0, 0, 0, -3),
        pose(0.93, 0, 0, 0, 2.5),
        pose(0.96, 0, 0, 0, -1),
        pose(1, 0, 0, 0),
      ],
      { duration },
    ),
  );
  clearTimeout(under);
  clearTimeout(over);
  scene?.classList.remove("fallen");
  body.classList.remove("falling");
  body.style.transformOrigin = "50% 100%";
}
