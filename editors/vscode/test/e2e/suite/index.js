// Run inside VS Code's extension host by @vscode/test-electron: every
// `*.test.js` beside this file, with mocha.

const fs = require("fs");
const path = require("path");
// mocha 12 is an ES module; `require` gives its namespace, whose `Mocha` is the class.
const { Mocha } = require("mocha");

function run() {
  const mocha = new Mocha({ ui: "bdd", color: true, timeout: 120000, reporter: "spec" });
  for (const f of fs.readdirSync(__dirname).filter((f) => f.endsWith(".test.js")).sort()) {
    mocha.addFile(path.join(__dirname, f));
  }
  return new Promise((resolve, reject) => {
    mocha.run((failures) => (failures > 0 ? reject(new Error(`${failures} test(s) failed`)) : resolve()));
  });
}

module.exports = { run };
