// SPDX-License-Identifier: GPL-3.0-only

// Taking a game off the machine: keep the settings, remove everything, or
// leave it. Deck16 only removes what it installed itself; the core decides
// that, and says what would go.

import type { App } from "../app.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { toast } from "./toast.ts";
import * as commands from "../core/commands.ts";
import type { RemovalPlan } from "../core/types.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";

export function askToRemove(app: App, game: string): void {
  const name = app.fullNameOf(game);
  const body = h("div", { class: "remove" }, h("p", { class: "lead" }, "…"));
  const close = openDialog(app, app.text("remove.title", { name }), body);
  const leave = () => button({ label: app.text("install.cancel"), onClick: close });

  const show = (plan: RemovalPlan) => {
    const { i18n } = app.state;
    const problem = h("p", { class: "note problem", role: "alert", hidden: true });
    const buttons = h("div", { class: "find-buttons" });
    const remove = async (keepSettings: boolean) => {
      buttons.replaceChildren(h("p", { class: "note" }, app.text("remove.working")));
      problem.hidden = true;
      try {
        const freed = await commands.removeGame(game, keepSettings);
        close();
        toast(app.text("remove.done", { name, size: i18n.size(freed) }));
      } catch (thrown) {
        problem.textContent = app.errorText(thrown);
        problem.hidden = false;
        buttons.replaceChildren(leave());
      }
      await app.refreshInstalled();
    };
    const way = (title: string, text: string, frees: number) =>
      h(
        "li",
        {},
        h("b", {}, title),
        h("span", {}, `${text} ${app.text("remove.frees", { size: i18n.size(frees) })}`),
      );
    // Nothing to keep, as when another game needs the same emulator.
    const simple = plan.frees_keeping === plan.frees_all;
    const console = app.state.consoles[game] !== undefined;
    const places = (text: TextKey, list: readonly string[]) =>
      list.length === 0
        ? null
        : h("p", { class: "note remove-places" }, app.text(text), ...list.map((place) => h("code", {}, place)));
    buttons.append(
      ...(simple
        ? [button({ label: app.text("remove.only"), kind: "danger", onClick: () => void remove(false) })]
        : [
            button({ label: app.text("remove.keep"), kind: "primary", onClick: () => void remove(true) }),
            button({ label: app.text("remove.all"), kind: "danger", onClick: () => void remove(false) }),
          ]),
      leave(),
    );
    body.replaceChildren(
      h("p", { class: "lead" }, app.text(simple ? "remove.leadOnly" : "remove.lead")),
      h(
        "ul",
        { class: "remove-ways" },
        ...(simple
          ? [way(app.text("remove.only"), app.text("remove.onlyText"), plan.frees_all)]
          : [
              way(app.text("remove.keep"), app.text(console ? "remove.consoleKeep" : "remove.keepText"), plan.frees_keeping),
              way(app.text("remove.all"), app.text(console ? "remove.consoleAll" : "remove.allText"), plan.frees_all),
            ]),
      ),
      ...[places("remove.places", plan.places), places("remove.stays", plan.stays ?? [])].filter((part) => part !== null),
      problem,
      buttons,
    );
  };

  commands.removalPlan(game).then(show, (thrown: unknown) => {
    const ours = commands.asErrorInfo(thrown).code !== "not-installed-by-deck16";
    body.replaceChildren(
      h("p", { class: "lead" }, ours ? app.errorText(thrown) : app.text("remove.notOurs")),
      h("div", { class: "find-buttons" }, button({ label: app.text("common.close"), onClick: close })),
    );
  });
}
