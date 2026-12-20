// SPDX-License-Identifier: GPL-3.0-only

// What Deck16 is doing in the background, in one sign in the corner of the
// window: which game is being installed, the how-manieth of how many it is
// and how far the whole line is. It is there on every page, so nobody has
// to go and look. A click opens the overview: every game of the line with
// its own state, and a way to stop each one.

import type { App } from "../app.ts";
import { button } from "./controls.ts";
import { openWorkDialog } from "./dialog.ts";
import { askKey } from "./key.ts";
import { showSetup } from "../core/commands.ts";
import { canMoveUp, lineOf } from "../core/queue.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import { STEPS } from "../views/install.ts";

/** The corner all such signs share, one above the other. */
export function chipCorner(): HTMLElement {
  const there = document.querySelector<HTMLElement>(".work-chips");
  if (there) return there;
  const corner = h("div", { class: "work-chips" });
  document.body.append(corner);
  return corner;
}

interface Row {
  element: HTMLElement;
  update: () => void;
}

/** One game of the line: its name, what happens to it, and a way to stop it. */
function row(app: App, game: string): Row {
  const state = h("span", {});
  const fill = h("div", {});
  const bar = h(
    "div",
    { class: "install-bar", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100" },
    fill,
  );
  const stop = button({
    label: app.text("install.cancel"),
    small: true,
    tip: app.text("install.cancelTip"),
    onClick: () => app.cancelInstall(game),
  });
  const next = button({
    label: app.text("activity.next"),
    small: true,
    tip: app.text("activity.nextTip"),
    onClick: () => app.installNextUp(game),
  });
  const again = button({ label: app.text("activity.again"), small: true, onClick: () => app.installAgain(game) });
  const setup = button({ label: app.text("setup.show"), small: true, onClick: () => void showSetup(game) });
  const key = button({ label: app.text("key.enter"), small: true, onClick: () => void askKey(app, game) });
  const mark = h("i", { class: "activity-mark", "aria-hidden": "true" });
  const element = h(
    "li",
    { class: "activity-row" },
    mark,
    h("div", { class: "activity-text" }, h("b", {}, app.fullNameOf(game)), state, bar),
    h("div", { class: "activity-ways" }, setup, key, next, again, stop),
  );
  const update = () => {
    const { installing, finished, interrupted } = app.state;
    const now = installing[game];
    const cut = interrupted.includes(game);
    const end = finished.find((one) => one.game === game);
    const keyless = end?.ok === true && app.state.installed[game]?.needs_key === true;
    element.classList.toggle("done", end?.ok === true && !end.setup);
    setup.hidden = !end?.setup;
    key.hidden = !keyless;
    element.classList.toggle("failed", end?.ok === false);
    element.classList.toggle("waiting", now?.waiting === true);
    mark.replaceChildren(...(end ? [icon(end.setup ? "right" : end.ok ? "ok" : "close", 14)] : []));
    bar.hidden = !now || now.waiting === true;
    next.hidden = !canMoveUp(installing, game);
    again.hidden = now !== undefined || !(cut || end?.ok === false);
    stop.hidden = !now || now.stopping === true || now.step === "finish";
    if (end) {
      state.textContent = !end.ok
        ? end.text
        : app.text(end.setup ? "setup.waits" : keyless ? "key.missing" : "activity.done");
    } else if (!now) {
      state.textContent = cut ? app.text("activity.cut") : "";
    } else if (now.waiting) {
      state.textContent = app.text("install.waiting");
    } else {
      const { step, done = 0, total = 0, overall = 0 } = now;
      const percent = Math.floor(overall / 10);
      const what = app.text(now.stopping ? "install.stopping" : step ? STEPS[step] : "install.running");
      const { i18n } = app.state;
      const amount = step?.startsWith("load-") && total > 0
        ? app.text("install.amount", { done: i18n.size(done), total: i18n.size(total) })
        : `${percent} %`;
      state.textContent = `${what} · ${amount}`;
      fill.style.transform = `scaleX(${overall / 1000})`;
      bar.setAttribute("aria-valuenow", String(percent));
    }
  };
  update();
  return { element, update };
}

/** Puts the sign into the window and keeps it up to date from then on. */
export function showActivity(app: App): void {
  const sign = h("span", {});
  const spin = h("i", { class: "work-spin" });
  const chip = h(
    "button",
    { type: "button", class: "work-chip", hidden: true, on: { click: () => open() } },
    spin,
    sign,
  );
  chipCorner().append(chip);

  /** The overview while it is open. */
  let shown: { redraw: () => void; close: () => void } | null = null;

  const games = () => {
    const { installing, finished, interrupted } = app.state;
    return [...finished.map((one) => one.game), ...Object.keys(installing), ...interrupted];
  };

  const drawChip = () => {
    const { installing, finished, interrupted } = app.state;
    const busy = Object.keys(installing).length > 0;
    const failed = finished.filter((one) => !one.ok).length;
    const cut = interrupted.length;
    const setup = finished.find((one) => one.setup);
    chip.hidden = !busy && failed === 0 && cut === 0 && !setup;
    chip.classList.toggle("problem", !busy && failed > 0);
    spin.hidden = !busy;
    // It goes on only once the user has been there.
    if (setup) {
      sign.textContent = app.text("setup.waitsFor", { game: app.fullNameOf(setup.game) });
      return;
    }
    if (!busy && failed === 0) {
      sign.textContent = cut === 1
        ? app.text("activity.cutOne", { game: app.fullNameOf(interrupted[0]!) })
        : app.text("activity.cutMany", { count: cut });
      return;
    }
    if (!busy) {
      sign.textContent = app.text("activity.failed", { count: failed, all: finished.length });
      return;
    }
    const line = lineOf(installing, finished.length);
    const percent = Math.floor(line.overall / 10);
    if (!line.game) {
      sign.textContent = `${app.text("install.waiting")} · ${percent} %`;
    } else if (line.count === 1) {
      sign.textContent = app.text("activity.one", { game: app.fullNameOf(line.game), percent });
    } else {
      sign.textContent = app.text("activity.many", {
        game: app.fullNameOf(line.game), place: line.place, count: line.count, percent,
      });
    }
  };

  const open = () => {
    if (shown) return;
    const list = h("ul", { class: "activity-list" });
    const lead = h("p", { class: "lead" });
    let rows = new Map<string, Row>();
    const redraw = () => {
      const now = games();
      const same = now.length === rows.size && now.every((game) => rows.has(game));
      if (!same) {
        // The ones that are still there keep their line, and their button
        // stays under the pointer.
        rows = new Map(now.map((game) => [game, rows.get(game) ?? row(app, game)]));
      }
      const order = now.map((game) => rows.get(game)!.element);
      if (order.some((element, place) => list.children[place] !== element) || list.children.length !== order.length) {
        list.replaceChildren(...order);
      }
      rows.forEach(({ update }) => update());
      const busy = Object.keys(app.state.installing).length > 0;
      lead.textContent = app.text(
        now.length === 0
          ? "activity.nothing"
          : busy
            ? "activity.lead"
            : app.state.interrupted.length > 0 ? "activity.cutLead" : "activity.over",
      );
    };
    const dialog = openWorkDialog(
      app,
      app.text("activity.title"),
      {
        closed: () => {
          shown = null;
          // What went wrong has been read now.
          if (Object.keys(app.state.installing).length === 0) app.forgetFinished();
        },
      },
      lead,
      list,
      h("div", { class: "find-buttons" }, button({ label: app.text("common.close"), onClick: () => dialog.close() })),
    );
    shown = { redraw, close: dialog.close };
    redraw();
  };

  app.store.subscribe((_, changed) => {
    if (!changed.has("installing") && !changed.has("finished") && !changed.has("interrupted") &&
      !changed.has("installed") && !changed.has("i18n")) return;
    drawChip();
    shown?.redraw();
  });
  drawChip();
}
