// SPDX-License-Identifier: GPL-3.0-only

// Straight into a mission, without the films and menus before it.

import type { App } from "../app.ts";
import { css, h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

/** Where each mission starts, with the names and in the order of the game's
 *  own list of missions. The last two end the game and have no entry there;
 *  they have the names of their maps. */
const MISSIONS: Record<string, readonly (readonly [map: string, name: string])[]> = {
  unreal2: [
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
  ],
};

export const hasMissions = (game: string): boolean => game in MISSIONS;

export function askMission(app: App, game: string): void {
  const start = (map: string) => {
    close();
    void app.play(game, null, false, null, { map });
  };
  const grid = h(
    "div",
    { class: "find-buttons" },
    ...(MISSIONS[game] ?? []).map(([map, name], at) =>
      button({ label: `${at + 1}. ${name}`, small: true, onClick: () => start(map) }),
    ),
  );
  css(grid, { display: "grid", "grid-template-columns": "1fr 1fr" });
  const close = openDialog(
    app,
    app.text("missions.title"),
    h("p", { class: "lead" }, app.text("missions.lead")),
    grid,
    h("p", { class: "note" }, app.text("missions.note")),
  );
}
