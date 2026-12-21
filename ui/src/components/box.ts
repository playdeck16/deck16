// SPDX-License-Identifier: GPL-3.0-only

// A box with six sides. Works with every mix of scans, and without any.

import type { App } from "../app.ts";
import type { Edition, Game } from "../data/games.ts";
import { css, h } from "../design/dom.ts";

/** Cases are thin; their scans are the paper inlay under plastic. The case
 *  of a CD counts however thick: Europe's Dreamcast had a thick one. */
export const isCase = (edition: Edition): boolean => edition.jewel === true || edition.depth < 0.1;

/**
 * What stands where nobody has a scan: the logo of the game on plain green,
 * like the mods that came without a picture.
 */
export function logoPlate(app: App, logo: string | undefined, name: string): HTMLElement {
  const src = app.picture(logo);
  return h(
    "div",
    { class: "logo-plate", "aria-hidden": "true" },
    src ? h("img", { src, alt: "", draggable: "false" }) : h("span", {}, name),
  );
}

/** What shows around the paper: the rim of the case, and on the front of
 *  a CD case its hinge. Both come from box.css. */
const INLAY = "var(--around)";

/**
 * `room` is the height of a DVD case or a carton. A lower case stands on the
 * same ground: the space it leaves is above it.
 */
export function createBox(
  app: App,
  game: Game,
  room: number,
  edition = app.edition(game),
): HTMLElement {
  const height = Math.round(room * (edition.scale ?? 1));
  const thin = isCase(edition);
  const name = app.editionTitle(edition);

  const side = (kind: string, picture: string | null, ...children: HTMLElement[]) => {
    const face = h("div", { class: `face ${kind}${thin && picture ? " inlay" : ""}` }, ...children, h("i", { class: "shade" }));
    if (picture) {
      face.style.backgroundImage = `url("${picture}")${thin ? `,${INLAY}` : ""}`;
    }
    return face;
  };

  const picture = app.picture(edition.front);
  const front = picture
    ? side("front", picture)
    : side(
        "front plain",
        null,
        h("b", {}, game.name),
        h("span", {}, edition.year || game.look.year),
      );

  const backPicture = app.picture(edition.back);
  const back = backPicture
    ? side(`back${edition.backWhole ? " whole" : ""}`, backPicture)
    : side("back", null, logoPlate(app, edition.logo, name));

  const spine = app.picture(edition.spine);
  const edge = (kind: string) => {
    if (spine) return side(`edge ${kind}`, spine);
    const logo = app.picture(edition.logo);
    return side(
      `edge made ${kind}`,
      null,
      h(
        "div",
        { class: "edge-print" },
        logo ? h("img", { src: logo, alt: "", draggable: "false" }) : h("span", {}, name),
      ),
    );
  };

  const box = h(
    "div",
    {
      class: `box ${thin ? "case" : "carton"}${thin && edition.shell ? ` shell-${edition.shell}` : ""}${edition.jewel ? " jewel" : ""}`,
      "aria-hidden": "true",
    },
    front,
    back,
    edge("left"),
    // A case opens on the right: bare plastic, with a notch for the thumb.
    thin ? side("edge right plastic", null) : edge("right"),
    side(`lid top${thin ? " plastic" : ""}`, null),
    side(`lid bottom${thin ? " plastic" : ""}`, null),
  );
  css(box, {
    "--w": `${Math.round(height * edition.width)}px`,
    "--h": `${height}px`,
    "--d": `${Math.round(height * edition.depth)}px`,
    "--box-colour": edition.colour,
    "margin-top": `${room - height}px`,
  });
  return box;
}
