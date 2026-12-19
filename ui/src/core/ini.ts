// SPDX-License-Identifier: GPL-3.0-only

// Finds what a settings file says differently from the one the game came
// with, and changes single lines of it.

export interface Difference {
  section: string;
  key: string;
  value: string;
  /** What a fresh game has there. */
  usual: string;
}

/**
 * The values by section and key. A key that is there more than once in a
 * section is a list, which cannot be compared line by line: left out.
 */
function valuesOf(text: string, lastCounts: boolean): Map<string, [string, string, string]> {
  const values = new Map<string, [string, string, string]>();
  const lists = new Set<string>();
  // In a text put together from several, each part may say it again.
  let part = new Set<string>();
  const parts = new Set<string>();
  let section = "";
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    const name = /^\[(.+)\]$/.exec(line)?.[1];
    if (name) {
      section = name;
      const id = name.toLowerCase();
      if (lastCounts && parts.has(id)) part = new Set([...part].filter((key) => !key.startsWith(`${id}\n`)));
      parts.add(id);
      continue;
    }
    const at = line.indexOf("=");
    if (at <= 0 || !section || /^[;#]/.test(line)) continue;
    const key = line.slice(0, at).trim();
    const id = `${section.toLowerCase()}\n${key.replace(/^[+.!-]/, "").toLowerCase()}`;
    if (part.has(id) || /^[+.!-]/.test(key)) lists.add(id);
    part.add(id);
    values.set(id, [section, key, line.slice(at + 1).trim()]);
  }
  for (const id of lists) values.delete(id);
  return values;
}

function same(a: string, b: string): boolean {
  if (a.toLowerCase() === b.toLowerCase()) return true;
  const [first, second] = [a, b].map((value) => value.replace(/(\d)f$/i, "$1"));
  return first !== "" && second !== "" && Number(first) === Number(second);
}

export function differences(text: string, usual: string): Difference[] {
  const before = valuesOf(usual, true);
  return [...valuesOf(text, false)].flatMap(([id, [section, key, value]]) => {
    const known = before.get(id);
    return known && !same(value, known[2]) ? [{ section, key, value, usual: known[2] }] : [];
  });
}

/** The text with one value changed where it stands. */
export function withLine(text: string, section: string, key: string, value: string): string {
  let inside = false;
  let done = false;
  return text
    .split("\n")
    .map((raw) => {
      const name = /^\s*\[(.+)\]\s*$/.exec(raw)?.[1];
      if (name) inside = name.toLowerCase() === section.toLowerCase();
      const at = raw.indexOf("=");
      if (done || !inside || at <= 0 || raw.slice(0, at).trim().toLowerCase() !== key.toLowerCase()) return raw;
      done = true;
      return raw.slice(0, at + 1) + value + (raw.endsWith("\r") ? "\r" : "");
    })
    .join("\n");
}
