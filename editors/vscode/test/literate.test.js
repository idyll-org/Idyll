// Run with `node --test` (no dependencies, no VS Code).
//
// Literate Idyll (`.lidl`): the manifest gives it a language of its own, with
// a grammar that is Markdown's and Idyll's inside each cell, served by the
// language server as `.idl` is; and the grammar's cell is the fence the
// compiler takes for one (compiler/idyllic/src/literate.rs).
const { test } = require("node:test");
const assert = require("node:assert");
const fs = require("fs");
const path = require("path");

const root = path.join(__dirname, "..");
const manifest = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
const contributes = manifest.contributes;
const { IDS } = require("../src/languages");

test("`.lidl` is literate Idyll, with its grammar and its configuration", () => {
  const language = contributes.languages.find((l) => l.id === "literate-idyll");
  assert.deepStrictEqual(language.extensions, [".lidl"]);
  assert.ok(fs.existsSync(path.join(root, language.configuration)));
  const grammar = contributes.grammars.find((g) => g.language === "literate-idyll");
  assert.strictEqual(grammar.embeddedLanguages["meta.embedded.block.idyll"], "idyll");
  const read = JSON.parse(fs.readFileSync(path.join(root, grammar.path), "utf8"));
  assert.strictEqual(read.scopeName, grammar.scopeName);
});

test("everything Idyll's is literate Idyll's too", () => {
  assert.deepStrictEqual(IDS, ["idyll", "literate-idyll"]);
  assert.ok(contributes.breakpoints.some((b) => b.language === "literate-idyll"));
  assert.ok(contributes.debuggers[0].languages.includes("literate-idyll"));
  assert.ok(contributes.configurationDefaults["[literate-idyll]"]["editor.formatOnSave"]);
  for (const c of contributes.commands.filter((c) => c.enablement)) {
    assert.match(c.enablement, /editorLangId == literate-idyll/, c.command);
  }
});

test("a cell is a fence at column 0 whose info string starts with `idyll`", () => {
  const grammar = JSON.parse(fs.readFileSync(path.join(root, "syntaxes/literate-idyll.tmLanguage.json"), "utf8"));
  const begin = new RegExp(grammar.repository.cell.begin);
  for (const fence of ["```idyll", "```idyll eval id=slow", "~~~ idyll skip", "````idyll"]) {
    assert.ok(begin.test(fence), fence);
  }
  for (const fence of ["```python", "  ```idyll", "```idyllic", "text ```idyll"]) {
    assert.ok(!begin.test(fence), fence);
  }
  assert.strictEqual(begin.exec("```idyll eval timeout=60s")[4], "eval");
});
