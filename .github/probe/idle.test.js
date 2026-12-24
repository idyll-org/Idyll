const fs = require("fs");
const path = require("path");
const cp = require("child_process");
const vscode = require("vscode");
const WS = process.env.IDYLL_E2E_WORKSPACE;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function servers() {
  const out = cp.execFileSync("ps", ["-eo", "pid=,args="], { encoding: "utf8" });
  return out.split("\n").filter((l) => /release\/idyll lsp/.test(l)).map((l) => [Number(l.trim().split(/\s+/)[0]), l.trim().split(/\s+/).slice(2).join(" ")]);
}
const ticks = (pid) => { try { const t = cp.execFileSync("ps", ["-o", "time=", "-p", String(pid)], { encoding: "utf8" }).trim().replace("-", ":"); return t.split(":").reduce((a, x) => a * 60 + Number(x), 0); } catch { return NaN; } };
describe("idle", function () {
  it("the server is quiet when nothing is done", async function () {
    this.timeout(600000);
    const files = (process.env.PROBE_FILES || "src/Main.idl").split(",");
    for (const f of files) {
      const d = await vscode.workspace.openTextDocument(vscode.Uri.file(path.join(WS, f)));
      await vscode.window.showTextDocument(d, { preview: false });
    }
    await sleep(Number(process.env.PROBE_SETTLE || 20000));
    const pids = servers();
    console.log("servers", JSON.stringify(pids));
    for (let i = 0; i < Number(process.env.PROBE_ROUNDS || 6); i++) {
      const c0 = pids.map(([p]) => ticks(p)); const t0 = Date.now();
      await sleep(5000);
      const c1 = pids.map(([p]) => ticks(p));
      pids.forEach(([p], j) => { if (100 * (c1[j] - c0[j]) * 1000 / (Date.now() - t0) > 5 && process.platform === "darwin") console.log(cp.execFileSync("sample", [String(p), "3", "-mayDie"], { encoding: "utf8" }).split("\n").slice(0, 120).join("\n")); });
      console.log(`      cpu ${pids.map(([p], j) => `${p}: ${(100 * (c1[j] - c0[j]) * 1000 / (Date.now() - t0)).toFixed(1)}%`).join(" ")}`);
    }
  });
});
