// SPDX-License-Identifier: GPL-3.0-only

// Waits for a free place on a full server and says so when there is one.

import type { App } from "../app.ts";
import { visitServer } from "../core/commands.ts";
import { h } from "../design/dom.ts";
import { button } from "./controls.ts";
import { openDialog } from "./dialog.ts";

export interface Wanted {
  game: string;
  address: string;
  name: string;
}

const EVERY = 10_000;
let timer = 0;

/** Begins to watch a server, or stops watching with null. */
export function watchPlace(app: App, wanted: Wanted | null): void {
  clearInterval(timer);
  app.store.set({ wanted });
  if (!wanted) return;
  timer = window.setInterval(() => void look(app, wanted), EVERY);
}

async function look(app: App, wanted: Wanted): Promise<void> {
  if (app.state.playing !== null) return;
  let free = false;
  try {
    const { facts } = await visitServer(wanted.game, wanted.address);
    free = facts.players !== null && facts.max_players !== null && facts.players < facts.max_players;
  } catch {
    // Silent this time; the next question comes soon.
  }
  if (!free || app.state.wanted !== wanted) return;
  watchPlace(app, null);
  chime();
  const close = openDialog(
    app,
    app.text("place.title"),
    h("p", { class: "lead" }, app.text("place.free", { name: wanted.name })),
    h(
      "div",
      { class: "actions" },
      button({
        label: app.text("servers.join"),
        icon: "play",
        kind: "primary",
        disabled: !app.canVisit(wanted.game),
        onClick: () => {
          close();
          void app.play(wanted.game, wanted.address);
        },
      }),
      button({
        label: app.text("place.goOn"),
        onClick: () => {
          close();
          watchPlace(app, wanted);
        },
      }),
    ),
  );
}

/** Two soft tones, for whoever is looking at something else. */
function chime(): void {
  try {
    const audio = new AudioContext();
    [660, 990].forEach((pitch, i) => {
      const tone = audio.createOscillator();
      const volume = audio.createGain();
      const start = audio.currentTime + i * 0.16;
      tone.frequency.value = pitch;
      volume.gain.setValueAtTime(0, start);
      volume.gain.linearRampToValueAtTime(0.12, start + 0.02);
      volume.gain.exponentialRampToValueAtTime(0.0001, start + 0.5);
      tone.connect(volume).connect(audio.destination);
      tone.start(start);
      tone.stop(start + 0.55);
    });
    setTimeout(() => void audio.close(), 1500);
  } catch {
    // No sound, then.
  }
}
