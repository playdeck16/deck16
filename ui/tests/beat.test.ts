// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import test from "node:test";

import { BARS, Beat } from "../src/core/beat.ts";

const STEP = 48000 / 2048;
/** The same loudness at every pitch from `from` to `to` hertz. */
const sound = (decibels: number, from = 0, to = 24000) =>
  Float32Array.from({ length: 1024 }, (_, i) => (i * STEP >= from && i * STEP <= to ? decibels : -Infinity));
const hear = (beat: Beat, spectrum: Float32Array, seconds: number) => {
  for (let at = 0; at < seconds; at += 1 / 60) beat.hear(spectrum, STEP, 1 / 60);
};

test("the bars stay down in silence", () => {
  const beat = new Beat();
  hear(beat, sound(-Infinity), 1);
  assert.deepEqual(beat.bars, Array(BARS).fill(0));
});

test("a drum moves only the first bar", () => {
  const beat = new Beat();
  hear(beat, sound(-30, 50, 120), 0.2);
  assert.ok(beat.bars[0]! > 0.9);
  assert.deepEqual(beat.bars.slice(1), Array(BARS - 1).fill(0));
});

test("a beat stands out of what sounds on, however loud the music is", () => {
  for (const loud of [-20, -50]) {
    const beat = new Beat();
    hear(beat, sound(loud), 0.1);
    const up = beat.bars[1]!;
    hear(beat, sound(loud - 15), 0.4);
    const down = beat.bars[1]!;
    hear(beat, sound(loud), 0.1);
    assert.ok(up > 0.9 && down < 0.35 && beat.bars[1]! > 0.9, `${loud}: ${up} ${down} ${beat.bars[1]}`);
  }
});

test("quieter music fills the bars again after a while", () => {
  const beat = new Beat();
  hear(beat, sound(-20), 0.5);
  hear(beat, sound(-40), 0.5);
  assert.ok(beat.bars[2]! < 0.1);
  hear(beat, sound(-40), 5);
  assert.ok(beat.bars[2]! > 0.8);
});
