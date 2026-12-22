// SPDX-License-Identifier: GPL-3.0-only

// A real disc in the drive. As long as there is none, or none with a game
// that can be brought here, nothing of this is ever seen. Otherwise a small
// sign in the corner offers to install the game. Deck16 reads the disc, asks
// for the next one if there are more, and goes on by itself once it is in.

import type { App } from "../app.ts";
import { chipCorner } from "./activity.ts";
import { button } from "./controls.ts";
import { openWorkDialog } from "./dialog.ts";
import { toast } from "./toast.ts";
import * as commands from "../core/commands.ts";
import type { Brought, InsertedDisc } from "../core/types.ts";
import { h } from "../design/dom.ts";
import { icon } from "../design/icons.ts";
import type { TextKey } from "../i18n/index.ts";

/** Told when the discs change while a game is being read. */
let working: (() => void) | null = null;
let sign: HTMLElement | null = null;
/** The disc the user does not want to hear of, until another one is in. */
let unwanted = "";

const keyOf = ({ game, number }: InsertedDisc) => `${game} ${number ?? ""}`;

/** Looks what is in the drive now, and offers it. */
export function lookAtDisc(app: App): void {
  if (working) {
    working();
    return;
  }
  commands.insertedDisc().then(
    (disc) => {
      sign?.remove();
      sign = null;
      if (!disc) unwanted = "";
      if (!disc || working || keyOf(disc) === unwanted) return;
      sign = offer(app, disc);
      chipCorner().append(sign);
    },
    () => undefined,
  );
}

function offer(app: App, disc: InsertedDisc): HTMLElement {
  const game = app.fullNameOf(disc.game);
  const away = () => {
    stop();
    element.remove();
    if (sign === element) sign = null;
  };
  const element = h(
    "div",
    { class: "work-chip disc-chip", role: "status" },
    icon("disc", 20),
    h("span", {}, disc.number
      ? app.text("cd.foundNumber", { game, number: disc.number })
      : app.text("cd.found", { game })),
    button({
      label: app.text("cd.install"),
      small: true,
      kind: "primary",
      onClick: () => {
        away();
        install(app, disc);
      },
    }),
    h(
      "button",
      {
        type: "button",
        class: "disc-away",
        "aria-label": app.text("common.close"),
        on: { click: () => (away(), (unwanted = keyOf(disc))) },
      },
      icon("close", 16),
    ),
  );
  // Installed another way in the meantime, there is nothing to offer.
  const stop = app.store.subscribe(({ installing, installed }) => {
    if (installing[disc.game] || installed[disc.game]) away();
  });
  return element;
}

/** Reads all discs of a game and hands it on to be set up. */
function install(app: App, disc: InsertedDisc): void {
  const { game } = disc;
  const name = app.fullNameOf(game);
  let state: "asking" | "reading" | "waiting" | "over" = "asking";
  const percent = (overall: number) => Math.min(100, Math.floor(overall / 10));

  // The sign in the corner while the window is set aside.
  const said = h("span", {});
  const spin = h("i", { class: "work-spin" });
  const chip = h(
    "button",
    { type: "button", class: "work-chip", hidden: true, on: { click: () => back() } },
    spin,
    said,
  );
  const back = () => {
    chip.hidden = true;
    dialog.show();
  };

  const fill = h("div", {});
  const bar = h(
    "div",
    { class: "install-bar", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100", hidden: true },
    fill,
  );
  const move = (overall: number) => {
    fill.style.transform = `scaleX(${overall / 1000})`;
    bar.setAttribute("aria-valuenow", String(percent(overall)));
    where.textContent = `${percent(overall)} %`;
    said.textContent = app.text("cd.chip", { percent: percent(overall) });
  };
  const where = h("p", { class: "find-progress", hidden: true });
  const lead = h("p", { class: "lead", role: "status" }, app.text(disc.way === "catalog" ? "cd.leadCatalog" : "cd.lead", { game: name }));
  const problem = h("p", { class: "note problem", role: "alert", hidden: true });
  // Where Deck16 does the work of a setup, nothing else shows the terms.
  const terms = h(
    "p",
    { class: "note" },
    `${app.text("finds.terms")} `,
    h(
      "button",
      { type: "button", class: "link", on: { click: () => void app.openLink("epic-terms") } },
      app.text("install.termsLink"),
    ),
  );
  terms.hidden = disc.way === "image";
  const note = h("p", { class: "note", hidden: true }, app.text("cd.goesOn"));
  const go = button({
    label: app.text("cd.read"),
    kind: "primary",
    icon: "download",
    onClick: () => (state === "waiting" ? void finish() : void read()),
  });
  const label = (key: TextKey) => (go.querySelector("span")!.textContent = app.text(key));
  const cancel = () => {
    const begun = state !== "asking";
    dialog.close();
    if (begun) toast(app.text("cd.cancelled"));
  };

  const end = (brought: Brought) => {
    state = "over";
    dialog.close();
    app.took(brought).catch((thrown) => toast(app.errorText(thrown)));
  };

  const failed = (thrown: unknown) => {
    state = "asking";
    back();
    bar.hidden = where.hidden = note.hidden = true;
    problem.hidden = false;
    problem.textContent = app.errorText(thrown);
    label("activity.again");
    go.hidden = false;
  };

  const read = async (number = disc.number) => {
    if (state === "reading" || state === "over") return;
    state = "reading";
    problem.hidden = terms.hidden = go.hidden = true;
    bar.hidden = where.hidden = note.hidden = spin.hidden = false;
    lead.textContent = number
      ? app.text("cd.readingNumber", { game: name, number })
      : app.text("cd.reading", { game: name });
    move(0);
    try {
      const { brought, next } = await commands.readDisc(game, ({ overall = 0 }) => move(overall));
      if (isOver()) return;
      if (brought) end(brought);
      else wait(next);
    } catch (thrown) {
      if (!isOver()) failed(thrown);
    }
  };

  /** The next disc is the user's to put in. */
  const wait = (next?: number) => {
    state = "waiting";
    back();
    bar.hidden = where.hidden = note.hidden = spin.hidden = true;
    lead.textContent = next
      ? app.text("cd.next", { game: name, number: next })
      : app.text("cd.perhaps", { game: name });
    said.textContent = lead.textContent;
    label("cd.all");
    go.hidden = next !== undefined;
    // It may be in a second drive already.
    look();
  };

  const look = () => {
    if (state !== "waiting") return;
    commands.insertedDisc().then(
      (found) => {
        if (state === "waiting" && found?.game === game) void read(found.number);
      },
      () => undefined,
    );
  };

  const finish = async () => {
    try {
      end(await commands.finishDiscs(game));
    } catch (thrown) {
      failed(thrown);
    }
  };
  const isOver = () => state === "over";

  const dialog = openWorkDialog(
    app,
    app.text("cd.title"),
    {
      // Out of the way, not out of the world.
      leave: () => {
        if (state === "asking") return true;
        chip.hidden = false;
        dialog.hide();
        return false;
      },
      closed: () => {
        const stopped = state !== "over";
        state = "over";
        working = null;
        chip.remove();
        if (stopped) {
          unwanted = keyOf(disc);
          void commands.dropDiscs(game);
        }
      },
    },
    lead,
    bar,
    where,
    note,
    terms,
    problem,
    h("div", { class: "find-buttons" }, go, button({ label: app.text("install.cancel"), onClick: cancel })),
  );
  chipCorner().append(chip);
  working = look;
}
