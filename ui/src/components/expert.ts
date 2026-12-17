// SPDX-License-Identifier: GPL-3.0-only

// The settings files of a game, for those who change them by hand: shown
// where they are, opened in the editor of the system or in Deck16's own.
// Before each save the version before is kept, and a key changed here is
// left alone by Deck16 from then on.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { ExpertFile } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openWorkDialog } from "./dialog.ts";
import { toast } from "./toast.ts";

const row = (title: string, text: string, control?: HTMLElement | null) =>
  h("div", { class: "row" }, h("div", {}, h("b", {}, title), text && h("span", {}, text)), control);

/** The rows of the files of a game. They load themselves. */
export function expertRows(app: App, game: string): HTMLElement {
  const rows = h("div", { class: "glass rows expert" }, h("p", { class: "note" }, "…"));
  const draw = (files: ExpertFile[]) => {
    if (!files.length) {
      rows.replaceChildren(h("p", { class: "note" }, app.text("expert.none")));
      return;
    }
    rows.replaceChildren(
      ...files.map((file) =>
        row(
          file.name,
          file.path,
          h(
            "div",
            { class: "actions" },
            button({
              label: app.text("expert.edit"),
              icon: "tune",
              small: true,
              onClick: () => openEditor(app, game, file, () => void load()),
            }),
            button({
              label: app.text("expert.show"),
              small: true,
              onClick: () => void open(file, false),
            }),
            button({
              label: app.text("expert.open"),
              small: true,
              onClick: () => void open(file, true),
            }),
            file.saved > 0
              ? button({
                  label: app.text("expert.restore"),
                  small: true,
                  tip: app.text("expert.restoreTip"),
                  onClick: () => void restore(file),
                })
              : null,
          ),
        ),
      ),
    );
  };
  const open = async (file: ExpertFile, edit: boolean) => {
    try {
      await commands.expertOpen(game, file.path, edit);
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
  };
  const restore = async (file: ExpertFile) => {
    try {
      await commands.expertRestore(game, file.path);
      toast(app.text("expert.restored", { name: file.name }));
      void app.refreshInstalled();
      void app.refreshStyles();
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
    void load();
  };
  const load = async () => {
    try {
      draw(await commands.expertFiles(game));
    } catch (thrown) {
      rows.replaceChildren(h("p", { class: "note" }, app.errorText(thrown)));
    }
  };
  void load();
  return rows;
}

/** Colours a line of a settings file: sections, keys, values, comments. */
function paint(text: string): HTMLElement[] {
  return text.split("\n").map((line) => {
    const trimmed = line.trim();
    if (trimmed.startsWith(";") || trimmed.startsWith("#")) {
      return h("div", { class: "ini-comment" }, line || " ");
    }
    if (trimmed.startsWith("[")) return h("div", { class: "ini-section" }, line);
    const at = line.indexOf("=");
    const colon = line.indexOf(":");
    const split = at >= 0 ? at : colon >= 0 && !trimmed.startsWith("-") ? colon : -1;
    if (split < 0) return h("div", {}, line || " ");
    return h(
      "div",
      {},
      h("span", { class: "ini-key" }, line.slice(0, split)),
      h("span", { class: "ini-sign" }, line[split]!),
      h("span", { class: "ini-value" }, line.slice(split + 1)),
    );
  });
}

/** Deck16's own editor for one file. */
function openEditor(app: App, game: string, file: ExpertFile, saved: () => void): void {
  const area = h("textarea", {
    class: "expert-text",
    spellcheck: "false",
    autocomplete: "off",
    "aria-label": file.name,
  }) as HTMLTextAreaElement;
  const colours = h("pre", { class: "expert-colours", "aria-hidden": "true" });
  const repaint = () => {
    colours.replaceChildren(...paint(area.value));
    colours.scrollTop = area.scrollTop;
    colours.scrollLeft = area.scrollLeft;
  };
  area.addEventListener("input", repaint);
  area.addEventListener("scroll", () => {
    colours.scrollTop = area.scrollTop;
    colours.scrollLeft = area.scrollLeft;
  });
  let original = "";
  let warned = false;

  const search = h("input", {
    type: "search",
    class: "expert-search",
    placeholder: app.text("expert.search"),
    "aria-label": app.text("expert.search"),
  }) as HTMLInputElement;
  const find = () => {
    const wanted = search.value.toLowerCase();
    if (!wanted) return;
    const text = area.value.toLowerCase();
    let at = text.indexOf(wanted, area.selectionEnd);
    if (at < 0) at = text.indexOf(wanted);
    if (at < 0) {
      toast(app.text("expert.notFound"));
      return;
    }
    area.focus();
    area.setSelectionRange(at, at + wanted.length);
    // Brings the line into view.
    const line = area.value.slice(0, at).split("\n").length;
    area.scrollTop = Math.max(0, (line - 4) * 18);
  };
  search.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      find();
    }
  });

  const running = app.state.playing === game;
  const save = async () => {
    try {
      await commands.expertSave(game, file.path, area.value);
      original = area.value;
      toast(app.text("expert.saved", { name: file.name }));
      void app.refreshInstalled();
      void app.refreshStyles();
      saved();
      dialog.close();
    } catch (thrown) {
      toast(app.errorText(thrown));
    }
  };
  const dialog = openWorkDialog(
    app,
    file.name,
    {
      // Asked once; the second time it closes.
      leave: () => {
        if (area.value === original || warned) return true;
        warned = true;
        toast(app.text("expert.discard"));
        return false;
      },
    },
    h("p", { class: "note" }, file.path),
    running ? h("p", { class: "note warning" }, app.text("expert.running")) : null,
    h("p", { class: "note" }, app.text("expert.text")),
    h("div", { class: "expert-bar" }, search, button({ label: app.text("expert.find"), small: true, onClick: find })),
    h("div", { class: "expert-editor" }, colours, area),
    h(
      "div",
      { class: "actions" },
      button({ label: app.text("expert.save"), kind: "primary", onClick: () => void save() }),
      button({ label: app.text("common.close"), onClick: () => dialog.close() }),
    ),
  );
  commands.expertRead(game, file.path).then(
    (text) => {
      original = text;
      area.value = text;
      repaint();
    },
    (thrown: unknown) => {
      toast(app.errorText(thrown));
      dialog.close();
    },
  );
}
