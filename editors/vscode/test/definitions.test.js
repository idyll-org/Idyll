// Run with `node --test` (no dependencies, no VS Code).
const { test } = require("node:test");
const assert = require("node:assert");
const { definitions, parameters, splitArguments } = require("../src/definitions");

test("each top-level function gets a lens on its signature, with its parameters", () => {
  const text = [
    "-- double : Int -> Int is only a comment",
    "use Std.Console (printLines)",
    "",
    "double : (x : Int) -> Int",
    "double x = x + x",
    "",
    "limit : Int",
    "limit = 10",
    "",
    "{- greet : String -> String",
    "   is commented out -}",
    "greet : String -> Int -> String ! Console",
    "greet name n = name ++ showInt n",
    "",
    "data Shape : Type where",
    "  circle : Int -> Shape",
    "",
    "bump : {a : Type} -> Add a => (r : Ref a) -> (n : a) -> a ! Mut",
    "bump r n = r",
    "",
    "apply : (f : Int -> Int)",
    "  -> Int -> Int",
    "apply f x = f x",
    "",
    "main : () -> () ! Console",
    "main u = putStrLn (showInt (double 21))",
  ].join("\n");
  const found = definitions(text).map((d) => [d.name, d.line, d.params]);
  assert.deepEqual(found, [
    ["double", 3, ["x"]],
    ["greet", 11, ["String", "Int"]],
    ["bump", 17, ["r", "n"]],
    ["apply", 20, ["f", "Int"]],
    ["main", 24, ["()"]],
  ]);
});

test("implicit parameters and constraints are no parameters", () => {
  assert.deepEqual(parameters("{a b : Type} -> (default : b) -> (r : Result a b) -> b"), ["default", "r"]);
  assert.deepEqual(parameters("{a : Type} -> Show a => a -> String"), ["a"]);
});

test("typed arguments are split at the spaces between them", () => {
  assert.deepEqual(splitArguments('21 "a b" (Just 1) \'c\' True ()'), ["21", '"a b"', "(Just 1)", "'c'", "True", "()"]);
  assert.deepEqual(splitArguments('  -5   "say \\"hi\\""  '), ["-5", '"say \\"hi\\""']);
  assert.deepEqual(splitArguments("#[1, 2, 3] ' '"), ["#[1, 2, 3]", "' '"]);
  assert.deepEqual(splitArguments(""), []);
});
