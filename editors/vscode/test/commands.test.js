// "Idyll: Run Test" and "Idyll: Debug Function…", as the palette and the links
// run them. Run with `node --test` (no dependencies, no VS Code): what they
// ask of VS Code and of the language server is answered here, and what they
// would start is written down.

const { test, beforeEach } = require("node:test");
const assert = require("node:assert");
const Module = require("node:module");

const URI = "file:///p/src/Main.idl";
/// What was asked for or started, in order.
let calls;
/// The commands registered, by name.
let commands;
/// The file on screen, and whether the server runs.
let document;
let serving;

const uri = (text) => ({ fsPath: text.replace("file://", ""), toString: () => text });
const lens = (command, line, argument) => ({
  range: { start: { line, character: 0 }, end: { line, character: 9 } },
  command: { title: "", command, arguments: [{ uri: URI, ...argument }] },
});
const symbol = (name, from, to, children = []) => ({ name, range: { start: { line: from, character: 0 }, end: { line: to, character: 5 } }, children });

// 0 | @test             6 | helper : Int -> Int
// 1 | earlier : ..      7 | helper n =
// 2 | earlier u =       8 |   n
// 3 |   let a = 1      10 | answer : Int
// 4 |   in ()          11 | answer = 42
const LENSES = [
  lens("idyll.testFunction", 1, { test: "Main.earlier" }),
  lens("idyll.debugFunction", 1, { name: "earlier", signature: "() -> ()", params: ["u"] }),
  lens("idyll.debugFunction", 6, { name: "helper", signature: "Int -> Int", params: ["n"] }),
];
const SYMBOLS = [symbol("earlier", 0, 4), symbol("helper", 6, 8), symbol("answer", 10, 11)];

const client = {
  sendRequest: async (method, params) => {
    assert.deepStrictEqual(params, { textDocument: { uri: URI } });
    return { "textDocument/codeLens": LENSES, "textDocument/documentSymbol": SYMBOLS }[method];
  },
};

const said = (kind) => async (message) => void calls.push(`${kind}: ${message}`);
const vscode = {
  Uri: { parse: uri },
  Task: class {
    constructor(definition) {
      this.definition = definition;
    }
  },
  ProcessExecution: class {},
  TaskScope: {},
  TaskRevealKind: {},
  commands: {
    registerCommand: (name, run) => void (commands[name] = run),
    // (what is on screen: here, both kinds of link hidden)
    executeCommand: async () => [],
  },
  debug: {
    registerDebugConfigurationProvider: () => {},
    registerDebugAdapterDescriptorFactory: () => {},
    startDebugging: async (_, config) => void calls.push(`debug ${config.entry.function} ${config.entry.args.join(" ")}`),
  },
  tasks: { executeTask: async (task) => void calls.push(`test ${task.definition.test}`) },
  window: {
    showInformationMessage: said("information"),
    showErrorMessage: said("error"),
    showInputBox: async () => (calls.push("asked"), "3"),
  },
  workspace: {
    getConfiguration: () => ({ get: () => "/no/such/idyll" }),
    getWorkspaceFolder: () => undefined,
    get textDocuments() {
      return [document];
    },
  },
};

const load = Module._load;
Module._load = (name, ...rest) => (name === "vscode" ? vscode : load(name, ...rest));
const { registerTesting } = require("../src/testing");
const { registerDebugger } = require("../src/debug");
Module._load = load;

beforeEach(() => {
  calls = [];
  commands = {};
  serving = true;
  document = { uri: uri(URI), fileName: "/p/src/Main.idl", languageId: "idyll", isDirty: false, save: async () => (calls.push("saved"), true) };
  const context = { subscriptions: [], workspaceState: { get: (_, or) => or, update: async () => {} } };
  const running = () => (serving ? client : undefined);
  registerTesting(context, running);
  registerDebugger(context, running);
});

/// What `command` does from the palette, with the cursor on `line`.
async function at(line, command) {
  calls = [];
  vscode.window.activeTextEditor = { document, selection: { active: { line, character: 2 } } };
  await commands[command]();
  return calls;
}

test("Run Test runs the test the cursor is in, by its whole name, from its attribute to its last line", async () => {
  for (const line of [0, 1, 2, 3, 4]) assert.deepStrictEqual(await at(line, "idyll.testFunction"), ["test Main.earlier"], `line ${line}`);
});

test("Run Test runs nothing outside a test: in a function or a value after one, or between them", async () => {
  for (const line of [5, 6, 8, 9, 11, 12]) {
    const [message, ...rest] = await at(line, "idyll.testFunction");
    assert.match(message, /^information: No `@test` here to run\./, `line ${line}`);
    assert.deepStrictEqual(rest, []);
  }
});

test("Debug Function debugs the function the cursor is in, and nothing outside one", async () => {
  for (const line of [6, 7, 8]) assert.deepStrictEqual(await at(line, "idyll.debugFunction"), ["asked", "debug helper 3"], `line ${line}`);
  for (const line of [5, 11]) assert.match((await at(line, "idyll.debugFunction")).join(), /^information: No top-level function here/, `line ${line}`);
});

test("from the editor's menu, which hands a command the file, it is the cursor that says what to run", async () => {
  const menu = async (line, command) => {
    vscode.window.activeTextEditor = { document, selection: { active: { line, character: 2 } } };
    calls = [];
    await commands[command](document.uri);
    return calls;
  };
  assert.deepStrictEqual(await menu(3, "idyll.testFunction"), ["test Main.earlier"]);
  assert.match((await menu(7, "idyll.testFunction")).join(), /^information: No `@test` here to run\./);
  assert.deepStrictEqual(await menu(7, "idyll.debugFunction"), ["asked", "debug helper 3"]);
});

test("with no server running, the palette's commands say there is nothing to run", async () => {
  serving = false;
  assert.match((await at(3, "idyll.testFunction")).join(), /^information: No `@test` here to run\. \(Is the/);
  assert.match((await at(7, "idyll.debugFunction")).join(), /^information: No top-level function here/);
});

const links = {
  "idyll.testFunction": [{ uri: URI, test: "Main.earlier" }, ["test Main.earlier"]],
  "idyll.debugFunction": [{ uri: URI, name: "helper", signature: "Int -> Int", params: ["n"] }, ["asked", "debug helper 3"]],
};
for (const [command, [target, starts]] of Object.entries(links)) {
  test(`${command} from its link: what is on screen is saved first`, async () => {
    await commands[command](target);
    assert.deepStrictEqual(calls, starts, "nothing to save");
    calls = [];
    document.isDirty = true;
    await commands[command](target);
    assert.deepStrictEqual(calls, ["saved", ...starts]);
  });

  test(`${command}: a file that is not saved is not run as it was`, async () => {
    document.isDirty = true;
    document.save = async () => false;
    await commands[command](target);
    assert.deepStrictEqual(calls, ["error: Main.idl could not be saved, so nothing was run: what is on disk is not what is on screen."]);
    calls = [];
    document.save = async () => {
      throw new Error("disk full");
    };
    await commands[command](target);
    assert.deepStrictEqual(calls, ["error: Main.idl could not be saved (disk full), so nothing was run: what is on disk is not what is on screen."]);
  });
}
