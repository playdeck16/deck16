// SPDX-License-Identifier: GPL-3.0-only

// Takes the place of src/core/bridge.ts in `npm run preview-browser`: shows
// the interface in a normal browser, with answers recorded from the core.
// Never part of the app. Extra words in the address change the answers:
// ?os=linux, ?test, ?no-art, ?fail, ?damaged, ?lang=pl, ?page=settings

import type { Settings, Start } from "../src/core/types.ts";
import recorded from "./start.json" with { type: "json" };

const wishes = new URLSearchParams(location.search);
const pictures = Object.keys(import.meta.glob("../../assets/app-art/**/*.{jpg,webp}")).map((path) =>
  path.replace("../../assets/app-art/", ""),
);
const start = recorded as unknown as Start;
const settings: Settings = {
  version: 1,
  language: wishes.get("lang"),
  interface: wishes.has("last") ? { "start-screen": "last", "last-game": wishes.get("last") } : {},
};

export async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  console.info("call", command, args);
  switch (command) {
    case "start": {
      if (wishes.has("fail")) {
        throw { code: "no-usable-catalog", message: "recorded failure", details: ["first", "second"] };
      }
      const os = (wishes.get("os") ?? start.build.os) as Start["build"]["os"];
      return {
        ...start,
        build: { ...start.build, os, accepts_test_key: wishes.has("test") },
        machine: { ...start.machine, os },
        settings,
        art: wishes.has("no-art") ? [] : pictures,
        ...(wishes.has("damaged") && {
          settings_problem: { code: "settings-damaged", message: "recorded problem" },
        }),
      } as T;
    }
    case "set_setting":
      return settings as T;
    case "diagnostics_report":
      return recorded as T;
    case "third_party_licenses":
      return "Recorded list of licenses\n".repeat(80) as T;
    default:
      return undefined as T;
  }
}

export const artAddress = (name: string): string => `/${name}`;
