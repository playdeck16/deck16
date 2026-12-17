// SPDX-License-Identifier: GPL-3.0-only

// Installing a game: the question before it starts and the bar on the way.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { openDialog } from "../components/dialog.ts";
import { toast } from "../components/toast.ts";
import { chooseDisc, installPlan } from "../core/commands.ts";
import { atWork } from "../core/queue.ts";
import type { InstallPlan, InstallStep } from "../core/types.ts";
import type { Game } from "../data/games.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";

export const STEPS: Record<InstallStep, TextKey> = {
  "load-patch": "install.loadPatch",
  "load-data": "install.loadData",
  "load-emulator": "install.loadEmulator",
  "load-wine": "install.loadWine",
  "set-up-wine": "install.setUpWine",
  "load-port": "install.loadPort",
  "build-port": "install.buildPort",
  check: "install.check",
  unpack: "install.unpack",
  maps: "install.maps",
  finish: "install.finish",
};

export const PARTS: Record<InstallPlan["files"][number]["part"], TextKey> = {
  data: "install.partData",
  patch: "install.partPatch",
};

/**
 * Everything that comes with a game before it is installed: each part with
 * its size, all of it together, and the room it takes afterwards. Fills
 * itself once the core has worked it out.
 */
export function packageFacts(app: App, game: Game): HTMLElement {
  const list = h("dl", { class: "facts package" });
  const { i18n } = app.state;
  const line = (name: string, value: string, strong = false) =>
    h("div", { class: strong ? "sum" : "" }, h("dt", {}, name), h("dd", {}, value));
  installPlan(game.id).then(
    (plan) => {
      const parts = plan.files.map(({ part, size }) => line(app.text(PARTS[part]), i18n.size(size)));
      if (plan.own_disc) parts.push(line(app.text("install.partOwn"), i18n.size(plan.own_disc.size)));
      list.replaceChildren(
        ...parts,
        line(app.text("install.total"), i18n.size(plan.files.reduce((all, { size }) => all + size, 0)), true),
        line(app.text("install.after"), i18n.size(plan.installed), true),
      );
    },
    () => list.remove(),
  );
  return list;
}

/** Says what will be fetched from where, and asks whether to go ahead. */
export async function openInstallDialog(app: App, game: Game): Promise<void> {
  const { i18n } = app.state;
  let plan: InstallPlan;
  try {
    plan = await installPlan(game.id);
  } catch (thrown) {
    toast(app.errorText(thrown));
    return;
  }
  const line = (name: string, value: string) =>
    h("div", {}, h("dt", {}, name), h("dd", {}, value));
  const own = plan.own_disc;
  const go = () => {
    close();
    app.install(game.id);
  };
  const choose = async () => {
    try {
      if (await chooseDisc(game.id, app.text("install.ownPrompt", { game: game.name }))) go();
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
  };
  const close = openDialog(
    app,
    app.text("install.title", { game: game.name }),
    h("p", { class: "lead" }, app.text("install.lead")),
    h(
      "dl",
      { class: "facts install-files" },
      ...plan.files.map(({ name, part, from, size }) =>
        line(`${app.text(PARTS[part])} · ${name}`, app.text("install.from", { size: i18n.size(size), host: from })),
      ),
      own ? line(own.name, app.text("install.own", { size: i18n.size(own.size) })) : null,
      line(app.text("install.left"), i18n.size(plan.download)),
      line(app.text("install.space"), i18n.size(plan.space)),
      line(app.text("install.after"), i18n.size(plan.installed)),
    ),
    own
      ? h(
          "p",
          { class: "note" },
          `${app.text("install.ownText")} `,
          h(
            "button",
            { type: "button", class: "link", on: { click: () => void app.openLink("oldunreal-ut2004") } },
            app.text("install.ownLink"),
          ),
        )
      : null,
    h(
      "p",
      { class: "note" },
      `${app.text("install.terms")} `,
      h(
        "button",
        { type: "button", class: "link", on: { click: () => void app.openLink("epic-terms") } },
        app.text("install.termsLink"),
      ),
    ),
    h(
      "p",
      { class: "note" },
      `${app.text("install.thanks")} `,
      h(
        "button",
        { type: "button", class: "link", on: { click: () => void app.openLink("oldunreal") } },
        app.text("thanks.love"),
      ),
    ),
    h(
      "div",
      { class: "actions" },
      button({
        label: app.text(own ? "install.choose" : "install.start"),
        icon: "download",
        kind: "primary",
        onClick: () => (own ? choose() : go()),
      }),
      button({ label: app.text("install.cancel"), onClick: () => close() }),
    ),
  );
}

/** How far the one is that will make room first, as "UT2004 63 %". */
function ahead(app: App): string {
  const { installing } = app.state;
  const part = (game: string) => installing[game]!.overall ?? 0;
  const first = atWork(installing).sort((a, b) => part(b) - part(a))[0];
  return first ? `${app.nameOf(first)}: ${Math.floor(part(first) / 10)} %` : "";
}

/** Says what a waiting game waits for. */
export function waitingNote(app: App): string {
  const names = atWork(app.state.installing).map((game) => app.nameOf(game));
  const list = new Intl.ListFormat(app.state.i18n.language, { type: "disjunction" });
  return app.text("install.waitingText", { games: list.format(names) });
}

/** The bar with what is happening right now. */
export function installProgress(app: App): { element: HTMLElement; update: () => void } {
  const step = h("span", {});
  const amount = h("span", { class: "install-amount" });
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
    onClick: () => app.cancelInstall(app.game.id),
  });
  const element = h("div", { class: "install" }, h("div", {}, step, amount), bar, stop);

  const update = () => {
    const { i18n } = app.state;
    const installing = app.state.installing[app.game.id];
    if (!installing) return;
    element.classList.toggle("waiting", installing.waiting === true);
    if (installing.waiting) {
      step.textContent = app.text("install.waiting");
      amount.textContent = ahead(app);
      fill.style.transform = "scaleX(0)";
      bar.setAttribute("aria-valuenow", "0");
      bar.setAttribute("aria-label", step.textContent);
      stop.hidden = false;
      return;
    }
    const { step: now, done = 0, total = 0, overall = 0, stopping } = installing;
    const percent = Math.floor(overall / 10);
    const loading = now?.startsWith("load-") === true;
    step.textContent = app.text(
      stopping ? "install.stopping" : now ? STEPS[now] : "install.running",
    );
    amount.textContent =
      loading && total > 0
        ? app.text("install.amount", { done: i18n.size(done), total: i18n.size(total) })
        : `${percent} %`;
    fill.style.transform = `scaleX(${overall / 1000})`;
    bar.setAttribute("aria-valuenow", String(percent));
    bar.setAttribute("aria-label", step.textContent);
    stop.hidden = stopping === true || now === "finish";
  };
  return { element, update };
}
