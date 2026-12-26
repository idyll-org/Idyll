// What "Idyll: Run Test" and "Idyll: Debug Function…" share: finding what the
// cursor is in, and putting what is on screen on disk before it is built.

const path = require("path");
const vscode = require("vscode");

/// Of `lenses`, the one that runs `command` for the declaration `line` is in,
/// or `undefined`. `symbols` is the file's outline, whose ranges are of whole
/// declarations: attributes, signature and every equation.
function lensIn(lenses, symbols, line, command) {
  // The innermost declaration a line is in.
  const around = (at, among = symbols) => {
    const found = among.find((s) => s.range.start.line <= at && at <= s.range.end.line);
    return found && (around(at, found.children || []) || found);
  };
  const here = around(line);
  if (!here) return undefined;
  return lenses.find((l) => l.command && l.command.command === command && around(l.range.start.line) === here);
}

/// What the lens running `command` for the declaration under the cursor is
/// given. The language server is asked, not VS Code: VS Code would answer with
/// the links it shows, and a setting may hide those.
async function targetAtCursor(client, editor, command) {
  if (!client) return undefined;
  const textDocument = { uri: editor.document.uri.toString() };
  let lenses, symbols;
  try {
    [lenses, symbols] = await Promise.all([
      client.sendRequest("textDocument/codeLens", { textDocument }),
      client.sendRequest("textDocument/documentSymbol", { textDocument }),
    ]);
  } catch {
    return undefined;
  }
  const lens = lensIn(lenses || [], symbols || [], editor.selection.active.line, command);
  return lens && (lens.command.arguments || [])[0];
}

/// Save the file at `uri` if it is open with changes, since `idyll` builds
/// from disk. Answers whether what is on disk is now what is on screen; where
/// it is not, that has been said, and there is nothing to run.
async function saved(uri) {
  const doc = vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString());
  if (!doc || !doc.isDirty) return true;
  let why = "";
  try {
    if (await doc.save()) return true;
  } catch (err) {
    why = ` (${err && err.message ? err.message : err})`;
  }
  vscode.window.showErrorMessage(
    `${path.basename(uri.fsPath)} could not be saved${why}, so nothing was run: what is on disk is not what is on screen.`
  );
  return false;
}

module.exports = { lensIn, targetAtCursor, saved };
