// SPDX-License-Identifier: GPL-3.0-only

// Installing a game: the question before it starts and the bar on the way.

import type { App } from "../app.ts";
import { button } from "../components/controls.ts";
import { openDialog } from "../components/dialog.ts";
import { toast } from "../components/toast.ts";
import { chooseDisc, installPlan } from "../core/commands.ts";
import type { InstallPlan, InstallStep } from "../core/types.ts";
import type { Game } from "../data/games.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";

const STEPS: Record<InstallStep, TextKey> = {
  "load-patch": "install.loadPatch",
  "load-data": "install.loadData",
  check: "install.check",
  unpack: "install.unpack",
  maps: "install.maps",
  finish: "install.finish",
};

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
    void app.install(game.id);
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
      ...plan.files.map(({ name, from, size }) =>
        line(name, app.text("install.from", { size: i18n.size(size), host: from })),
      ),
      own ? line(own.name, app.text("install.own", { size: i18n.size(own.size) })) : null,
      line(app.text("install.left"), i18n.size(plan.download)),
      line(app.text("install.space"), i18n.size(plan.space)),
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
        onClick: () => (own ? void choose() : go()),
      }),
      button({ label: app.text("install.cancel"), onClick: () => close() }),
    ),
  );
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
    onClick: () => app.cancelInstall(),
  });
  const element = h("div", { class: "install" }, h("div", {}, step, amount), bar, stop);

  const update = () => {
    const { installing, i18n } = app.state;
    if (!installing) return;
    const { step: now, done = 0, total = 0, overall = 0, stopping } = installing;
    const percent = Math.floor(overall / 10);
    const loading = now === "load-patch" || now === "load-data";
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
