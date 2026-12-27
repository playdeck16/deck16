// SPDX-License-Identifier: GPL-3.0-only

// A long list, found by name and cut into months.

/** Those whose name has every word of `wanted`, by month. They come and stay
 *  sorted by time. */
export function byMonth<T extends { name: string; time: number }>(
  demos: readonly T[], wanted: string, nameOf: (time: number) => string,
): [string, T[]][] {
  const words = wanted.toLowerCase().split(/\s+/).filter(Boolean);
  const months = new Map<string, T[]>();
  for (const demo of demos) {
    const name = demo.name.toLowerCase();
    if (!words.every((word) => name.includes(word))) continue;
    const month = nameOf(demo.time);
    const there = months.get(month);
    if (there) there.push(demo);
    else months.set(month, [demo]);
  }
  return [...months];
}
