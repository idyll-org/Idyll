// Debugging: VS Code's side of `idyll dap`.
//
// The adapter does the work -- building the program to be debugged, handing
// it to Glade's debugger, which runs it and answers every question about
// stacks and variables -- and speaks the Debug Adapter Protocol over stdio.
// What is left here is telling VS Code how to start it, making F5 do
// something sensible before anyone has written a `launch.json`, and the
// "Debug" link above each top-level function, which debugs that function
// alone with arguments typed in.

const path = require("path");
const vscode = require("vscode");
const { pick, speaksDap } = require("./resolve");
const { packageRoot } = require("./testing");
const { definitions, splitArguments } = require("./definitions");

class ConfigurationProvider {
  /// Fill in a launch when there is no `launch.json`, from the open file:
  /// its package, or the file alone where it is in none.
  resolveDebugConfiguration(_folder, config) {
    if (!config.type && !config.request && !config.name) {
      const editor = vscode.window.activeTextEditor;
      if (editor && editor.document.languageId === "idyll") {
        const file = editor.document.fileName;
        config.type = "idyll";
        config.request = "launch";
        config.name = "Debug Idyll";
        config.program = packageRoot(file) || file;
      }
    }
    if (!config.program && !config.cwd && !(vscode.workspace.workspaceFolders || []).length) {
      return vscode.window
        .showInformationMessage("Open an Idyll file to debug it, or add an `idyll` launch configuration naming a `program`.")
        .then(() => undefined);
    }
    return config;
  }
}

class AdapterFactory {
  createDebugAdapterDescriptor() {
    const configured = vscode.workspace.getConfiguration("idyll").get("driver.path");
    const { command, lsp: speaks, found } = pick(configured, { probe: speaksDap });
    if (command && !speaks) {
      vscode.window.showErrorMessage(
        `\`${command}\` has no \`idyll dap\` -- it is from before the debugger. ` +
          "Install a newer one (`idyllup install`), or set `idyll.driver.path` to it."
      );
    } else if (!command && found.length === 0) {
      vscode.window.showWarningMessage(
        "Found no `idyll` to debug with; trying `idyll` on the PATH. Set `idyll.driver.path` if that fails."
      );
    }
    return new vscode.DebugAdapterExecutable(command || configured || "idyll", ["dap"]);
  }
}

/// The "Debug" link above each top-level function of an Idyll file.
class Lenses {
  constructor() {
    this.changed = new vscode.EventEmitter();
    this.onDidChangeCodeLenses = this.changed.event;
  }

  provideCodeLenses(document) {
    if (!vscode.workspace.getConfiguration("idyll").get("debug.codeLens", true)) return [];
    return definitions(document.getText()).map((d) => {
      const range = new vscode.Range(d.line, 0, d.line, d.name.length);
      return new vscode.CodeLens(range, {
        title: "▶ Debug",
        tooltip: `Debug ${d.name}, called with arguments you type`,
        command: "idyll.debugFunction",
        arguments: [{ uri: document.uri.toString(), name: d.name, signature: d.signature, params: d.params }],
      });
    });
  }
}

/// The lens of `command` nearest above the cursor, as its argument.
async function lensAtCursor(editor, command) {
  const lenses = (await vscode.commands.executeCommand("vscode.executeCodeLensProvider", editor.document.uri)) || [];
  const line = editor.selection.active.line;
  let best;
  let bestLine = -1;
  for (const lens of lenses) {
    const cmd = lens.command;
    if (!cmd || cmd.command !== command || !cmd.arguments) continue;
    if (lens.range.start.line <= line && lens.range.start.line > bestLine) {
      best = cmd.arguments[0];
      bestLine = lens.range.start.line;
    }
  }
  return best;
}

/// Ask for arguments, then debug one function: the "Debug" lens above it,
/// or "Idyll: Debug Function…" on the one under the cursor.
async function debugFunction(context, target) {
  if (!target) {
    const editor = vscode.window.activeTextEditor;
    if (!editor || editor.document.languageId !== "idyll") {
      return vscode.window.showInformationMessage("Put the cursor in an Idyll function to debug it.");
    }
    target = await lensAtCursor(editor, "idyll.debugFunction");
    if (!target) return vscode.window.showInformationMessage("No top-level function here to debug.");
  }

  const uri = vscode.Uri.parse(target.uri);
  const file = uri.fsPath;
  const doc = vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString());
  // `idyll dap` builds from disk, so what is on screen has to be there.
  if (doc && doc.isDirty) await doc.save();

  const key = `idyll.debugArguments:${file}#${target.name}`;
  const params = target.params || [];
  const typed = await vscode.window.showInputBox({
    title: `Debug ${target.name}`,
    prompt: `${target.name} : ${target.signature}`,
    placeHolder:
      params.length === 1
        ? `${params[0]}, as Idyll writes it: 42, "text", 'c', True, ()`
        : `${params.join(" ")}, as Idyll writes them, e.g. 42 "text" True`,
    value: context.workspaceState.get(key, params.length === 1 && /^\(\s*\)/.test(target.signature) ? "()" : ""),
    ignoreFocusOut: true,
  });
  if (typed === undefined) return;
  await context.workspaceState.update(key, typed);

  const folder = vscode.workspace.getWorkspaceFolder(uri);
  const root = packageRoot(file);
  return vscode.debug.startDebugging(folder, {
    type: "idyll",
    request: "launch",
    name: `Debug ${target.name}`,
    program: root || file,
    cwd: root || path.dirname(file),
    stopOnEntry: true,
    entry: { function: target.name, args: splitArguments(typed), file },
  });
}

function registerDebugger(context) {
  const lenses = new Lenses();
  context.subscriptions.push(
    vscode.debug.registerDebugConfigurationProvider("idyll", new ConfigurationProvider()),
    vscode.debug.registerDebugAdapterDescriptorFactory("idyll", new AdapterFactory()),
    vscode.languages.registerCodeLensProvider({ language: "idyll", scheme: "file" }, lenses),
    vscode.commands.registerCommand("idyll.debugFunction", (target) => debugFunction(context, target)),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("idyll.debug.codeLens")) lenses.changed.fire();
    })
  );
}

module.exports = { registerDebugger };
