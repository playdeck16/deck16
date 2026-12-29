// SPDX-License-Identifier: GPL-3.0-only

// Keeps the pictures of the platforms drawn and ready. A new <img> has to be
// fetched and unpacked each time, so a platform came later than its box; a
// copy of a canvas is there at once.

import type { App } from "../app.ts";
import { drawKept, h } from "../design/dom.ts";

/** Longer than this nobody waits for the window. */
const PATIENCE = 1500;

/** Each as it was drawn, and what it was drawn from. */
const pads = new Map<string, { drawn: HTMLCanvasElement; image: HTMLImageElement }>();
/** Held, so that the browser does not throw away what it has unpacked. */
const held: HTMLImageElement[] = [];

/** `first`: the same picture, already drawn. It may be gone when the copy has
 *  to be drawn again, so from then on it is made from the image. */
function copy(image: HTMLImageElement, first: HTMLImageElement | HTMLCanvasElement = image) {
  const canvas = h("canvas", { class: "pad-picture" });
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  let source = first;
  drawKept(canvas, () => {
    canvas.getContext("2d")?.drawImage(source, 0, 0);
    source = image;
  });
  return canvas;
}

async function load(address: string, readable: boolean): Promise<HTMLImageElement> {
  const image = new Image();
  // The turning platform is made from the pixels.
  if (readable) image.crossOrigin = "anonymous";
  image.src = address;
  await image.decode();
  return image;
}

/** Answers when every platform is ready. The boxes follow in the background. */
export async function preparePictures(app: App): Promise<void> {
  const { games } = app;
  const names = new Set(games.flatMap(({ look }) => look.pad.picture ?? []));
  const loading = [...names].map(async (name) => {
    const address = app.picture(name);
    if (!address) return;
    const image = await load(address, true);
    pads.set(name, { drawn: copy(image), image });
  });
  const patience = new Promise((done) => setTimeout(done, PATIENCE));
  await Promise.race([Promise.allSettled([...loading, ...fonts(), ...fronts(app)]), patience]);
  void holdBoxes(app);
}

/** The letters of the start screen: with them it finds its measures once. */
const fonts = (): Promise<unknown>[] =>
  [400, 500, 600]
    .flatMap((weight) => [`${weight} 14px Inter`, `${weight + 100} 14px "Chakra Petch"`])
    .map((font) => document.fonts.load(font));

/** The boxes that are seen first, so that none appears empty. */
const fronts = (app: App): Promise<unknown>[] => {
  const first = app.titles.indexOf(app.title);
  return app.titles
    .slice(Math.max(0, first - 2), first + 4)
    .flatMap(({ versions: [game] }) => [app.edition(game).front, game.look.logo])
    .map((name) => app.picture(name))
    .filter((address) => address !== null)
    .map((address) => load(address, false).then((image) => held.push(image)));
};

async function holdBoxes(app: App): Promise<void> {
  for (const game of app.games) {
    const { front, back, spine } = app.edition(game);
    for (const name of [front, back, spine, game.look.logo]) {
      const address = app.picture(name);
      if (address) await load(address, false).then((image) => held.push(image), () => {});
    }
  }
}

/** The drawn platform with this name, to be read but not shown. */
export const padSource = (name: string): HTMLCanvasElement | undefined => pads.get(name)?.drawn;

/** A platform to show, at once if it is ready. */
export function padPicture(app: App, name: string | undefined): HTMLElement | null {
  const known = name === undefined ? undefined : pads.get(name);
  if (known) return copy(known.image, known.drawn);
  const address = app.picture(name);
  return address ? h("img", { class: "pad-picture", src: address, alt: "", draggable: "false" }) : null;
}
