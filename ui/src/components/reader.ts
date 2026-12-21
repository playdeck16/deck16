// SPDX-License-Identifier: GPL-3.0-only

// A manual to leaf through. It is built from sheets of paper as it was in
// the box: each has a front and a back and turns over as a whole.

import type { App } from "../app.ts";
import { artAddress } from "../core/bridge.ts";
import { type Book, type Paper, ROOMS } from "../data/vault.ts";
import { css, h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { clamp } from "../motion/physics.ts";
import { logoPlate } from "./box.ts";
import { button } from "./controls.ts";
import { farPicture } from "./far-picture.ts";
import { openStage } from "./stage.ts";

/** So many sheets before and after are fetched ahead. */
const AHEAD = 2;
/** How long a kept page may take before the small one is asked for. */
const ROUGH_AFTER = 250;
const NEARER = 1.9;

const pageName = (book: Book, paper: NonNullable<Paper>) => `${paper.of ?? book.id}/${paper.page}`;

/** Books cut out of larger scans are only there with the app. */
export const hasBook = (app: App, book: Book): boolean =>
  !book.own || app.picture(`vault/${book.id}_0.webp`) !== null;

/** The game a book belongs to. */
const titleOf = (app: App, book?: Book) =>
  (book && app.titles.find(({ id }) => ROOMS[id]?.books.includes(book))) ?? app.title;

/** The picture of the cover of a book, if there is one. */
export const coverName = (book: Book): string | null => (book.papers[0] ? pageName(book, book.papers[0]) : null);

/** The front of the box of the game a book belongs to. */
export function frontOf(app: App, book?: Book): string | null {
  for (const game of titleOf(app, book).versions) {
    for (const { front } of [app.edition(game), ...game.look.editions]) {
      const address = app.picture(front);
      if (address) return address;
    }
  }
  return null;
}

/** The cover of a book that came without one, made from the box of its game. */
export function plainCover(app: App, book: Book): HTMLElement {
  const src = frontOf(app, book);
  return h(
    "div",
    { class: "plain-cover" },
    src ? h("img", { src, alt: "", draggable: "false" }) : h("b", {}, book.name),
    h("div", {}, h("strong", {}, app.text("vault.manual")), h("span", {}, app.text("vault.noCover"))),
  );
}

export function openBook(app: App, book: Book): void {
  const { papers } = book;
  const sheets = Math.ceil(papers.length / 2);
  let turned = 0;
  let near = false;

  // --------------------------------------------------------------- paper

  const fetched = new Set<number>();
  const fill = async (side: HTMLElement, paper: NonNullable<Paper>, again = false) => {
    side.classList.add("coming");
    side.classList.remove("missing");
    const name = pageName(book, paper);
    let there = false;
    // A page that is not kept yet shows small first: the archive makes a
    // small one in about half the time of a large one, which can take ten
    // seconds and more.
    const rough = setTimeout(() => {
      farPicture(`${name}/small`).then(
        ({ src }) => {
          if (there) return;
          side.style.backgroundImage = `url("${src}")`;
          side.classList.add(paper.part);
          side.classList.remove("coming");
        },
        () => {},
      );
    }, ROUGH_AFTER);
    try {
      const { src } = await farPicture(name, again);
      there = true;
      side.style.backgroundImage = `url("${src}")`;
      side.classList.add(paper.part);
    } catch {
      side.style.backgroundImage = "";
      side.classList.add("missing");
      const ask = button({
        label: app.text("activity.again"),
        small: true,
        onClick: () => {
          side.replaceChildren();
          void fill(side, paper, true);
        },
      });
      ask.addEventListener("click", (event) => event.stopPropagation());
      side.replaceChildren(h("p", {}, app.text("vault.missing")), ask);
    } finally {
      there = true;
      clearTimeout(rough);
      side.classList.remove("coming");
    }
  };

  const [game] = titleOf(app, book).versions;
  const side = (index: number, kind: string) => {
    const paper = papers[index] ?? null;
    const cover = index === 0 && !paper;
    return h("div", { class: `paper ${kind}${paper ? "" : " blank"}${cover ? " made-cover" : ""}` }, 
      cover ? plainCover(app, book) : !paper && logoPlate(app, game.look.logo, game.name));
  };
  const leaves = Array.from({ length: sheets }, (_, i) =>
    h("div", { class: "leaf" }, side(i * 2, "recto"), side(i * 2 + 1, "verso")),
  );
  const fetchNear = () => {
    // What is open now first, then what comes next, then what was before.
    const order = [turned, turned - 1];
    for (let i = 1; i <= AHEAD; i += 1) order.push(turned + i, turned - 1 - i);
    for (const i of order) {
      const leaf = leaves[i];
      if (!leaf || fetched.has(i)) continue;
      fetched.add(i);
      [0, 1].forEach((half) => {
        const paper = papers[i * 2 + half];
        if (paper) void fill(leaf.children[half] as HTMLElement, paper);
      });
    }
  };

  // ------------------------------------------------------------- turning

  const volume = h("div", { class: "volume" }, ...leaves);
  const table = h("div", { class: "table" }, volume);
  const where = h("output", { class: "where" });
  const slider = h("input", {
    type: "range",
    min: 0,
    max: sheets,
    value: 0,
    "aria-label": app.text("vault.books"),
    on: { input: () => go(Number(slider.value)) },
  });
  const arrow = (direction: -1 | 1) =>
    h(
      "button",
      {
        type: "button",
        class: `turn ${direction < 0 ? "left" : "right"}`,
        "aria-label": app.text(direction < 0 ? "vault.previousPage" : "vault.nextPage"),
        on: { click: () => go(turned + direction) },
      },
      icon(direction < 0 ? "before" : "after", 28),
    );
  const [previous, next] = [arrow(-1), arrow(1)];

  const go = (to: number) => {
    const target = clamp(to, 0, sheets);
    const from = turned;
    turned = target;
    leaves.forEach((leaf, i) => {
      const over = i < target;
      const moves = over !== i < from;
      leaf.classList.toggle("over", over);
      // On the right the first sheet is on top, on the left the last one.
      // Those in the air are above both piles, the one that lands on top
      // last of all.
      const pile = over ? i + 1 : sheets - i;
      css(leaf, {
        "z-index": String(moves ? sheets + pile : pile),
        // Many at once fan out a little.
        "--late": `${moves ? Math.min(Math.abs(i - (target > from ? from : from - 1)), 8) * 45 : 0}ms`,
      });
      leaf.inert = i !== target && i !== target - 1;
    });
    // Closed, it lies in the middle; open, its back does.
    volume.classList.toggle("shut", target === 0);
    volume.classList.toggle("done", target === sheets);
    slider.value = String(target);
    previous.disabled = target === 0;
    next.disabled = target === sheets;
    const left = target * 2;
    const shown = target === 0 ? "1" : target === sheets ? String(papers.length) : `${left}–${left + 1}`;
    where.value = app.text("vault.page", { page: shown, count: String(papers.length) });
    fetchNear();
  };
  volume.addEventListener("click", (event) => {
    const box = volume.getBoundingClientRect();
    go(turned + (event.clientX < box.left + box.width / 2 && turned > 0 ? -1 : 1));
  });

  // ------------------------------------------------------------- reading

  const zoom = button({ label: app.text("vault.zoom"), icon: "search", small: true, onClick: () => bring(!near) });
  const bring = (nearer: boolean) => {
    near = nearer;
    table.classList.toggle("near", near);
    css(table, { "--near": near ? String(NEARER) : "1", "--over-x": "0px", "--over-y": "0px" });
    zoom.querySelector("span")!.textContent = app.text(near ? "vault.unzoom" : "vault.zoom");
  };
  // Large, it is wherever the pointer is: no scrolling about.
  table.addEventListener("pointermove", (event) => {
    if (!near) return;
    const { width, height, left, top } = table.getBoundingClientRect();
    const share = (at: number, size: number) => clamp((at / size - 0.5) * 1.25, -0.5, 0.5);
    const spare = (size: number, room: number) => Math.max(0, size * NEARER - room + 60);
    css(table, {
      "--over-x": `${(-share(event.clientX - left, width) * spare(volume.offsetWidth, width)).toFixed(0)}px`,
      "--over-y": `${(-share(event.clientY - top, height) * spare(volume.offsetHeight, height)).toFixed(0)}px`,
    });
  });

  const size = () => {
    // Its own room is known only once it is in the window.
    const { clientWidth, clientHeight } = table;
    const height = Math.min(clientHeight - 24, (clientWidth - 150) / 2 / book.ratio);
    css(volume, { "--page-h": `${Math.round(height)}px`, "--page-w": `${Math.round(height * book.ratio)}px` });
  };
  const listeners = new AbortController();
  const on = { signal: listeners.signal };
  addEventListener("resize", size, on);

  const stage = openStage(
    app,
    `${book.name} · ${app.text(book.about)}`,
    "reader",
    [zoom],
    h("div", { class: "desk" }, table, previous, next, h("footer", {}, slider, where)),
    () => listeners.abort(),
  );
  stage.element.addEventListener("keydown", (event) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, PageUp: -1, PageDown: 1 }[event.key];
    const to = event.key === "Home" ? 0 : event.key === "End" ? sheets : step && turned + step;
    if (to === undefined || (event.target === slider && event.key.startsWith("Arrow"))) return;
    event.preventDefault();
    go(to);
  });
  size();
  go(0);
}

/** The small picture of a book that stands on the shelf. */
export function bookCover(app: App, book: Book): HTMLElement {
  const [cover] = book.papers;
  const front = h("div", { class: `paper recto${cover ? " coming" : " blank made-cover"}` }, !cover && plainCover(app, book));
  if (cover) {
    farPicture(pageName(book, cover)).then(
      () => {
        front.style.backgroundImage = `url("${artAddress(`vault/${pageName(book, cover)}`)}")`;
        front.classList.add(cover.part);
        front.classList.remove("coming");
      },
      () => {
        front.classList.replace("coming", "blank");
        front.append(plainCover(app, book));
      },
    );
  }
  return front;
}
