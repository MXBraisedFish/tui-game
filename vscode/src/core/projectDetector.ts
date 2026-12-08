import * as fs from "node:fs";
import * as path from "node:path";

/** Required `package` field value in a TUI GAME package root manifest. */
export const TUI_GAME_PACKAGE_VALUE = "tui game";

/** Recognized TUI GAME package categories from `package.json`'s `type` field. */
export type TuiGamePackageType = "game" | "screensaver";

/** Detection outcome for a workspace folder's root `package.json`. */
export interface TuiGameProjectInfo {
  isTuiGame: boolean;
  packageType: TuiGamePackageType | undefined;
}

/**
 * Parse raw `package.json` text and detect whether it declares `"package": "tui game"`
 * along with its package `type` (`"game"` or `"screensaver"`).
 */
export function inspectTuiGamePackageManifest(content: string): TuiGameProjectInfo {
  const normalized = content.charCodeAt(0) === 0xfeff ? content.slice(1) : content;
  let parsed: unknown;
  try {
    parsed = JSON.parse(normalized);
  } catch {
    return { isTuiGame: false, packageType: undefined };
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return { isTuiGame: false, packageType: undefined };
  }
  const obj = parsed as Record<string, unknown>;
  if (obj.package !== TUI_GAME_PACKAGE_VALUE) {
    return { isTuiGame: false, packageType: undefined };
  }
  const packageType =
    obj.type === "game" || obj.type === "screensaver" ? obj.type : undefined;
  return { isTuiGame: true, packageType };
}

/**
 * Determine whether raw `package.json` text represents a TUI GAME project root.
 */
export function isTuiGamePackageManifest(content: string): boolean {
  return inspectTuiGamePackageManifest(content).isTuiGame;
}

/**
 * Inspect `<folderPath>/package.json` and return project detection details.
 */
export async function inspectTuiGameFolder(folderPath: string): Promise<TuiGameProjectInfo> {
  const manifestPath = path.join(folderPath, "package.json");
  try {
    const content = await fs.promises.readFile(manifestPath, "utf8");
    return inspectTuiGamePackageManifest(content);
  } catch {
    return { isTuiGame: false, packageType: undefined };
  }
}

/**
 * Inspect `<folderPath>/package.json` and return true when it declares `"package": "tui game"`.
 */
export async function isTuiGameFolder(folderPath: string): Promise<boolean> {
  return (await inspectTuiGameFolder(folderPath)).isTuiGame;
}

/**
 * Normalize filesystem paths for case-insensitive comparison on Windows.
 */
export function normalizeFolderKey(folderPath: string): string {
  const resolved = path.resolve(folderPath);
  return process.platform === "win32" ? resolved.toLowerCase() : resolved;
}
