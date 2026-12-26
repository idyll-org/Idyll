// Run with `node --test` (no dependencies, no VS Code).
//
// The colour themes the extension contributes: each is there, is JSON VS Code
// can read, says the name the manifest lists it under, and colours every kind
// of name `idyll lsp` sends.
const { test } = require("node:test");
const assert = require("node:assert");
const fs = require("fs");
const path = require("path");

const root = path.join(__dirname, "..");
const manifest = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
const themes = manifest.contributes.themes;

// What `TOKEN_TYPES` in idyll-driver/src/lsp/colours.rs lists.
const sent = [
  "namespace", "type", "interface", "typeParameter", "parameter", "variable", "property", "enumMember", "function",
  "method", "keyword", "comment", "string", "number", "operator", "decorator", "event", "macro", "boolean",
];

test("the manifest contributes Idyll Dark and Idyll Light", () => {
  assert.deepStrictEqual(themes.map((t) => t.label), ["Idyll Dark", "Idyll Light"]);
});

for (const t of themes) {
  test(`${t.label} is there and well formed`, () => {
    const file = path.join(root, t.path);
    const theme = JSON.parse(fs.readFileSync(file, "utf8"));
    assert.strictEqual(theme.name, t.label);
    assert.strictEqual(theme.type, t.uiTheme === "vs-dark" ? "dark" : "light");
    assert.strictEqual(theme.semanticHighlighting, true);
    for (const kind of sent) {
      assert.match(theme.semanticTokenColors[kind] ?? "", /^#[0-9A-Fa-f]{6}$/, `${kind} has a colour`);
    }
    const hex = /^#([0-9A-Fa-f]{6}|[0-9A-Fa-f]{8})$/;
    for (const [key, value] of Object.entries(theme.colors)) {
      assert.match(value, hex, `colors.${key}`);
    }
  });
}

test("the packaged files include the themes", () => {
  const ignore = fs.readFileSync(path.join(root, ".vscodeignore"), "utf8");
  assert.ok(!/^themes/m.test(ignore), ".vscodeignore leaves themes/ out");
});
