// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { test } from "node:test";

import { readFineCode, writeFineCode, type SharedFine } from "../src/core/fine-code.ts";

test("exact choices survive being handed on as a code", () => {
  const all: SharedFine = {
    game: "ut2004",
    mouse: { turn: 34.5, straight: true },
    choice: { view: 106, pace: "free", slowLine: false },
  };
  assert.equal(writeFineCode(all), "D16-ut2004-34.5-106-f-3");
  assert.deepEqual(readFineCode(` ${writeFineCode(all)} `), all);
  const none: SharedFine = {
    game: "ut99", mouse: { turn: null, straight: false }, choice: { view: null, pace: null, slowLine: true },
  };
  assert.deepEqual(readFineCode(writeFineCode(none)), none);
});

test("anything else is no code", () => {
  for (const text of ["", "D16", "D16-ut99-1-2-z-0", "D16-../x-1-2-s-0", "{}", "D16-ut99-1-2-s-9"])
    assert.equal(readFineCode(text), null, text);
});
