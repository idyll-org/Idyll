// Each feature of the language server, asked for through VS Code's own
// commands -- so through vscode-languageclient and this extension's
// middleware, as a person's editor asks -- on the fixture package (the one
// idyll-driver/tests/lsp.rs drives over stdio, with the same expectations).
//
// Lines and columns are 0-based, as VS Code counts them.

const assert = require("assert");
const fs = require("fs");
const path = require("path");
const vscode = require("vscode");

const { Position, Range, Uri, WorkspaceEdit, commands, languages, window, workspace } = vscode;

const WS = process.env.IDYLL_E2E_WORKSPACE;
const mainUri = Uri.file(path.join(WS, "src", "Main.idl"));
const geoUri = Uri.file(path.join(WS, "src", "Geometry.idl"));
const MAIN = fs.readFileSync(mainUri.fsPath, "utf8");
const GEOMETRY = fs.readFileSync(geoUri.fsPath, "utf8");

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/// Ask `ask` again until `ok` holds of its answer, or the time is up; the
/// last answer either way.
async function until(ask, ok, ms = 60000) {
  const end = Date.now() + ms;
  let last;
  for (;;) {
    try {
      last = await ask();
    } catch (e) {
      last = e;
    }
    if (!(last instanceof Error) && ok(last)) return last;
    if (Date.now() > end) return last;
    await sleep(250);
  }
}

function show(what, value) {
  const text = JSON.stringify(
    value,
    (k, v) => (v instanceof Uri ? path.relative(WS, v.fsPath) || v.toString() : v instanceof Uint32Array ? Array.from(v) : v),
    0
  );
  console.log(`      ${what}: ${text.length > 600 ? text.slice(0, 600) + "…" : text}`);
}

const where = (r) => `${r.start.line}:${r.start.character}-${r.end.line}:${r.end.character}`;
const hoverText = (hs) =>
  (hs || []).flatMap((h) => h.contents).map((c) => (typeof c === "string" ? c : c.value)).join("\n");
const labelOf = (l) => (typeof l === "string" ? l : Array.isArray(l) ? l.map((p) => p.value).join("") : l.label);

async function doc(uri) {
  const d = await workspace.openTextDocument(uri);
  await window.showTextDocument(d, { preview: false });
  return d;
}

async function setText(d, text) {
  const e = new WorkspaceEdit();
  e.replace(d.uri, new Range(0, 0, d.lineCount, 0), text);
  assert.ok(await workspace.applyEdit(e), "the edit applies");
}

/// Put a file back as it was, on screen and on disk.
async function restore(d, text) {
  if (d.getText() !== text) await setText(d, text);
  if (d.isDirty) await d.save();
}

describe("Idyll language server, in VS Code", function () {
  let main;
  let geometry;

  before(async function () {
    this.timeout(300000);
    const ext = vscode.extensions.all.find((e) => e.packageJSON && e.packageJSON.name === "idyll");
    assert.ok(ext, "the extension under development is loaded");
    geometry = await doc(geoUri);
    main = await doc(mainUri);
    assert.strictEqual(main.languageId, "idyll");
    // (activation is on opening a `.idl`; the server answers once it has
    // checked the package)
    await until(() => ext.isActive, (a) => a === true, 30000);
    assert.ok(ext.isActive, "the extension activated on opening a .idl");
    const h = await until(
      () => commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(15, 22)),
      (hs) => hoverText(hs).length > 0,
      240000
    );
    assert.ok(hoverText(h).length > 0, "the language server answered a hover within 4 minutes");
  });

  afterEach(async function () {
    await restore(main, MAIN);
    await restore(geometry, GEOMETRY);
  });

  it("diagnostics: a mistake is shown where it is, and cleared once put right", async function () {
    const clean = languages.getDiagnostics(mainUri);
    show("Main, as written", clean);
    assert.deepStrictEqual(clean, []);

    await setText(geometry, GEOMETRY.replace("s * s", "s * nope"));
    const d = await until(() => languages.getDiagnostics(geoUri), (ds) => ds.length > 0);
    show("Geometry, with `nope`", d.map((x) => ({ message: x.message, range: where(x.range), severity: x.severity, source: x.source })));
    assert.strictEqual(d.length, 1);
    assert.strictEqual(d[0].message, "name not in scope: nope");
    assert.strictEqual(where(d[0].range), "3:13-3:17");
    assert.strictEqual(d[0].severity, vscode.DiagnosticSeverity.Error);
    assert.deepStrictEqual(languages.getDiagnostics(mainUri), [], "nothing said of Main");

    await setText(geometry, GEOMETRY);
    const cleared = await until(() => languages.getDiagnostics(geoUri), (ds) => ds.length === 0);
    show("Geometry, put right", cleared);
    assert.deepStrictEqual(cleared, []);
  });

  it("hover: the type, the module and the doc comment", async function () {
    const h = await commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(15, 22));
    show("hover on `area`", { text: hoverText(h), range: h[0] && h[0].range && where(h[0].range) });
    const text = hoverText(h);
    assert.ok(text.includes("area : Int -> Int"), text);
    assert.ok(text.includes("in `Geometry`"), text);
    assert.ok(text.includes("The area of a square."), text);
    assert.strictEqual(where(h[0].range), "15:21-15:25");

    const p = await commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(5, 11));
    show("hover on parameter `n`", hoverText(p));
    assert.ok(hoverText(p).includes("n : Int") && !hoverText(p).includes("Twice"), hoverText(p));

    const t = await commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(4, 10));
    show("hover on the type `Int`", hoverText(t));
    assert.ok(hoverText(t).includes("Int : Type"), hoverText(t));
  });

  it("definition: into another module, and into Std", async function () {
    const d = await commands.executeCommand("vscode.executeDefinitionProvider", mainUri, new Position(15, 22));
    const at = (l) => ({ uri: (l.uri || l.targetUri).fsPath, range: where(l.range || l.targetSelectionRange || l.targetRange) });
    show("definition of `area`", d.map(at));
    assert.strictEqual(d.length, 1);
    assert.strictEqual(at(d[0]).uri, geoUri.fsPath);
    assert.strictEqual(at(d[0]).range, "3:0-3:4");

    const s = await commands.executeCommand("vscode.executeDefinitionProvider", mainUri, new Position(8, 9));
    show("definition of `L.map`", s.map(at));
    assert.strictEqual(s.length, 1);
    const file = at(s[0]).uri;
    assert.ok(file.endsWith(path.join("Collections", "List.idl")), file);
    const line = (s[0].range || s[0].targetRange).start.line;
    const stdDoc = await workspace.openTextDocument(Uri.file(file));
    show("  the line there", stdDoc.lineAt(line).text);
    assert.ok(stdDoc.lineAt(line).text.startsWith("map"), stdDoc.lineAt(line).text);
  });

  it("references: every use, in each module", async function () {
    const r = await commands.executeCommand("vscode.executeReferenceProvider", geoUri, new Position(3, 1));
    const places = r.map((l) => `${path.basename(l.uri.fsPath)}:${l.range.start.line}`).sort();
    show("references to `area` (VS Code asks with includeDeclaration: true)", places);
    for (const want of ["Geometry.idl:2", "Main.idl:1", "Main.idl:12", "Main.idl:15"]) {
      assert.ok(places.includes(want), `${want} in ${places}`);
    }
  });

  it("document highlights: the uses in this file", async function () {
    const h = await commands.executeCommand("vscode.executeDocumentHighlights", mainUri, new Position(15, 22));
    const got = (h || []).map((x) => where(x.range));
    show("highlights of `area` in Main", got);
    assert.ok(got.includes("15:21-15:25") && got.includes("12:23-12:27"), got.join(", "));
  });

  it("rename: prepared, done everywhere, and refused when it cannot be", async function () {
    const p = await commands.executeCommand("vscode.prepareRename", mainUri, new Position(5, 2));
    show("prepareRename on `double`", p && { range: where(p.range), placeholder: p.placeholder });
    assert.strictEqual(p.placeholder, "double");

    const e = await commands.executeCommand("vscode.executeDocumentRenameProvider", mainUri, new Position(15, 22), "size");
    const counts = {};
    for (const [uri, edits] of e.entries()) counts[path.basename(uri.fsPath)] = edits.map((x) => `${where(x.range)}=${x.newText}`);
    show("rename `area` to `size`", counts);
    assert.strictEqual(counts["Geometry.idl"].length, 2);
    assert.strictEqual(counts["Main.idl"].length, 3);

    let refused;
    try {
      await commands.executeCommand("vscode.executeDocumentRenameProvider", mainUri, new Position(15, 22), "Size");
    } catch (err) {
      refused = err;
    }
    show("rename to `Size`", refused ? refused.message : "not refused");
    assert.ok(refused && /not a lower-case name/.test(refused.message), String(refused));

    let outside;
    try {
      await commands.executeCommand("vscode.prepareRename", mainUri, new Position(8, 9));
    } catch (err) {
      outside = err;
    }
    show("prepareRename on Std's `map`", outside ? outside.message : "not refused");
    assert.ok(outside && /outside the package/.test(outside.message), String(outside));
  });

  it("completion: locals first, then the file's own and the rest; a module's after its alias", async function () {
    const labels = (list) =>
      list.items
        .slice()
        .sort((a, b) => String(a.sortText || labelOf(a.label)).localeCompare(String(b.sortText || labelOf(b.label))))
        .map((i) => labelOf(i.label));

    await setText(main, MAIN.replace("let total = area 2 in ()", "let total = area 2 in to"));
    const c = await commands.executeCommand("vscode.executeCompletionItemProvider", mainUri, new Position(15, 24));
    const l = labels(c);
    show(`completion at \`to\` (${l.length} items)`, l.slice(0, 12));
    assert.deepStrictEqual(l.slice(0, 2), ["total", "u"]);
    for (const want of ["double", "area", "Just"]) assert.ok(l.includes(want), `${want} in ${l}`);

    await setText(main, MAIN.replace("L.map double", "L."));
    const m = await commands.executeCommand("vscode.executeCompletionItemProvider", mainUri, new Position(8, 8), ".");
    const ml = labels(m);
    show(`completion after \`L.\` (${ml.length} items)`, ml.slice(0, 12));
    assert.ok(ml.includes("map") && ml.includes("foldl"), ml.join(", "));
  });

  it("document symbols: the outline", async function () {
    const s = await commands.executeCommand("vscode.executeDocumentSymbolProvider", mainUri);
    show("outline of Main", s.map((x) => ({ name: x.name, kind: vscode.SymbolKind[x.kind], selection: where(x.selectionRange || x.location.range) })));
    assert.deepStrictEqual(s.map((x) => x.name), ["double", "all", "squares", "main"]);
    assert.strictEqual(where(s[0].selectionRange), "4:0-4:6");
  });

  it("semantic tokens: the legend and the tokens", async function () {
    const legend = await commands.executeCommand("vscode.provideDocumentSemanticTokensLegend", mainUri);
    const t = await commands.executeCommand("vscode.provideDocumentSemanticTokens", mainUri);
    assert.ok(legend && t, "a legend and tokens");
    const data = Array.from(t.data);
    const first = [];
    for (let i = 0, line = 0, col = 0; i < data.length && first.length < 8; i += 5) {
      line += data[i];
      col = data[i] === 0 ? col + data[i + 1] : data[i + 1];
      first.push(`${line}:${col} ${main.getText(new Range(line, col, line, col + data[i + 2]))}=${legend.tokenTypes[data[i + 3]]}`);
    }
    show(`semantic tokens (${data.length / 5} tokens), the first`, first);
    assert.strictEqual(data.length % 5, 0);
    assert.deepStrictEqual(data.slice(0, 5), [0, 0, 3, 10, 0]);
    assert.strictEqual(legend.tokenTypes[10], "keyword");
  });

  it("inlay hints: the types not written", async function () {
    const h = await commands.executeCommand("vscode.executeInlayHintProvider", mainUri, new Range(0, 0, 99, 0));
    const got = h.map((x) => [x.position.line, labelOf(x.label)]);
    show("inlay hints in Main", got);
    assert.deepStrictEqual(got, [[5, ": Int"], [12, ": ()"], [12, ": Bool"], [15, ": ()"], [15, ": Int"]]);
  });

  it("code lens: a Test lens above each @test; Debug lenses only where a debugger answers them", async function () {
    const lenses = await commands.executeCommand("vscode.executeCodeLensProvider", mainUri);
    show("code lenses in Main", lenses.map((x) => ({ at: where(x.range), title: x.command && x.command.title, command: x.command && x.command.command, args: x.command && x.command.arguments })));
    assert.ok(lenses.length >= 1);
    const tests = lenses.filter((l) => l.command.command === "idyll.testFunction");
    assert.strictEqual(tests.length, 1);
    assert.strictEqual(tests[0].command.arguments[0].test, "squares");
    assert.strictEqual(tests[0].range.start.line, 11);
    const debugs = lenses.filter((l) => l.command.command === "idyll.debugFunction");
    const debugger_ = (await commands.getCommands(true)).includes("idyll.debugFunction");
    show("  a debugger here", debugger_);
    if (debugger_) {
      assert.deepStrictEqual(debugs.map((l) => l.range.start.line), [4, 11, 14]);
      assert.deepStrictEqual(debugs[0].command.arguments[0].params, ["n"]);
    } else {
      assert.strictEqual(debugs.length, 0, "no Debug lens without a debugger to answer it");
    }
  });

  it("formatting: a file set out again", async function () {
    await setText(main, MAIN.replace("double n = n * 2", "double n   =   n * 2"));
    const edits = await commands.executeCommand("vscode.executeFormatDocumentProvider", mainUri, { tabSize: 2, insertSpaces: true });
    show("formatting edits", (edits || []).map((x) => ({ range: where(x.range), newText: x.newText.length > 60 ? `${x.newText.length} chars` : x.newText })));
    assert.ok(edits && edits.length > 0, "some edits");
    // only the line that changes (VS Code narrows the server's edit of it
    // further, to the characters)
    assert.ok(edits.every((x) => x.range.start.line === 5 && x.range.end.line <= 6), edits.map((x) => where(x.range)).join(", "));
    const e = new WorkspaceEdit();
    e.set(mainUri, edits);
    await workspace.applyEdit(e);
    assert.strictEqual(main.getText(), MAIN);
  });

  it("workspace symbols: by name across the package and Std, and by type", async function () {
    const s = await commands.executeCommand("vscode.executeWorkspaceSymbolProvider", "area");
    show("workspace symbols for `area`", (s || []).slice(0, 5).map((x) => ({ name: x.name, in: x.containerName, file: path.basename(x.location.uri.fsPath), at: where(x.location.range) })));
    assert.ok(s.some((x) => x.name === "area" && x.location.uri.fsPath === geoUri.fsPath && where(x.location.range) === "2:0-2:4"));
    const f = await commands.executeCommand("vscode.executeWorkspaceSymbolProvider", "foldl");
    show("workspace symbols for `foldl`", f.slice(0, 4).map((x) => `${x.containerName}.${x.name} ${path.basename(x.location.uri.fsPath)}:${x.location.range.start.line}`));
    assert.ok(f.some((x) => x.name === "foldl" && x.containerName === "Std.Collections.List" && x.location.uri.fsPath.endsWith("List.idl")));
    const t = await commands.executeCommand("vscode.executeWorkspaceSymbolProvider", "Int -> String");
    show("workspace symbols for `Int -> String`", t.slice(0, 5).map((x) => `${x.containerName}.${x.name}`));
    assert.ok(t.some((x) => ["showInt", "fromInt", "show"].includes(x.name)), t.map((x) => x.name).join(", "));
  });

  it("completion: after a pipe, in a use, and after a type", async function () {
    const labels = (list) =>
      list.items
        .slice()
        .sort((a, b) => String(a.sortText || labelOf(a.label)).localeCompare(String(b.sortText || labelOf(b.label))))
        .map((i) => labelOf(i.label));
    const head = "use Std.Collections.List (foldl, map)\nuse Geometry (area)\n\ndata Shape = Circle Int | Square Int\n\nxs : List Int\nxs = #[1, 2]\n\n";
    await setText(main, `${head}demo = xs |> fo`);
    const p = await commands.executeCommand("vscode.executeCompletionItemProvider", mainUri, new Position(8, 15));
    const pl = labels(p);
    show(`after \`xs |> fo\` (${pl.length} items)`, pl.slice(0, 8));
    assert.ok(pl.includes("foldl") && !pl.includes("area"), pl.join(", "));
    const foldl = p.items.find((i) => labelOf(i.label) === "foldl");
    show("  `foldl` replaces", where(foldl.range.inserting || foldl.range));
    assert.strictEqual(where(foldl.range.inserting || foldl.range), "8:13-8:15");
    await setText(main, `${head}demo = 3 |> `);
    const i = labels(await commands.executeCommand("vscode.executeCompletionItemProvider", mainUri, new Position(8, 12), " "));
    show("after `3 |> `", i.slice(0, 6));
    assert.ok(i.slice(0, 3).includes("area"), i.join(", "));
    await setText(main, `${head}demo = Shape.Ci`);
    const c = labels(await commands.executeCommand("vscode.executeCompletionItemProvider", mainUri, new Position(8, 15)));
    show("after `Shape.Ci`", c);
    assert.deepStrictEqual(c, ["Circle", "Square"]);
    await setText(main, "use Std.\n");
    const u = labels(await commands.executeCommand("vscode.executeCompletionItemProvider", mainUri, new Position(0, 8), "."));
    show("after `use Std.`", u.slice(0, 10));
    assert.ok(u.includes("Collections") && u.includes("Maybe"), u.join(", "));
  });

  it("inlay hints: a type in a hint is a link to its declaration", async function () {
    await setText(main, `${MAIN}\nmore : List Int -> Int\nmore xs = let m = L.map double xs in 0\n`);
    const h = await until(
      () => commands.executeCommand("vscode.executeInlayHintProvider", mainUri, new Range(17, 0, 19, 0)),
      (hs) => hs && hs.length >= 2
    );
    const m = h.find((x) => x.position.line === 18 && x.position.character === 15);
    show("the hint after `m`", m && m.label.map((p) => ({ value: p.value, at: p.location && `${path.basename(p.location.uri.fsPath)}:${p.location.range.start.line}` })));
    const list = m.label.find((p) => p.value === "List");
    assert.ok(list && list.location && list.location.uri.fsPath.endsWith(path.join("Collections", "List.idl")));
  });

  it("hover: nothing over a space or a comment", async function () {
    const a = await commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(2, 0));
    const b = await commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(3, 4));
    show("hovers over a blank line and a comment", [hoverText(a), hoverText(b)]);
    assert.strictEqual(hoverText(a), "");
    assert.strictEqual(hoverText(b), "");
  });

  /// "Idyll: Show IR" at a line and column of `d`: the text of the view it
  /// opens.
  async function showIr(d, line, character, ir) {
    const editor = await window.showTextDocument(d, { preview: false });
    editor.selection = new vscode.Selection(new Position(line, character), new Position(line, character));
    const name = `${path.basename(d.uri.path)}.${ir}`;
    await commands.executeCommand("idyll.showIr", ir);
    const view = await until(
      () => workspace.textDocuments.find((v) => v.uri.scheme === "idyll-ir" && v.uri.path.endsWith(name)),
      (v) => v && v.getText().length > 0,
      30000
    );
    const text = view && !(view instanceof Error) ? view.getText() : "";
    show(`${ir} of ${path.basename(d.uri.path)}:${line}`, text.split("\n").slice(0, 6).join(" ⏎ "));
    return text;
  }

  it("idyll/ir: Show IR gives the HIR, Core and Cut of a definition (Geometry's `area`) and the HIR of Main's `double`", async function () {
    for (const ir of ["hir", "core", "cut"]) {
      const text = await showIr(geometry, 3, 1, ir);
      assert.ok(text.length > 0 && !text.startsWith("-- no "), text);
      assert.ok(text.includes("area"), text);
    }
    const hir = await showIr(main, 5, 1, "hir");
    assert.ok(hir.includes("name: double#"), hir);
  });

  it("idyll/ir: the Cut of a definition in a module that uses a sibling module (Main's `double`)", async function () {
    const cut = await showIr(main, 5, 1, "cut");
    assert.ok(!cut.startsWith("-- no "), cut.split("\n").slice(0, 4).join("\n"));
    assert.ok(/^def .*double/m.test(cut), cut);
  });

  it("diagnostics: a @test of the wrong type is said, as `idyll test` says it", async function () {
    // (`squares : Bool`, which `idyll test` refuses: "a test has the wrong
    // type")
    await setText(main, MAIN.replace("squares : () -> ()\nsquares u = let fits = area 3 == 9 in ()", "squares : Bool\nsquares = area 3 == 9"));
    const d = await until(() => languages.getDiagnostics(mainUri), (ds) => ds.length > 0, 30000);
    show("Main's diagnostics", d.map((x) => ({ message: x.message, range: where(x.range) })));
    assert.ok(d.some((x) => /test has the wrong type/.test(x.message) && x.range.start.line === 12), "no diagnostic for `squares : Bool`");
  });

  it("idyll.testFunction: the Test lens runs `idyll test --exact` as a task, and it passes", async function () {
    if (!process.env.IDYLL_GLADE) {
      console.log("      skipped: no `glade` (Idyll's runtime) to run a test on; set IDYLL_GLADE");
      this.skip();
    }
    // (a test as `idyll test` takes one; same lines as the fixture's)
    await setText(main, MAIN.replace("squares : () -> ()\nsquares u = let fits = area 3 == 9 in ()", 'squares : () -> () ! Test\nsquares u = Std.Test.assertEq (area 3) 9 "nine"'));
    await main.save();
    const lenses = await until(
      () => commands.executeCommand("vscode.executeCodeLensProvider", mainUri),
      (ls) => ls && ls.length > 0,
      30000
    );
    const ended = new Promise((resolve) => {
      const sub = vscode.tasks.onDidEndTaskProcess((e) => {
        if (e.execution.task.definition.type === "idyll") {
          sub.dispose();
          resolve(e.exitCode);
        }
      });
    });
    const lens = lenses.find((l) => l.command.command === "idyll.testFunction");
    show("running", lens.command.arguments[0]);
    await commands.executeCommand(lens.command.command, ...lens.command.arguments);
    const code = await Promise.race([ended, sleep(240000).then(() => "timed out")]);
    show("`idyll test squares --exact`: exit code", code);
    assert.strictEqual(code, 0);
  });

  it("idyll.restartServer: the server comes back and answers again", async function () {
    await commands.executeCommand("idyll.restartServer");
    const h = await until(
      () => commands.executeCommand("vscode.executeHoverProvider", mainUri, new Position(15, 22)),
      (hs) => hoverText(hs).includes("area : Int -> Int"),
      120000
    );
    show("hover after restart", hoverText(h));
    assert.ok(hoverText(h).includes("area : Int -> Int"));
  });
});
