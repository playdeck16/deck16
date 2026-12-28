// SPDX-License-Identifier: GPL-3.0-only

// The levels a game can be played at, and the window with everything that
// can be chosen beyond them. What is clicked applies at once, from the next
// start of the game. "Original" is the game untouched; the other levels are
// starting points for its second pair of settings files.

import type { App } from "../app.ts";
import type { ConsolePicture, ConsoleTitle, Effects, Offer, Renderer, Tuning } from "../core/types.ts";
import { h } from "../design/dom.ts";
import type { Game } from "../data/games.ts";
import type { TextKey } from "../i18n/index.ts";
import { askToRemove, textures } from "./brought.ts";
import { button, type Choice, segment } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { askForTextures } from "./hd.ts";
import { showFiles } from "../views/game-settings.ts";

export const RENDERERS: Record<Renderer, string> = {
  metal: "Metal",
  direct3d11: "Direct3D 11",
  direct3d9: "Direct3D 9",
  vulkan: "Vulkan",
  opengl: "OpenGL",
};

const BALANCED: Tuning = {
  widescreen: true, hd_textures: false, renderer: null, frame_limit: 240, vsync: false,
  raw_mouse: true, fast_net: true, headphones: null, music: true, large_hud: true,
  effects: "standard",
};

/** The name of each, and the line that says what it does. */
const EFFECTS: [Effects, TextKey, TextKey][] = [
  ["standard", "style.effectsStandard", "style.effectsStandardText"],
  ["full", "style.effectsFull", "style.effectsFullText"],
  ["clear", "style.effectsClear", "style.effectsClearText"],
];

export type Preset = "balanced" | "maximum" | "competitive";

/** Starting points. What sounds best depends on the user's ears and desk. */
const PRESETS: [Preset, TextKey, Partial<Tuning>][] = [
  ["balanced", "style.balanced", {}],
  ["maximum", "style.maximum", { hd_textures: true, vsync: true, effects: "full" }],
  ["competitive", "style.competitive", { frame_limit: null, music: false, effects: "clear" }],
];

const preset = (change: Partial<Tuning>, now: Tuning): Tuning => ({
  ...BALANCED, headphones: now.headphones, ...change,
});

/** The names of the levels, for a row of buttons. */
export const levelChoices = (app: App): Choice<Preset>[] =>
  PRESETS.map(([value, label]) => ({ value, label: app.text(label) }));

/** The games that draw by levels of their own, without the two styles. */
export const LEVEL_GAMES: readonly string[] = ["ut3", "ut4"];

/** The levels of such a game to choose from. */
export const levelSwitch = (app: App, game: string): HTMLElement =>
  segment<Preset | "original">(
    app.text("style.label"),
    [{ value: "original", label: app.text("style.original") }, ...levelChoices(app)],
    app.state.levels[game] ?? "original",
    (value) => void app.setLevel(game, value === "original" ? null : value),
  );

const CONSOLE: readonly ConsolePicture[] = ["original", "balanced", "maximum"];

/** How finely the game of a console is drawn. */
export const consoleSwitch = (app: App, title: ConsoleTitle): HTMLElement =>
  segment<ConsolePicture | "">(
    app.text("style.label"),
    CONSOLE.map((value) => ({ value, label: app.text(`style.${value}`) })),
    title.level ?? "",
    (value) => value && void app.chooseConsolePicture(title.title, value),
  );

/** The release of the port or the patch Deck16 knows, or the one the user brought. */
export const triedSwitch = (app: App, title: string, tried: { tested: string; version: string; used: boolean }): HTMLElement =>
  h(
    "div",
    { class: "actions" },
    segment<"tested" | "new">(
      app.text("trial.title"),
      [
        { value: "tested", label: app.text("trial.tested", { version: tried.tested }) },
        { value: "new", label: app.text("trial.new", { version: tried.version }) },
      ],
      tried.used ? "new" : "tested",
      (value) => void app.chooseTried(title, value === "new"),
    ),
    button({
      label: app.text("trial.remove"), icon: "trash", small: true,
      onClick: () => void app.removeTried(title),
    }),
  );

/** The newer release of the port, or the older build that stayed beside it. */
export const formerSwitch = (app: App, title: string, former: { version: string; newer: string; used: boolean }): HTMLElement =>
  segment<"newer" | "former">(
    app.text("trial.title"),
    [{ value: "newer", label: former.newer }, { value: "former", label: former.version }],
    former.used ? "former" : "newer",
    (value) => void app.chooseFormer(title, value === "former"),
  );

/** These need far more than the other consoles: with the graphics of an Intel
 *  processor they are drawn no finer than on the console, see
 *  `costly_balanced` in crates/core/src/emulator/set_up.rs. */
const COSTLY: readonly string[] = ["ut3ps3", "ut3x360"];

/** The line below: what the chosen one is. */
export const consoleLevelText = (app: App, { level, title }: ConsoleTitle): string => {
  if (!level) return app.text("console.levelOwn");
  const slow = app.start.modest_graphics && COSTLY.includes(title);
  if (slow && level !== "original") return app.text(level === "balanced" ? "console.level.balancedSlow" : "console.level.maximumSlow");
  return app.text(`console.level.${level}`);
};

/** What a level sets, with the user's own choice for the sound kept. */
export const levelTuning = (level: Preset, now: Tuning): Tuning =>
  preset(PRESETS.find(([id]) => id === level)![2], now);

/** The level these choices are, or none: then they are the user's own. */
export function levelOf({ tuning, hd_ready }: Offer): Preset | null {
  // Textures that are not there make no difference between two levels.
  const same = (change: Partial<Tuning>) => {
    const wanted = preset(change, tuning);
    return (Object.keys(wanted) as (keyof Tuning)[]).every(
      (key) => (key === "hd_textures" && !hd_ready) || wanted[key] === tuning[key],
    );
  };
  return PRESETS.find(([, , change]) => same(change))?.[0] ?? null;
}

/**
 * What exactly a game is started with, a line for each thing: only what
 * can be chosen for this game on this system.
 */
export function tuningLines(app: App, offer: Offer, tuning: Tuning): string[] {
  const { hd_ready, hd_removable: _, hd_fetched: __, hd_packs: ___, renderers, ...can } = offer;
  const onOff = (on: boolean) => app.text(on ? "style.on" : "style.off");
  const line = (title: TextKey, value: string) => `${app.text(title)}: ${value}`;
  const drawn = renderers.length > 0;
  return [
    app.text("style.infoOwn"),
    line("style.effects", app.text(EFFECTS.find(([value]) => value === tuning.effects)![1])),
    line("style.wide", onOff(tuning.widescreen)),
    can.hd_textures && tuning.hd_textures
      ? line("style.hd", hd_ready ? onOff(true) : app.text("style.hdLater"))
      : "",
    drawn ? line("style.renderer", tuning.renderer ? RENDERERS[tuning.renderer] : app.text("style.auto")) : "",
    can.raw_mouse ? line("style.mouse", onOff(tuning.raw_mouse)) : "",
    line("style.net", onOff(tuning.fast_net)),
    can.large_hud ? line("style.hud", onOff(tuning.large_hud)) : "",
    line("style.music", onOff(tuning.music)),
  ].filter(Boolean);
}

export function openRemastered(app: App, game: Game): void {
  const rows = h("div", { class: "style-rows" });
  const expert = h("details", { class: "style-expert" });
  const offer = (): Offer => app.state.styles.games[game.id]!;
  const change = (part: Partial<Tuning>) => {
    app.setTuning(game.id, { ...offer().tuning, ...part });
    draw();
  };
  const row = (title: TextKey, text: TextKey | null, control: HTMLElement) =>
    h(
      "div",
      { class: "style-row" },
      h("div", {}, h("b", {}, app.text(title)), text && h("span", {}, app.text(text))),
      control,
    );
  const choose = <T extends string>(
    title: TextKey, text: TextKey | null, choices: Choice<T>[], now: T, set: (value: T) => void,
  ) => row(title, text, segment(app.text(title), choices, now, set));
  const onOff = (title: TextKey, text: TextKey | null, now: boolean, set: (on: boolean) => void) =>
    choose(
      title, text,
      [{ value: "on", label: app.text("style.on") }, { value: "off", label: app.text("style.off") }],
      now ? "on" : "off", (value) => set(value === "on"),
    );

  const draw = () => {
    const { tuning, hd_ready, hd_removable, hd_fetched, hd_packs, ...choices } = offer();
    rows.replaceChildren(
      choose<Preset | "">(
        "style.preset", "style.presetText",
        levelChoices(app),
        levelOf(offer()) ?? "",
        (value) => value && change(levelTuning(value, tuning)),
      ),
      choose<Effects>(
        "style.effects", EFFECTS.find(([value]) => value === tuning.effects)![2],
        EFFECTS.map(([value, label]) => ({ value, label: app.text(label) })),
        tuning.effects,
        (effects) => change({ effects }),
      ),
      onOff("style.wide", "style.wideText", tuning.widescreen, (widescreen) => change({ widescreen })),
      choices.hd_textures
        ? hd_ready
          ? row(
              "style.hd", "style.hdText",
              h(
                "div",
                { class: "style-controls" },
                hd_packs.length > 0 &&
                  button({ label: app.text("hd.other"), small: true, onClick: () => askForTextures(app, game.id) }),
                hd_removable &&
                  button({ label: app.text("mods.remove"), icon: "trash", small: true, onClick: () => askToRemove(app, [textures(app, game.id)!], () => draw()) }),
                segment(
                  app.text("style.hd"),
                  [{ value: "on", label: app.text("style.on") }, { value: "off", label: app.text("style.off") }],
                  tuning.hd_textures ? "on" : "off",
                  (value) => change({ hd_textures: value === "on" }),
                ),
              ),
            )
          : row(
            "style.hd", "style.hdText",
            button({
              label: app.text("hd.choose"),
              small: true,
              disabled: !app.state.installed[game.id],
              onClick: () => askForTextures(app, game.id),
            }),
          )
        : "",
      choices.headphones
        ? choose(
            "style.sound", "style.soundText",
            [
              { value: "auto", label: app.text("style.auto") },
              { value: "yes", label: app.text("style.headphones") },
              { value: "no", label: app.text("style.speakers") },
            ],
            tuning.headphones === null ? "auto" : tuning.headphones ? "yes" : "no",
            (value) => change({ headphones: value === "auto" ? null : value === "yes" }),
          )
        : "",
      onOff("style.music", null, tuning.music, (music) => change({ music })),
    );
    expert.replaceChildren(
      h("summary", {}, app.text("style.expert")),
      choices.renderers.length > 0
        ? choose<string>(
            "style.renderer", "style.rendererText",
            [
              { value: "", label: app.text("style.auto") },
              ...choices.renderers.map((value) => ({ value, label: RENDERERS[value] })),
            ],
            tuning.renderer ?? "",
            (value) => change({ renderer: (value || null) as Renderer | null }),
          )
        : "",
      choices.raw_mouse
        ? onOff("style.mouse", "style.mouseText", tuning.raw_mouse, (raw_mouse) => change({ raw_mouse }))
        : "",
      onOff("style.net", "style.netText", tuning.fast_net, (fast_net) => change({ fast_net })),
      choices.large_hud
        ? onOff("style.hud", "style.hudText", tuning.large_hud, (large_hud) => change({ large_hud }))
        : "",
    );
  };
  draw();

  const close = openDialog(
    app,
    app.text("style.title", { game: game.name }),
    h("p", { class: "lead" }, app.text("style.lead")),
    rows,
    expert,
    player(app),
    h("div", { class: "actions" }, button({
      label: app.text("expert.files"), small: true,
      onClick: () => {
        close();
        showFiles(app);
      },
    })),
  );
}

/** Who the user is, the same in every game. */
function player(app: App): HTMLElement {
  const { profile } = app.state.styles;
  const name = h("input", {
    type: "text",
    class: "style-name",
    maxlength: "20",
    spellcheck: "false",
    autocomplete: "off",
    "aria-label": app.text("style.name"),
    placeholder: app.text("style.name"),
    value: profile.name ?? "",
    on: {
      change: () => app.setProfile({ ...app.state.styles.profile, name: name.value.trim() || null }),
    },
  });
  return h(
    "div",
    { class: "style-row style-player" },
    h("div", {}, h("b", {}, app.text("style.player")), h("span", {}, app.text("style.playerText"))),
    h(
      "div",
      { class: "style-controls" },
      name,
      segment<string>(
        app.text("style.team"),
        [
          { value: "", label: app.text("style.noTeam") },
          { value: "0", label: app.text("style.red") },
          { value: "1", label: app.text("style.blue") },
        ],
        String(profile.team ?? ""),
        (value) =>
          app.setProfile({ ...app.state.styles.profile, team: value === "" ? null : Number(value) }),
      ),
    ),
  );
}
