// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import { differences, withLine } from "../src/core/ini.ts";

const USUAL = "[Engine.Engine]\r\nRate=30\r\nFull=True\r\nPaths=a\r\nPaths=b\r\n[Other]\r\nRate=1\r\n";

test("only what differs from a fresh game is found, lists left alone", () => {
  const now = "[Engine.Engine]\r\nRate=60.0\r\nFull=true\r\nPaths=c\r\nPaths=d\r\nNew=1\r\n[other]\r\nrate=1.000\r\n";
  assert.deepEqual(differences(now, USUAL), [
    { section: "Engine.Engine", key: "Rate", value: "60.0", usual: "30" },
  ]);
});

test("of a text with what it is based on, the last word counts", () => {
  const usual = `[A]\nx=1\ny=1\n\n[A]\nx=2\n+Paths=q\n`;
  assert.deepEqual(differences("[A]\nx=1\ny=1\nPaths=z\n", usual), [
    { section: "A", key: "x", value: "1", usual: "2" },
  ]);
});

test("a line is changed where it stands and keeps its ending", () => {
  assert.equal(withLine(USUAL, "other", "RATE", "5"), USUAL.replace("Rate=1\r\n", "Rate=5\r\n"));
  assert.equal(withLine(USUAL, "none", "Rate", "5"), USUAL);
});
