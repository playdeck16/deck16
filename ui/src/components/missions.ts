// SPDX-License-Identifier: GPL-3.0-only

// Straight into a mission or onto a map, without the films and menus before.

import type { App } from "../app.ts";
import { modsSearch, quickStart } from "../core/commands.ts";
import type { ModEntry } from "../core/types.ts";
import { h } from "../design/dom.ts";
import { button, segment } from "./controls.ts";
import { openDialog } from "./dialog.ts";
import { modPicture } from "./mod-card.ts";

interface Story {
  /** Its own name, where a game has more than one. */
  title?: string;
  missions: readonly (readonly [map: string, name: string])[];
}

/** Where each mission starts, in the order they are played and with the
 *  names they have in the game. The last two of Unreal II end the game and
 *  have no entry in its list; they have the names of their maps. */
const STORIES: Record<string, readonly Story[]> = {
  unreal: [
    { title: "Unreal", missions: [
      ["Vortex2", "Vortex Rikers"],
      ["NyLeve", "NyLeve’s Falls"],
      ["Dig", "Rrajigar Mine"],
      ["Dug", "Depths of Rrajigar"],
      ["Passage", "Sacred Passage"],
      ["Chizra", "Chizra, Nali Water God"],
      ["Ceremony", "The Ceremonial Chambers"],
      ["Dark", "Dark Arena"],
      ["Harobed", "Harobed Village"],
      ["TerraLift", "Terraniux Underground"],
      ["Terraniux", "Terraniux"],
      ["Noork", "Noork’s Elbow"],
      ["Ruins", "Temple of Vandora"],
      ["Trench", "The Trench"],
      ["IsvKran4", "ISV-Kran Deck 4"],
      ["IsvKran32", "ISV-Kran Decks 3 and 2"],
      ["IsvDeck1", "ISV-Kran Deck 1"],
      ["SpireVillage", "Spire Village"],
      ["TheSunspire", "The Sunspire"],
      ["SkyCaves", "Gateway to Na Pali"],
      ["SkyTown", "Na Pali Haven"],
      ["SkyBase", "Outpost 3J"],
      ["VeloraEnd", "Velora Pass"],
      ["Bluff", "Bluff Eversmoking"],
      ["DasaPass", "Dasa Mountain Pass"],
      ["DasaCellars", "Cellars at Dasa Pass"],
      ["NaliBoat", "Serpent Canyon"],
      ["NaliC", "Nali Castle"],
      ["NaliLord", "Demonlord’s Lair"],
      ["DCrater", "Demon Crater"],
      ["ExtremeBeg", "Mothership Basement"],
      ["ExtremeLab", "Mothership Lab"],
      ["ExtremeCore", "Mothership Core"],
      ["ExtremeGen", "Skaarj Generator"],
      ["ExtremeDGen", "Illumination"],
      ["ExtremeDark", "The Darkening"],
      ["ExtremeEnd", "The Source Antechamber"],
      ["QueenEnd", "The Source"],
    ] },
    { title: "Return to Na Pali", missions: [
      ["DuskFalls", "Edge of Na Pali"],
      ["Nevec", "Neve’s Crossing"],
      ["Eldora", "The Eldora Well"],
      ["Glathriel1", "Glathriel Village 1"],
      ["Glathriel2", "Glathriel Village 2"],
      ["Crashsite", "Approaching UMS Prometheus"],
      ["Crashsite1", "UMS Prometheus"],
      ["Crashsite2", "Inside UMS Prometheus"],
      ["SpireLand", "Spire Valley"],
      ["Nagomi", "Nagomi Passage"],
      ["Velora", "Velora Temple"],
      ["NagomiSun", "Nagomi Sun"],
      ["Foundry", "Foundry Tarydium Plant"],
      ["Toxic", "Bounds of Foundry"],
      ["Glacena", "Watcher of the Skies"],
      ["Abyss", "Gala’s Peak"],
      ["Nalic2", "Escape from Na Pali"],
    ] },
  ],
  unreal2: [
    { missions: [
      ["TutA", "Avalon"],
      ["M08A1", "Sanctuary"],
      ["MM_Marsh", "Swamp"],
      ["M01A", "Hell"],
      ["M06_Acheron", "Acheron"],
      ["MM_Waterfront", "Severnaya"],
      ["M06_Obolus", "Kalydon"],
      ["MM_Sulferon_Assault", "Sulferon"],
      ["M09A", "Janus"],
      ["M03A1", "Na Koja Abad"],
      ["M03B1", "Drakk Hive Planet"],
      ["M10_Avalon", "Avalon"],
      ["M12", "The Vault"],
      ["M11", "The Dorian Gray"],
    ] },
  ],
};

/** The games that begin on a map with bots when told its name. */
const MATCHES: readonly string[] = ["ut99", "ut2003", "ut2004", "ut3", "ut4"];

/** How good the bots are, as all the games call it. */
const SKILLS = ["Novice", "Average", "Experienced", "Skilled", "Adept", "Masterful", "Inhuman", "Godlike"];

/** What the button for it is called, if the game can do it. */
export const choiceOf = (game: string): "missions.title" | "missions.maps" | null =>
  game in STORIES ? "missions.title" : MATCHES.includes(game) ? "missions.maps" : null;

const note = (text: string) => h("p", { class: "note" }, text);

export function askWhere(app: App, game: string): void {
  const stories = STORIES[game];
  if (stories) askMission(app, game, stories);
  else askMap(app, game);
}

function askMission(app: App, game: string, stories: readonly Story[]): void {
  const begin = (map: string) => {
    close();
    void app.play(game, null, false, null, { map: { map } });
  };
  const groups = stories.map(({ missions }) =>
    h(
      "div",
      { class: "where-grid" },
      ...missions.map(([map, name], at) =>
        button({ label: `${at + 1}. ${name}`, small: true, onClick: () => begin(map) }),
      ),
    ),
  );
  // One story at a time: the first is open, the others are a click away.
  const show = (which: string) =>
    groups.forEach((group, at) => (group.hidden = String(at) !== which));
  show("0");
  const tabs =
    stories.length > 1
      ? segment(
          app.text("missions.title"),
          stories.map(({ title }, at) => ({ value: String(at), label: title ?? String(at + 1) })),
          "0",
          show,
        )
      : null;
  const close = openDialog(
    app,
    app.text("missions.title"),
    h("p", { class: "lead" }, app.text("missions.lead")),
    tabs,
    h("div", { class: "where-list" }, ...groups),
    note(app.text("missions.note")),
  );
}

/** A match with bots: above how it is played, below where. */
function askMap(app: App, game: string): void {
  const body = h("div", {});
  const close = openDialog(
    app,
    app.text("missions.maps"),
    h("p", { class: "lead" }, app.text("missions.mapsLead")),
    body,
  );
  void show();

  async function show(): Promise<void> {
    const quick = await quickStart(game).catch(() => null);
    if (!quick) {
      body.append(h("p", {}, app.text("missions.none")));
      return;
    }
    let mode = quick.modes.find((one) => one.id === quick.mode) ?? quick.modes[0]!;

    const field = (label: string, input: HTMLElement) => h("label", {}, h("span", {}, label), input);
    const choice = (options: readonly (readonly [value: string, label: string])[], chosen: string) => {
      const select = h("select", {}, ...options.map(([value, label]) => h("option", { value }, label)));
      select.value = chosen;
      return select;
    };
    const modes = choice(quick.modes.map((one) => [one.id, one.name] as const), mode.id);
    const counts = Array.from({ length: quick.most_bots + 1 }, (_, count) => [String(count), String(count)] as const);
    const bots = choice(
      [...(quick.fits_map ? [["", app.text("missions.botsFit")] as const] : []), ...counts],
      String(quick.bots ?? ""),
    );
    const skill = choice(SKILLS.map((name, at) => [String(at), name] as const), String(quick.skill));
    const number = () =>
      h("input", { type: "number", min: "0", max: "999", placeholder: app.text("missions.asGame") }) as HTMLInputElement;
    const goal = number();
    const time = number();
    const ends = [field(app.text("missions.goal"), goal), field(app.text("missions.time"), time)];
    const mutators = h("input", { type: "checkbox", class: "tick" }) as HTMLInputElement;
    mutators.checked = quick.use_mutators;

    const search = h("input", {
      type: "search",
      class: "expert-search",
      placeholder: app.text("missions.search"),
      "aria-label": app.text("missions.search"),
      on: { input: () => draw() },
    }) as HTMLInputElement;
    const list = h("div", { class: "where-list where-grid" });
    const shown = () => {
      const wanted = search.value.trim().toLowerCase();
      return mode.maps.filter((map) => map.toLowerCase().includes(wanted));
    };
    const draw = () => {
      list.replaceChildren(
        ...shown().map((map) => {
          const one = button({ label: titleOf(map), small: true, onClick: () => pick(map) });
          one.setAttribute("aria-pressed", String(map === chosen));
          one.addEventListener("dblclick", () => begin(map));
          return one;
        }),
      );
    };
    let chosen = "";
    const titleOf = (map: string) => map.slice(map.indexOf("-") + 1);
    const chosenRow = h("div", { class: "where-chosen" });
    /** How it is played, as chosen above. */
    const told = () =>
      [
        mode.name,
        // "4 bots", but "Bots: as many as fit the map".
        /^\d+$/.test(bots.value) ? app.text("missions.withBots", { count: bots.value }) : `Bots: ${bots.selectedOptions[0]?.textContent ?? ""}`,
        skill.selectedOptions[0]?.textContent,
      ].filter(Boolean).join(" · ");
    const drawChosen = (picture: HTMLElement) =>
      chosenRow.replaceChildren(
        picture,
        h("div", {}, h("b", {}, titleOf(chosen)), h("span", { class: "note" }, told())),
        button({
          label: app.text("missions.start"),
          icon: "play",
          kind: "primary",
          disabled: !app.canPlay(game),
          onClick: () => begin(chosen),
        }),
      );
    /** Marks a map and shows it. Only the button starts it, or a double click. */
    const pick = (map: string) => {
      if (map !== chosen) {
        chosen = map;
        const entry: ModEntry = { name: titleOf(map), kind: "map", game, author: "", date: "", description: "", page: "" };
        drawChosen(modPicture(app, entry));
        // The archive has seen most maps, those of the game among them.
        void modsSearch({ game, kind: "map", words: map, offset: 0, limit: 10 }).then(
          ({ entries }) => {
            const seen = entries.find(({ name, picture }) => picture && name.toLowerCase() === map.toLowerCase());
            if (seen && chosen === map) drawChosen(modPicture(app, seen));
          },
          () => {},
        );
      }
      [...list.children].forEach((one, i) => one.setAttribute("aria-pressed", String(shown()[i] === map)));
    };
    body.addEventListener("change", () => {
      const said = chosenRow.querySelector(".note");
      if (said) said.textContent = told();
    });
    const take = () => {
      mode = quick.modes.find((one) => one.id === modes.value) ?? mode;
      goal.value = String(mode.goal ?? "");
      time.value = String(mode.time ?? "");
      for (const one of ends) one.hidden = !mode.ends;
      // The map of last time, unless another was chosen here since.
      const last = !chosen && quick.map && mode.maps.includes(quick.map) ? quick.map : mode.maps[0];
      if (!mode.maps.includes(chosen) && last) pick(last);
      draw();
    };
    modes.addEventListener("change", take);

    const count = (input: HTMLInputElement) =>
      input.value.trim() === "" ? null : Math.min(999, Math.max(0, Math.round(Number(input.value)) || 0));
    const begin = (map: string) => {
      // One at a time: while a game starts or runs, there is no other.
      if (!map || !app.canPlay(game)) return;
      const rules = {
        bots: bots.value === "" ? null : Number(bots.value),
        skill: Number(skill.value),
        goal: mode.ends ? count(goal) : null,
        time: mode.ends ? count(time) : null,
        mutators: mutators.checked,
      };
      close();
      void app.play(game, null, false, null, { map: { map, mode: mode.id, rules } });
    };
    body.append(
      h(
        "div",
        { class: "where-rules" },
        field(app.text("missions.mode"), modes),
        field(app.text("missions.bots"), bots),
        field(app.text("missions.skill"), skill),
        ...ends,
      ),
    );
    if (quick.mutators.length > 0) {
      const names = quick.mutators.join(", ");
      body.append(h("label", { class: "where-mutators" }, mutators, app.text("missions.mutators", { names })));
    }
    body.append(
      h(
        "div",
        { class: "where-tools" },
        search,
        button({
          label: app.text("missions.any"),
          icon: "quick",
          onClick: () => {
            const from = shown();
            const map = from[Math.floor(Math.random() * from.length)];
            if (!map) return;
            pick(map);
            [...list.children][from.indexOf(map)]?.scrollIntoView({ block: "nearest" });
          },
        }),
      ),
      list,
      chosenRow,
      // The later two keep their own settings where nobody else can read them.
      note(app.text(game === "ut3" || game === "ut4" ? "missions.keptNote" : "missions.mapsNote")),
    );
    take();
    list.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "nearest" });
  }
}
