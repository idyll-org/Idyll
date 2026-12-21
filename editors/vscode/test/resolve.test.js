// Run with `node --test` (no dependencies, no VS Code).
const { test } = require("node:test");
const assert = require("node:assert");
const path = require("path");
const { candidates, pick, pickDriver } = require("../src/resolve");

// Built with `path.join`, like the code under test: these tests pretend to be
// other platforms but run on this one, so the separator is the host's.
const HOME = "/home/u";
const names = ["idyll", "idyll-front", "Idyll"];
const inDir = (dir) => names.map((n) => path.join(dir, n));
const meadowup = path.join(HOME, ".meadow", "bin", "idyll");
const installed = path.join(HOME, ".idyll", "bin", "idyll");
const onPath = path.join("/usr/local/bin", "idyll");
const oldOnPath = path.join("/usr/local/bin", "idyll-front");
const checkout = path.join("/src/idyll", "target", "release", "idyll");

/// A fixed environment, so the tests do not depend on the machine.
const env = (extra = {}) => ({ PATH: "/usr/local/bin:/usr/bin", ...extra });
const opts = (extra = {}) => ({ home: HOME, platform: "linux", env: env(), ...extra });

test("a setting is tried alone", () => {
  assert.deepEqual(candidates("/opt/Idyll", opts()), ["/opt/Idyll"]);
});

test("PATH comes first, then where installers put it, then a checkout's build", () => {
  const c = candidates("idyll", opts({ folders: ["/src/idyll"] }));
  assert.deepEqual(c, [
    ...inDir("/usr/local/bin"),
    ...inDir("/usr/bin"),
    ...inDir(path.join(HOME, ".meadow", "bin")),
    ...inDir(path.join(HOME, ".idyll", "bin")),
    checkout,
  ]);
  assert.deepEqual(candidates(undefined, opts({ folders: ["/src/idyll"] })), c);
  // what an older setting's default said is still no decision
  assert.deepEqual(candidates("Idyll", opts({ folders: ["/src/idyll"] })), c);
});

test("what meadowup installs is found before what install.sh does", () => {
  const c = candidates("idyll", opts());
  assert.ok(c.indexOf(meadowup) < c.indexOf(installed));
});

test("MEADOW_HOME and IDYLL_HOME say where installers put it", () => {
  const c = candidates("idyll", opts({ env: env({ MEADOW_HOME: "/opt/mdw", IDYLL_HOME: "/opt/idl" }) }));
  assert.ok(c.includes(path.join("/opt/mdw", "bin", "idyll")), c.join(","));
  assert.ok(!c.includes(meadowup), c.join(","));
  assert.ok(c.indexOf(path.join("/opt/idl", "bin", "idyll")) < c.indexOf(installed));
});

test("no folder is searched unless one is given", () => {
  // the extension gives the workspace's folders only when it is trusted
  assert.ok(!candidates("idyll", opts()).some((p) => p.includes(path.join("target", "release"))));
});

test("windows looks for .exe, splits PATH on ;, and Idyll is idyll", () => {
  const c = candidates("idyll", { home: "C:\\Users\\u", platform: "win32", env: { PATH: "C:\\bin;C:\\other" } });
  assert.ok(c.every((p) => p.endsWith("idyll.exe") || p.endsWith("idyll-front.exe")), c.join(","));
  assert.ok(c.includes(path.join("C:\\bin", "idyll.exe")), c.join(","));
  assert.ok(c.includes(path.join("C:\\Users\\u", ".meadow", "bin", "idyll.exe")), c.join(","));
});

test("a build without the server is passed over for one with it", () => {
  // the Rust driver as `idyll`, without `lsp`
  const chosen = pick("idyll", { ...opts({ folders: ["/src/idyll"] }), exists: (p) => p === onPath || p === checkout, probe: (p) => p === checkout });
  assert.equal(chosen.command, checkout);
  assert.equal(chosen.lsp, true);
});

test("only a build without the server is still said, so the message can say why", () => {
  const chosen = pick("idyll", { ...opts(), exists: (p) => p === installed, probe: () => false });
  assert.equal(chosen.command, installed);
  assert.equal(chosen.lsp, false);
  assert.deepEqual(chosen.found, [installed]);
});

test("nothing on disk leaves the command unset", () => {
  const chosen = pick("idyll", { ...opts(), exists: () => false, probe: () => true });
  assert.equal(chosen.command, undefined);
  assert.deepEqual(chosen.found, []);
});

test("a setting that does not exist is not quietly replaced", () => {
  const chosen = pick("/opt/Idyll", { ...opts(), exists: (p) => p === installed, probe: () => true });
  assert.equal(chosen.command, undefined);
});

test("a candidate is asked only once it is known to exist", () => {
  const probed = [];
  pick("idyll", { ...opts(), exists: (p) => p === installed, probe: (p) => (probed.push(p), true) });
  assert.deepEqual(probed, [installed]);
});

test("tests are run by an idyll with `test --exact`", () => {
  const chosen = pickDriver("idyll", { ...opts(), exists: (p) => p === oldOnPath || p === installed, probe: (p) => p === installed });
  assert.equal(chosen.command, installed);
  assert.equal(chosen.tests, true);
});
