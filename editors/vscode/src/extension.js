// The VS Code client: it starts `idyll lsp`, where an `idyll` serves one, and
// lets the server do the work.
//
// The Rust driver serves it (idyll-driver/src/lsp, docs/EDITOR.md). Where the
// `idyll` found is older than that and does not answer `idyll lsp`, nothing
// is started and nothing is said: the extension highlights.
//
// The test runner (`testing.js`) and the IR view (`ir.js`) are beside it.
// Everything else the extension contributes is declarative -- the language
// id, the TextMate grammar and the indentation rules in `package.json` and
// `language-configuration.json`. Those apply as soon as a `.idl` file opens,
// with or without the server. A literate file (`.lidl`) is Markdown with
// Idyll cells: its grammar is Markdown's with Idyll's inside each cell, and
// the server colours, checks and answers about the cells.

const { workspace, window, commands } = require("vscode");
const { LanguageClient, TransportKind } = require("vscode-languageclient/node");
const { pick } = require("./resolve");
const { registerTesting } = require("./testing");
const { registerIr } = require("./ir");
const { registerDebugger } = require("./debug");
const { IDS } = require("./languages");

let client;

function start() {
  const configured = workspace.getConfiguration("idyll").get("server.path");
  // (a checkout's own build is a program of the folder's, and asking
  // whether it serves runs it: only in a workspace that is trusted)
  const folders = workspace.isTrusted ? (workspace.workspaceFolders || []).map((f) => f.uri.fsPath) : [];
  const { command, lsp } = pick(configured, { folders });
  // (no `idyll` that serves: highlighting only, and nothing to warn of)
  if (!command || !lsp) return Promise.resolve();
  const serverOptions = {
    run: { command, args: ["lsp"], transport: TransportKind.stdio },
    debug: { command, args: ["lsp"], transport: TransportKind.stdio },
  };
  const clientOptions = {
    // (a literate file, `.lidl`, too: the server reads its code cells)
    documentSelector: IDS.map((language) => ({ scheme: "file", language })),
    // A sibling module, a manifest or the lockfile a build writes: told to
    // the server when one changes on disk.
    synchronize: {
      fileEvents: workspace.createFileSystemWatcher("**/{*.idl,*.lidl,Idyll.toml,Idyll.lock,idyll.lock}"),
    },
    outputChannelName: "Idyll Language Server",
    middleware: {
      // The "Test" lens above each `@test` and the "Debug" lens above each
      // function, each unless its setting turns it off; and "Debug" only
      // where something here debugs (the command is the debugger's).
      provideCodeLenses: async (document, token, next) => {
        const config = workspace.getConfiguration("idyll");
        const lenses = (await next(document, token)) || [];
        const debugs = config.get("debug.codeLens", true) && (await commands.getCommands(true)).includes("idyll.debugFunction");
        return lenses.filter((lens) => {
          const command = lens.command && lens.command.command;
          if (command === "idyll.testFunction") return config.get("test.codeLens", true);
          if (command === "idyll.debugFunction") return debugs;
          return true;
        });
      },
      // The types after parameters and `let`s, unless their setting turns
      // them off.
      provideInlayHints: async (document, range, token, next) => {
        if (!workspace.getConfiguration("idyll").get("inlayHints.enabled", true)) return [];
        return (await next(document, range, token)) || [];
      },
    },
  };
  client = new LanguageClient("idyll", "Idyll Language Server", serverOptions, clientOptions);
  return client.start().catch((err) => {
    window
      .showErrorMessage(
        `Could not start the Idyll language server (\`${command} lsp\`): ${err.message}. ` +
          "Install it (`idyllup install`) or set `idyll.server.path` to it. Syntax highlighting " +
          "works without it.",
        "Open Settings"
      )
      .then((choice) => {
        if (choice === "Open Settings") {
          commands.executeCommand("workbench.action.openSettings", "idyll.server.path");
        }
      });
  });
}

async function stop() {
  if (!client) return;
  // `stop()` throws on a client that never started, which is just when a
  // restart is wanted.
  try {
    await client.stop();
  } catch {
    // nothing to stop
  }
  client = undefined;
}

function activate(context) {
  start();
  const running = () => (client && client.isRunning && client.isRunning() ? client : undefined);
  registerTesting(context, running);
  registerDebugger(context, running);
  registerIr(context, running);
  context.subscriptions.push(
    commands.registerCommand("idyll.restartServer", async () => {
      await stop();
      await start();
      if (client && client.isRunning && client.isRunning()) {
        window.showInformationMessage("Idyll language server restarted.");
      }
    })
  );
  context.subscriptions.push(
    workspace.onDidChangeConfiguration(async (e) => {
      if (e.affectsConfiguration("idyll.server.path")) {
        await stop();
        await start();
      }
    })
  );
}

function deactivate() {
  return stop();
}

module.exports = { activate, deactivate };
