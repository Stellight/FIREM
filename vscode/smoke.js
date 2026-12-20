// Invoked by mcp_smoke.py --extension, with an isolated LOCALAPPDATA.
const assert = require("node:assert/strict");
const path = require("node:path");
const fs = require("node:fs");
const vm = require("node:vm");
const commands = {};
const secrets = new Map();
let output = "";
const window = {
  createOutputChannel: () => ({
    clear() {
      output = "";
    },
    replace(v) {
      output = v;
    },
    show() {},
  }),
  showOpenDialog: async () => [
    { fsPath: path.resolve(__dirname, "../target/debug/firem-service.exe") },
  ],
  showWarningMessage: async () => "继续连接",
  showInputBox: async () => process.env.FIREM_MCP_TOKEN,
  showQuickPick: async (items) => items[0],
  showInformationMessage: () => {},
  showErrorMessage: (msg) => assert.fail(msg),
};
const mock = {
  window,
  commands: { registerCommand: (key, fn) => (commands[key] = fn) },
};
const extension = {};
vm.compileFunction(
  fs.readFileSync(path.join(__dirname, "extension.js"), "utf8"),
  ["require", "exports"],
)((name) => (name === "vscode" ? mock : require(name)), extension);
extension.activate({
  subscriptions: [],
  secrets: {
    get: (k) => secrets.get(k),
    store: (k, v) => secrets.set(k, v),
    delete: (k) => secrets.delete(k),
  },
});
async function test() {
  await commands["firem.connect"]();
  assert.equal(secrets.size, 1);
  await commands["firem.projects"]();
  assert.match(output, /node_modules/);
  assert.ok(!output.includes("private"));
  await commands["firem.diagnose"]();
  assert.match(output, /demo.*2\.0\.0/);
  assert.ok(!output.includes(process.env.FIREM_MCP_TOKEN));
  await commands["firem.disconnect"]();
  assert.equal(output, "");
  assert.equal(secrets.size, 0);
  console.log(
    "Extension commands against real CLI passed with mocked VS Code UI",
  );
}
test().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
