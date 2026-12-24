// End-to-end: the real VS Code, with this extension under development, on a
// small Idyll package, against the real language server (`idyll lsp`).
//
//   IDYLL_SERVER=/path/to/idyll xvfb-run -a npm run test:e2e
//
// `IDYLL_SERVER` is the `idyll` to serve; left unset, the checkout's own
// debug build (`target/debug/idyll`) is used. VS Code is downloaded into
// `.vscode-test/` on the first run (`VSCODE_VERSION` pins one;
// `VSCODE_PATH` names one already on disk instead). The
// fixture package (`fixture/`) is copied to a scratch directory, so the
// tests may edit it freely; `IDYLL_HOME` points into that scratch directory
// too, so nothing installed on the machine is read or written. Running a
// test from its lens needs Glade, Idyll's runtime: `IDYLL_GLADE`, or a
// `glade` on PATH or in ~/.idyll/bin (`scripts/install.sh --runtimes-only`
// installs one); without it that test is skipped.

const fs = require("fs");
const os = require("os");
const path = require("path");
const cp = require("child_process");
const crypto = require("crypto");
const { runTests, downloadAndUnzipVSCode } = require("@vscode/test-electron");

/// VS Code from Microsoft's apt repository, unpacked (not installed) into
/// `cache`: for a machine that reaches packages.microsoft.com but not
/// update.code.visualstudio.com, where @vscode/test-electron downloads from.
/// Linux x64 only; needs curl and dpkg-deb.
function fromAptRepository(cache) {
  const repo = "https://packages.microsoft.com/repos/code";
  const index = cp.execFileSync("curl", ["-fsSL", `${repo}/dists/stable/main/binary-amd64/Packages`], {
    encoding: "utf8",
    maxBuffer: 64 << 20,
  });
  let best;
  for (const block of index.split("\n\n")) {
    const field = (k) => (block.match(new RegExp(`^${k}: (.*)$`, "m")) || [])[1];
    if (field("Package") !== "code") continue;
    const version = field("Version");
    const key = version.split(/[.-]/).map(Number);
    const i = best ? key.findIndex((n, j) => n !== best.key[j]) : 0;
    if (!best || (i >= 0 && key[i] > best.key[i])) best = { key, version, file: field("Filename"), sha256: field("SHA256") };
  }
  if (!best) throw new Error("no `code` package in Microsoft's apt repository");
  const dir = path.join(cache, `vscode-linux-x64-deb-${best.version}`);
  const exe = path.join(dir, "usr", "share", "code", "code");
  if (fs.existsSync(exe)) return exe;
  const deb = path.join(cache, path.basename(best.file));
  console.log(`Downloading VS Code ${best.version} from ${repo}`);
  fs.mkdirSync(cache, { recursive: true });
  cp.execFileSync("curl", ["-fsSL", "-o", deb, `${repo}/${best.file}`], { stdio: "inherit" });
  const sum = crypto.createHash("sha256").update(fs.readFileSync(deb)).digest("hex");
  if (sum !== best.sha256) throw new Error(`${deb}: sha256 ${sum}, the repository says ${best.sha256}`);
  cp.execFileSync("dpkg-deb", ["-x", deb, dir], { stdio: "inherit" });
  fs.rmSync(deb);
  return exe;
}

/// The VS Code to run: `VSCODE_PATH` if set, else one downloaded by
/// @vscode/test-electron, else one from Microsoft's apt repository.
async function vscodeToRun(cache) {
  if (process.env.VSCODE_PATH) return process.env.VSCODE_PATH;
  try {
    return await downloadAndUnzipVSCode({ version: process.env.VSCODE_VERSION || "stable", cachePath: cache });
  } catch (err) {
    console.log(`(@vscode/test-electron could not download VS Code: ${err && err.message ? err.message : err})`);
    return fromAptRepository(cache);
  }
}

/// Glade, Idyll's runtime, for running a test: `IDYLL_GLADE`, or a `glade`
/// on PATH or where idyllup puts it. (`IDYLL_HOME` is pointed elsewhere
/// for the tests, so the driver would not find an installed one itself.)
function glade() {
  if (process.env.IDYLL_GLADE) return process.env.IDYLL_GLADE;
  const dirs = (process.env.PATH || "").split(path.delimiter).filter(Boolean);
  if (process.env.IDYLL_HOME) dirs.push(path.join(process.env.IDYLL_HOME, "bin"));
  dirs.push(path.join(os.homedir(), ".idyll", "bin"));
  const found = dirs.map((d) => path.join(d, "glade")).find((f) => fs.existsSync(f));
  return found || "";
}

async function main() {
  const extension = path.resolve(__dirname, "..", "..");
  const repo = path.resolve(extension, "..", "..");
  const server = path.resolve(process.env.IDYLL_SERVER || path.join(repo, "target", "debug", "idyll"));
  if (!fs.existsSync(server)) {
    console.error(`No language server at ${server}: build one (cargo build in idyll-driver) or set IDYLL_SERVER.`);
    process.exit(2);
  }

  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "idyll-vscode-e2e-"));
  const workspace = path.join(scratch, "Demo");
  fs.cpSync(process.env.PROBE_WS || path.join(__dirname, "fixture"), workspace, { recursive: true, filter: (s) => !/\/(target|node_modules|\.vscode-test|\.git)(\/|$)/.test(s) });
  fs.mkdirSync(path.join(workspace, ".vscode"), { recursive: true });
  fs.writeFileSync(
    path.join(workspace, ".vscode", "settings.json"),
    JSON.stringify(
      {
        "idyll.server.path": server,
        "idyll.driver.path": server,
        "idyll.trace.server": process.env.IDYLL_TRACE || "off",
        // (the tests format by asking; nothing is saved behind their back)
        "[idyll]": { "editor.formatOnSave": false },
        "files.autoSave": "off",
        "git.enabled": false,
        "extensions.ignoreRecommendations": true,
        "workbench.startupEditor": "none",
        "security.workspace.trust.enabled": false,
        // (nothing fetched that the tests do not need)
        "telemetry.telemetryLevel": "off",
        "update.mode": "none",
        "extensions.autoCheckUpdates": false,
        "extensions.autoUpdate": false,
        "workbench.enableExperiments": false,
        "chat.disableAIFeatures": true,
      },
      null,
      2
    )
  );

  const vscodeExecutablePath = await vscodeToRun(path.join(extension, ".vscode-test"));

  try {
    await runTests({
      vscodeExecutablePath,
      extensionDevelopmentPath: extension,
      extensionTestsPath: path.join(__dirname, "suite", "index.js"),
      extensionTestsEnv: {
        IDYLL_E2E_WORKSPACE: workspace,
        IDYLL_HOME: path.join(scratch, "home"),
        IDYLL_GLADE: glade(),
      },
      launchArgs: [
        workspace,
        "--disable-extensions",
        "--disable-workspace-trust",
        "--disable-gpu",
        "--no-sandbox",
        "--skip-welcome",
        "--skip-release-notes",
        "--user-data-dir",
        path.join(scratch, "user-data"),
        "--extensions-dir",
        path.join(scratch, "extensions"),
      ],
    });
  } catch (err) {
    console.error(`The end-to-end tests failed: ${err && err.message ? err.message : err}`);
    process.exitCode = 1;
  } finally {
    if (!process.env.IDYLL_E2E_KEEP) fs.rmSync(scratch, { recursive: true, force: true });
    else console.log(`kept ${scratch}`);
  }
}

main();
