// SPDX-License-Identifier: GPL-3.0-only

// The settings files of a game, for those who change them by hand: shown
// where they are, opened in the editor of the system or in Deck16's own.
// Before each save the version before is kept, and a key changed here is
// left alone by Deck16 from then on.

import type { App } from "../app.ts";
import * as commands from "../core/commands.ts";
import type { ExpertFile } from "../core/commands.ts";
import { differences, withLine } from "../core/ini.ts";
import { h } from "../design/dom.ts";
import type { TextKey } from "../i18n/index.ts";
import { button, segment } from "./controls.ts";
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

/** What the lines mean that are changed most. */
const MEANING: Record<string, TextKey> = {
  fullscreenviewportx: "expert.size", fullscreenviewporty: "expert.size",
  windowedviewportx: "expert.size", windowedviewporty: "expert.size",
  startupfullscreen: "expert.full",
  gamerenderdevice: "expert.renderer", renderdevice: "expert.renderer",
  configuredinternetspeed: "expert.speed", maxclientrate: "expert.speed", maxinternetclientrate: "expert.speed",
  bdynamicnetspeed: "expert.dynamicSpeed",
  frameratelimit: "expert.limit", maxofflineframerate: "expert.limit", maxonlineframerate: "expert.limit",
  maxsmoothedframerate: "expert.limit",
  bsmoothframerate: "expert.evenRate",
  mindesiredframerate: "expert.leastRate",
  mousesensitivity: "expert.mouse",
  bnomousesmoothing: "expert.smoothing", bmaxmousesmoothing: "expert.smoothing",
  mousesmoothingmode: "expert.smoothing", benablemousesmoothing: "expert.smoothing",
  mouseaccelthreshold: "expert.acceleration",
  desiredfov: "expert.fov", defaultfov: "expert.fov", mainfov: "expert.fov", fovangle: "expert.fov",
};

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

  // The lines that differ from a fresh game, each with the way back.
  const changes = h("div", { class: "expert-changes", hidden: true });
  const editor = h("div", { class: "expert-editor" }, colours, area);
  const bar = h("div", { class: "expert-bar" }, search, button({ label: app.text("expert.find"), small: true, onClick: find }));
  const choice = h("div", { class: "expert-choice" });
  let usual: string | null = null;
  const set = (section: string, key: string, value: string) => {
    area.value = withLine(area.value, section, key, value);
    repaint();
  };
  // What was typed there and not kept yet.
  const typed = new Map<string, [string, string, string]>();
  const take = () => {
    for (const [section, key, value] of typed.values()) set(section, key, value);
    typed.clear();
  };
  /** Keeps this one value at once. What else was changed in the text waits. */
  const keep = (section: string, key: string, value: string) => {
    // One after the other: each begins with what the one before has written.
    kept = kept.then(() => keepNow(section, key, value));
    return kept;
  };
  let kept: Promise<void> = Promise.resolve();
  const keepNow = async (section: string, key: string, value: string) => {
    const text = withLine(original, section, key, value);
    if (!(await write(text))) return;
    original = text;
    typed.delete(`${section}\n${key}`);
    set(section, key, value);
    list();
  };
  const list = () => {
    const found = usual === null ? [] : differences(area.value, usual);
    changes.replaceChildren(
      ...(found.length ? [] : [h("p", { class: "note" }, app.text("expert.noChanges"))]),
      ...found.map(({ section, key, value, usual: before }) => {
        const meaning = MEANING[key.toLowerCase()];
        const id = `${section}\n${key}`;
        const waiting = typed.get(id)?.[2];
        const input: HTMLInputElement = h("input", {
          type: "text",
          class: "style-name",
          spellcheck: "false",
          autocomplete: "off",
          "aria-label": key,
          value: waiting ?? value,
          on: {
            input: () => {
              const now = input.value.trim();
              if (now === value) typed.delete(id);
              else typed.set(id, [section, key, now]);
              save.hidden = !typed.has(id);
              reset.hidden = !save.hidden;
            },
            keydown: (event) => {
              if ((event as KeyboardEvent).key !== "Enter" || !typed.has(id)) return;
              event.preventDefault();
              void keep(section, key, input.value.trim());
            },
          },
        });
        const save = button({
          label: app.text("expert.save"),
          kind: "primary",
          small: true,
          onClick: () => void keep(section, key, input.value.trim()),
        });
        const reset = button({
          label: app.text("expert.reset"),
          small: true,
          onClick: () => void keep(section, key, before),
        });
        save.hidden = waiting === undefined;
        reset.hidden = !save.hidden;
        return h(
          "div",
          { class: "expert-change" },
          h(
            "div",
            {},
            h("b", {}, key),
            h("span", {}, `[${section}]`),
            meaning && h("p", {}, app.text(meaning)),
            h("p", {}, app.text("expert.usual", { value: before || "–" })),
          ),
          input,
          save,
          reset,
        );
      }),
    );
  };
  const show = (only: boolean) => {
    if (only) list();
    else take();
    changes.hidden = !only;
    editor.hidden = bar.hidden = only;
    choice.replaceChildren(
      segment<"all" | "changes">(
        file.name,
        [
          { value: "all", label: app.text("expert.all") },
          { value: "changes", label: app.text("expert.changes") },
        ],
        only ? "changes" : "all",
        (value) => show(value === "changes"),
      ),
    );
  };

  const running = app.state.playing === game;
  const write = async (text: string): Promise<boolean> => {
    try {
      await commands.expertSave(game, file.path, text);
      toast(app.text("expert.saved", { name: file.name }));
      void app.refreshInstalled();
      void app.refreshStyles();
      saved();
      return true;
    } catch (thrown) {
      toast(app.errorText(thrown));
      return false;
    }
  };
  const save = async () => {
    // A line that is just being kept comes first.
    await kept;
    take();
    if (!(await write(area.value))) return;
    original = area.value;
    dialog.close();
  };
  const dialog = openWorkDialog(
    app,
    file.name,
    {
      // Asked once; the second time it closes.
      leave: () => {
        if ((area.value === original && !typed.size) || warned) return true;
        warned = true;
        toast(app.text("expert.discard"));
        return false;
      },
    },
    h("p", { class: "note" }, file.path),
    running ? h("p", { class: "note warning" }, app.text("expert.running")) : null,
    h("p", { class: "note" }, app.text("expert.text")),
    choice,
    bar,
    editor,
    changes,
    h(
      "div",
      { class: "actions" },
      button({ label: app.text("expert.save"), kind: "primary", onClick: () => void save() }),
      button({ label: app.text("common.close"), onClick: () => dialog.close() }),
    ),
  );
  commands.expertRead(game, file.path).then(
    (text) => {
      area.value = text;
      // A text field turns the line ends of Windows into plain ones.
      original = area.value;
      repaint();
      // Without the file of a fresh game there is nothing to compare with.
      void commands.expertUsual(game, file.path).then(
        (found) => {
          usual = found;
          if (usual !== null) show(false);
        },
        () => undefined,
      );
    },
    (thrown: unknown) => {
      toast(app.errorText(thrown));
      dialog.close();
    },
  );
}
