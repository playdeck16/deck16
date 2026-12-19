// SPDX-License-Identifier: GPL-3.0-only

// One piece in the showcase: a box with six scanned sides, a disc, or a
// sheet of print. All of them can be taken in the hand and turned.

import type { Piece, Side } from "../data/vault.ts";
import { css, h } from "../design/dom.ts";
import { drawn, farPicture } from "./far-picture.ts";

const SIDES: Record<Side, string> = {
  front: "front",
  back: "back",
  left: "edge left",
  right: "edge right",
  top: "lid top",
  bottom: "lid bottom",
};

/** How large it may become. */
export interface Space {
  width: number;
  height: number;
}

/** The pictures it needs, the one that stands for it first. */
export const picturesOf = (piece: Piece): string[] =>
  piece.kind === "box" ? Object.values(piece.sides) : [piece.picture];

const shape = (kind: string, width: number, height: number, depth: number, ...faces: HTMLElement[]) => {
  const box = h("div", { class: `box ${kind}`, "aria-hidden": "true" }, ...faces);
  css(box, { "--w": `${width}px`, "--h": `${height}px`, "--d": `${depth}px` });
  return box;
};

const face = (kind: string, picture?: HTMLCanvasElement) =>
  h("div", { class: `face ${kind}` }, picture ?? null, h("i", { class: "shade" }));

/** Fits a thing of these proportions into the space. */
function fit(width: number, height: number, space: Space): [number, number] {
  const scale = Math.min(space.width / width, space.height / height);
  return [Math.round(width * scale), Math.round(height * scale)];
}

/** Builds the piece once all its pictures are there. */
export async function buildPiece(piece: Piece, space: Space, again: boolean): Promise<HTMLElement> {
  if (piece.kind === "box") {
    const [width, height] = fit(piece.width, 1, space);
    const depth = Math.round(height * piece.depth);
    const sizes: Record<Side, [number, number]> = {
      front: [width, height],
      back: [width, height],
      left: [depth, height],
      right: [depth, height],
      top: [width, depth],
      bottom: [width, depth],
    };
    const faces = await Promise.all(
      (Object.keys(SIDES) as Side[]).map(async (side) =>
        face(SIDES[side], drawn(await farPicture(`${piece.sides[side]}/show`, again), ...sizes[side])),
      ),
    );
    return shape("scanned", width, height, depth, ...faces);
  }
  const picture = await farPicture(`${piece.picture}/show`, again);
  if (piece.kind === "disc") {
    const size = Math.round(Math.min(space.width, space.height));
    return shape("disc", size, size, 3, face("front", drawn(picture, size, size)), face("back mirror"));
  }
  const [width, height] = fit(picture.naturalWidth, picture.naturalHeight, space);
  return shape("sheet", width, height, 2, face("front", drawn(picture, width, height)), face("back paper"));
}
