import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const vscodeRoot = path.resolve(scriptDir, "..");
const sharedMetaDir = path.resolve(vscodeRoot, "..", "lua-meta");
const bundledMetaDir = path.join(vscodeRoot, "lua-meta");

if (!fs.existsSync(sharedMetaDir)) {
  if (fs.existsSync(bundledMetaDir)) {
    console.log(`[sync-meta] Using existing bundled meta at ${bundledMetaDir}`);
    process.exit(0);
  }
  console.error(`[sync-meta] Shared lua-meta directory not found: ${sharedMetaDir}`);
  process.exit(1);
}

fs.rmSync(bundledMetaDir, { recursive: true, force: true });
fs.cpSync(sharedMetaDir, bundledMetaDir, { recursive: true });
console.log(`[sync-meta] Synced ${sharedMetaDir} -> ${bundledMetaDir}`);
