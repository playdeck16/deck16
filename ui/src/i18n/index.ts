// SPDX-License-Identifier: GPL-3.0-only

// All texts, dates and numbers in the user's language.

import type english from "./en.json";

/** Every text there is. One whose key ends in "@windows" or "@linux" says
 * there what the text of the key before it says elsewhere. */
type AnyKey = keyof typeof english;
export type TextKey = Exclude<AnyKey, `${string}@${string}`>;
export type Texts = Record<AnyKey, string>;

const LOADERS = {
  en: () => import("./en.json", { with: { type: "json" } }),
  de: () => import("./de.json", { with: { type: "json" } }),
  fr: () => import("./fr.json", { with: { type: "json" } }),
  es: () => import("./es.json", { with: { type: "json" } }),
  it: () => import("./it.json", { with: { type: "json" } }),
  pl: () => import("./pl.json", { with: { type: "json" } }),
} satisfies Record<string, () => Promise<{ default: Texts }>>;

export type Language = keyof typeof LOADERS;

/** Every language by its own name, in the order of the menus. */
export const LANGUAGES: readonly [Language, string][] = [
  ["en", "English"],
  ["de", "Deutsch"],
  ["fr", "Français"],
  ["es", "Español"],
  ["it", "Italiano"],
  ["pl", "Polski"],
];

/** The first wish there are texts for: "de-AT" is served by "de". */
export function pickLanguage(wishes: readonly (string | null | undefined)[]): Language {
  for (const wish of wishes) {
    const language = wish?.toLowerCase().split(/[-_]/)[0];
    if (language && Object.hasOwn(LOADERS, language)) return language as Language;
  }
  return "en";
}

export class Translator {
  readonly language: Language;
  readonly #texts: Texts;
  readonly #here: string;

  constructor(language: Language, texts: Texts, os = "") {
    this.language = language;
    this.#texts = texts;
    this.#here = `@${os}`;
  }

  text(key: TextKey, values: Record<string, string | number> = {}): string {
    const here = this.#texts[(key + this.#here) as AnyKey] ?? this.#texts[key];
    return here.replace(/\{(\w+)\}/g, (whole, name: string) =>
      Object.hasOwn(values, name) ? String(values[name]) : whole,
    );
  }

  /** The text for a code of the core, or undefined if there is none. */
  code(group: "error" | "note" | "reason", code: string, part = ""): string | undefined {
    const key = `${group}.${code}${part}`;
    return Object.hasOwn(this.#texts, key) ? this.#texts[key as TextKey] : undefined;
  }

  /** A size the way people read it: "99 MB". */
  size(bytes: number): string {
    const units = ["kilobyte", "megabyte", "gigabyte"] as const;
    let value = bytes / 1000;
    let unit = 0;
    while (value >= 1000 && unit < units.length - 1) {
      value /= 1000;
      unit += 1;
    }
    return new Intl.NumberFormat(this.language, {
      style: "unit",
      unit: units[unit]!,
      maximumFractionDigits: value < 10 ? 1 : 0,
    }).format(value);
  }

  /** A date from the catalog ("2025-11-11" or a full time stamp). */
  date(text: string): string {
    const date = new Date(text);
    if (Number.isNaN(date.getTime())) return text;
    return new Intl.DateTimeFormat(this.language, { dateStyle: "medium", timeZone: "UTC" }).format(
      date,
    );
  }
}

export async function loadLanguage(language: Language, os?: string): Promise<Translator> {
  return new Translator(language, (await LOADERS[language]()).default, os);
}
