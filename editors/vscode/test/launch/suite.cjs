// VS Code の拡張ホストの中で動く（@vscode/test-electron の extensionTestsPath）。
// .wys を開くと拡張が起動し、`wys lsp` の診断（E0201）が届くこと、ホバーが返ることを確かめる。
const assert = require("node:assert");
const path = require("node:path");
const vscode = require("vscode");

async function waitFor(what, fn, ms = 60000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

exports.run = async function run() {
  const file = vscode.Uri.file(path.join(process.env.WYS_TEST_WORKSPACE, "type_error.wys"));
  const doc = await vscode.workspace.openTextDocument(file);
  await vscode.window.showTextDocument(doc);
  assert.strictEqual(doc.languageId, "wys");

  const ext = vscode.extensions.getExtension("1ppe1.wys");
  assert.ok(ext, "the extension is installed");
  await waitFor("the extension to activate", () => ext.isActive);

  const diags = await waitFor("diagnostics", () => {
    const d = vscode.languages.getDiagnostics(file);
    return d.length > 0 ? d : undefined;
  });
  const codes = diags.map((d) => (typeof d.code === "object" ? d.code.value : d.code));
  assert.ok(codes.includes("E0201"), `expected E0201, got ${JSON.stringify(codes)}`);
  const e = diags.find((d) => (typeof d.code === "object" ? d.code.value : d.code) === "E0201");
  // 6 行目 18 列（0 始まりで 5, 17）
  assert.strictEqual(e.range.start.line, 5);
  assert.strictEqual(e.range.start.character, 17);

  // 2 行目の関数名 double にホバーすると、型が返る
  const hovers = await waitFor("a hover", async () => {
    const h = await vscode.commands.executeCommand("vscode.executeHoverProvider", file, new vscode.Position(1, 5));
    return h && h.length > 0 ? h : undefined;
  });
  const text = hovers
    .flatMap((h) => h.contents)
    .map((c) => (typeof c === "string" ? c : c.value))
    .join("\n");
  assert.ok(text.includes("double"), `hover: ${text}`);
  console.log("test:launch: ok (diagnostics and hover from wys lsp)");
};
