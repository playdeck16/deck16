// SPDX-License-Identifier: GPL-3.0-only

// One piece in the showcase: a case, a box with six scanned sides, a disc,
// or a sheet of print. All of them can be taken in the hand and turned.

import type { App } from "../app.ts";
import type { Piece, Side } from "../data/vault.ts";
import { css, h } from "../design/dom.ts";
import { createBox } from "./box.ts";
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
export function picturesOf(piece: Piece): string[] {
  if (piece.kind === "box") return Object.values(piece.sides);
  if (piece.kind !== "case") return [piece.picture];
  const { front, back, spine } = piece.edition;
  return [front, back, spine].flatMap((side) => (side ? [side.slice("vault/".length, -"_show.webp".length)] : []));
}

/** What was cut out of larger scans cannot be fetched: it is with the app
 *  or not there at all. */
export const isHere = (app: App, piece: Piece): boolean =>
  piece.kind !== "case" || app.picture(piece.edition.front) !== null;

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

/**
 * Builds the piece once all its pictures are there. `small`: for a card,
 * from the small pictures.
 */
export async function buildPiece(
  app: App, piece: Piece, space: Space, again = false, small = false,
): Promise<HTMLElement> {
  const size = small && piece.kind !== "box" ? "small" : "show";
  if (piece.kind === "case") {
    const { edition } = piece;
    const [, height] = fit(edition.width, 1, space);
    const of = (side: string | undefined) => (small ? side?.replace("_show.", "_small.") : side);
    const [front, back, spine] = [of(edition.front), of(edition.back), of(edition.spine)];
    // All at once: a side that comes later would show the bare plastic.
    await Promise.all(picturesOf(piece).map((name) => farPicture(`${name}/${size}`, again)));
    return createBox(app, app.game, height, {
      ...edition, ...(front && { front }), ...(back && { back }), ...(spine && { spine }),
    });
  }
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
  const picture = await farPicture(`${piece.picture}/${size}`, again);
  if (piece.kind === "disc") {
    const across = Math.round(Math.min(space.width, space.height));
    return shape("disc", across, across, 3, face("front", drawn(picture, across, across)), face("back mirror"));
  }
  const [width, height] = fit(picture.naturalWidth, picture.naturalHeight, space);
  return shape("sheet", width, height, 2, face("front", drawn(picture, width, height)), face("back paper"));
}
