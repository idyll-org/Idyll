// Run with `node --test` (no dependencies, no VS Code).
const { test } = require("node:test");
const assert = require("node:assert");
const { splitArguments } = require("../src/arguments");

test("typed arguments are split at the spaces between them", () => {
  assert.deepEqual(splitArguments('21 "a b" (Just 1) \'c\' True ()'), ["21", '"a b"', "(Just 1)", "'c'", "True", "()"]);
  assert.deepEqual(splitArguments('  -5   "say \\"hi\\""  '), ["-5", '"say \\"hi\\""']);
  assert.deepEqual(splitArguments("#[1, 2, 3] ' '"), ["#[1, 2, 3]", "' '"]);
  assert.deepEqual(splitArguments(""), []);
});
