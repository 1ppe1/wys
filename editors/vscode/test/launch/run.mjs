// VS Code の中で拡張を起動し、`wys lsp` の診断が届くことを確かめる（T6、1ppe1/wys#31。PoC6 の基準 2）。
// VS Code を .vscode-test/ に取ってきて起動する（ネットワークが要る。CI は GitHub Actions で回し、
// Linux では xvfb-run の下で動かす）。`wys` は WYS_BIN、なければ target/debug/wys。
//
//   npm run test:launch
import { runTests } from "@vscode/test-electron";
import { copyFileSync, mkdirSync, mkdtempSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const extension = resolve(here, "../..");
const repo = resolve(extension, "../..");
const wys = process.env.WYS_BIN || join(repo, "target/debug/wys");
if (!existsSync(wys)) {
  console.error(`test:launch: ${wys} not found (run cargo build first, or set WYS_BIN)`);
  process.exit(2);
}

// 一時のワークスペース: wys.path を設定し、型エラーのある .wys を置く
const workspace = mkdtempSync(join(tmpdir(), "wys-vscode-"));
mkdirSync(join(workspace, ".vscode"));
writeFileSync(join(workspace, ".vscode/settings.json"), JSON.stringify({ "wys.path": wys }));
copyFileSync(join(repo, "examples/type_error.wys"), join(workspace, "type_error.wys"));

try {
  await runTests({
    version: process.env.WYS_VSCODE_VERSION || "stable",
    extensionDevelopmentPath: extension,
    extensionTestsPath: join(here, "suite.cjs"),
    launchArgs: [workspace, "--disable-extensions", "--skip-welcome", "--skip-release-notes"],
    extensionTestsEnv: { WYS_TEST_WORKSPACE: workspace },
  });
} catch (err) {
  console.error("test:launch: FAILED", err);
  process.exit(1);
}
