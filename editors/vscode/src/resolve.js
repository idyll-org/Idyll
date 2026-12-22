// Finding an `idyll` that can run the language server and a test.
//
// Kept apart from `extension.js` because that file cannot be loaded outside VS
// Code (it requires the `vscode` module), and this is the part worth testing.
//
// Two ways to get it wrong:
//
//  1. **Not finding it.** A VS Code started from a desktop does not inherit
//     the shell's `PATH`. So the places an `idyll` is put are searched too:
//     `$IDYLL_HOME/bin` and `~/.idyll/bin`, where `idyllup` and
//     scripts/install.sh put it; and a checkout of the repository open in the
//     editor, whose driver cargo builds at `target/release/idyll`.
//
//  2. **Finding the wrong one.** An `idyll` with no `lsp` -- one older than
//     the Rust driver's server -- fails as a server that silently never
//     answers. So `PATH` is searched first, a program put
//     there being the one meant, and each candidate is asked whether it
//     serves before it is chosen. In a directory, `idyll-front` (what
//     install.sh once called front/'s) and `Idyll` are tried after `idyll`.

const cp = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

/// Where `idyll` might be, in the order worth trying.
///
/// A setting is a decision rather than a hint, so it is tried alone.
function candidates(configured, opts = {}) {
  if (configured && configured !== "idyll" && configured !== "Idyll") return [configured];

  const platform = opts.platform || process.platform;
  const home = opts.home || os.homedir();
  const env = opts.env || process.env;
  const folders = opts.folders || [];
  const suffix = platform === "win32" ? ".exe" : "";
  const names = ["idyll", "idyll-front", "Idyll"].map((n) => n + suffix);
  const sep = platform === "win32" ? ";" : ":";

  const dirs = [];
  // `PATH` first: what was put there is what was meant.
  const PATH = env.PATH || env.Path || "";
  for (const dir of PATH.split(sep)) {
    if (dir) dirs.push(dir);
  }
  // Then where an installer puts it, which a desktop editor's `PATH` may not
  // mention; `IDYLL_HOME` says where, if set.
  if (env.IDYLL_HOME) dirs.push(path.join(env.IDYLL_HOME, "bin"));
  dirs.push(path.join(home, ".idyll", "bin"));

  const out = [];
  for (const dir of dirs) {
    for (const name of names) out.push(path.join(dir, name));
  }
  // Then a checkout's own driver, built by cargo.
  for (const folder of folders) {
    out.push(path.join(folder, "target", "release", "idyll" + suffix));
  }

  // where names are not told apart by case, `Idyll` is `idyll` again
  const seen = new Set();
  return out.filter((c) => {
    const key = platform === "win32" ? c.toLowerCase() : c;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

function executable(p) {
  try {
    fs.accessSync(p, fs.constants.X_OK);
    return fs.statSync(p).isFile();
  } catch {
    return false;
  }
}

/// Does this build serve the language server, with the arguments it will be
/// started with? `vscode-languageclient` adds `--stdio` for a server on
/// standard input and output, so it is started just so, with nothing to read:
/// a server says goodbye (exit 0) when the editor has gone, and one that does
/// not take the arguments exits otherwise. (`--help` would be answered before
/// the arguments are looked at, by a build that then refuses `--stdio`.)
function speaksLsp(exe) {
  try {
    const r = cp.spawnSync(exe, ["lsp", "--stdio"], {
      timeout: 10000,
      windowsHide: true,
      input: "",
      stdio: ["pipe", "ignore", "ignore"],
    });
    return r.status === 0;
  } catch {
    return false;
  }
}

/// Choose what to run.
///
/// Answers `{ command, lsp, found }`:
///
/// * `command`: what to start, or `undefined` if nothing was found on disk
///   (the caller can still try the bare name, in case `PATH` finds it in a way
///   this cannot see);
/// * `lsp`: whether that build serves. `false` with a `command` set means only
///   a build without the server was found, which is worth saying;
/// * `found`: every candidate that exists, for saying so.
function pick(configured, opts = {}) {
  const exists = opts.exists || executable;
  const probe = opts.probe || speaksLsp;

  const found = candidates(configured, opts).filter((c) => path.isAbsolute(c) && exists(c));
  for (const c of found) {
    if (probe(c)) return { command: c, lsp: true, found };
  }
  return { command: found[0], lsp: false, found };
}

/// Does this `idyll` run one test by its whole name? An old one has no
/// `test`, or no `--exact`.
function speaksExactTest(exe) {
  try {
    const r = cp.spawnSync(exe, ["test", "--help"], { timeout: 5000, windowsHide: true, encoding: "utf8" });
    return r.status === 0 && /--exact/.test(r.stdout || "");
  } catch {
    return false;
  }
}

/// Choose the driver to run tests with, as `pick` chooses the server.
function pickDriver(configured, opts = {}) {
  const exists = opts.exists || executable;
  const probe = opts.probe || speaksExactTest;

  const found = candidates(configured, opts).filter((c) => path.isAbsolute(c) && exists(c));
  for (const c of found) {
    if (probe(c)) return { command: c, tests: true, found };
  }
  return { command: found[0], tests: false, found };
}

/// Does this `idyll` debug (`idyll dap`)? Started with nothing to read, one
/// that does ends at once, as a debugger does when its editor has gone, and
/// one older than it refuses the command.
function speaksDap(exe) {
  try {
    const r = cp.spawnSync(exe, ["dap"], { timeout: 10000, windowsHide: true, input: "", stdio: ["pipe", "ignore", "ignore"] });
    return r.status === 0;
  } catch {
    return false;
  }
}

module.exports = { candidates, pick, speaksLsp, pickDriver, speaksExactTest, speaksDap };
