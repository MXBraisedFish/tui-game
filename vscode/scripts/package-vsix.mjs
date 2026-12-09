import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const vscodeRoot = path.resolve(scriptDir, "..");
const repoRoot = path.resolve(vscodeRoot, "..");
const outDir = path.join(repoRoot, "build", "vscode");

const pkg = JSON.parse(fs.readFileSync(path.join(vscodeRoot, "package.json"), "utf8"));
const outFile = path.join(outDir, `${pkg.name}-${pkg.version}.vsix`);

fs.mkdirSync(outDir, { recursive: true });

const vsceBin = process.platform === "win32" ? "vsce.cmd" : "vsce";
const result = spawnSync(
  vsceBin,
  ["package", "--allow-missing-repository", "--out", outFile],
  {
    cwd: vscodeRoot,
    stdio: "inherit",
    shell: process.platform === "win32",
  }
);

if (result.error) {
  console.error(`[package-vsix] Failed to launch ${vsceBin}: ${result.error.message}`);
  process.exit(1);
}
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

// Remove older VSIX builds for this package only after the new package succeeds.
const currentFileName = path.basename(outFile);
const prefix = `${pkg.name}-`;
for (const entry of fs.readdirSync(outDir)) {
  if (entry.startsWith(prefix) && entry.endsWith(".vsix") && entry !== currentFileName) {
    const stalePath = path.join(outDir, entry);
    fs.rmSync(stalePath, { force: true });
    console.log(`[package-vsix] Removed old build: ${stalePath}`);
  }
}

console.log(`[package-vsix] Output: ${outFile}`);
