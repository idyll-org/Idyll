// Running one test: the "Test" lens above a `@test`, and "Idyll: Run Test" on
// the one under the cursor.
//
// It runs `idyll test` itself, as a task, rather than anything of its own. So
// a test run from here is the same build and the same output as the command
// line -- and whatever the runner learns to do later, this does too without
// being told.

const fs = require("fs");
const path = require("path");
const vscode = require("vscode");
const { pickDriver } = require("./resolve");
const { isIdyll } = require("./languages");
const { targetAtCursor, saved } = require("./targets");

/// The package a file is in: the nearest directory above it with an
/// `Idyll.toml`.
function packageRoot(file) {
  let dir = path.dirname(file);
  for (;;) {
    if (fs.existsSync(path.join(dir, "Idyll.toml"))) return dir;
    const up = path.dirname(dir);
    if (up === dir) return undefined;
    dir = up;
  }
}

async function testFunction(running, target) {
  // (from the editor's menu it is the file, and the cursor says which)
  if (!target || !target.test) {
    const editor = vscode.window.activeTextEditor;
    if (!editor || !isIdyll(editor.document)) {
      return vscode.window.showInformationMessage("Put the cursor in an Idyll `@test` to run it.");
    }
    target = await targetAtCursor(running(), editor, "idyll.testFunction");
    if (!target) {
      return vscode.window.showInformationMessage(
        "No `@test` here to run. (Is the Idyll language server running?)"
      );
    }
  }

  const uri = vscode.Uri.parse(target.uri);
  const file = uri.fsPath;
  if (!(await saved(uri))) return;

  const configured = vscode.workspace.getConfiguration("idyll").get("driver.path");
  const { command, tests } = pickDriver(configured);
  if (command && !tests) {
    return vscode.window.showErrorMessage(
      `\`${command}\` cannot run a single test: it has no \`idyll test --exact\`. ` +
        "Install a newer one (`idyllup install`), or set `idyll.driver.path` to it."
    );
  }

  // The whole package, not the file: a test that `use`s a sibling module only
  // builds as part of it. `--exact` on the whole name, because a bare name is
  // a substring match -- `parse` would run `parseInt` too -- and two modules
  // may each declare a test with the same name.
  const root = packageRoot(file);
  const task = new vscode.Task(
    { type: "idyll", test: target.test },
    vscode.workspace.getWorkspaceFolder(uri) || vscode.TaskScope.Workspace,
    `test ${target.test}`,
    "idyll",
    new vscode.ProcessExecution(
      command || configured || "idyll",
      ["test", target.test, "--exact", "--path", root || file],
      { cwd: root || path.dirname(file) }
    ),
    []
  );
  task.presentationOptions = {
    reveal: vscode.TaskRevealKind.Always,
    clear: true,
    showReuseMessage: false,
  };
  return vscode.tasks.executeTask(task);
}

/// `running` answers the language client, while its server runs.
function registerTesting(context, running) {
  context.subscriptions.push(
    vscode.commands.registerCommand("idyll.testFunction", (target) => testFunction(running, target))
  );
}

module.exports = { registerTesting, packageRoot };
