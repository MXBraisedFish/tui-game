import * as fs from "node:fs";
import * as path from "node:path";

/** Required `package` field value in a TUI GAME package root manifest. */
export const TUI_GAME_PACKAGE_VALUE = "tui game";

/**
 * Determine whether raw `package.json` text represents a TUI GAME project root.
 *
 * Only checks that the JSON root is an object with `"package": "tui game"`;
 * other manifest fields are intentionally left unvalidated for now.
 */
export function isTuiGamePackageManifest(content: string): boolean {
  const normalized = content.charCodeAt(0) === 0xfeff ? content.slice(1) : content;
  let parsed: unknown;
  try {
    parsed = JSON.parse(normalized);
  } catch {
    return false;
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return false;
  }
  return (parsed as Record<string, unknown>).package === TUI_GAME_PACKAGE_VALUE;
}

/**
 * Inspect `<folderPath>/package.json` and return true when it declares `"package": "tui game"`.
 */
export async function isTuiGameFolder(folderPath: string): Promise<boolean> {
  const manifestPath = path.join(folderPath, "package.json");
  try {
    const content = await fs.promises.readFile(manifestPath, "utf8");
    return isTuiGamePackageManifest(content);
  } catch {
    return false;
  }
}

/**
 * Normalize filesystem paths for case-insensitive comparison on Windows.
 */
export function normalizeFolderKey(folderPath: string): string {
  const resolved = path.resolve(folderPath);
  return process.platform === "win32" ? resolved.toLowerCase() : resolved;
}
