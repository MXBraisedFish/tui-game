import * as fs from "node:fs";
import * as path from "node:path";
import { TuiGamePackageType } from "../core/projectDetector";
import { parseSafeRelativePath, withSafePathExtension } from "../paths/sandboxPath";

export interface RequiredPackageFilesCheck {
  /** Missing required root config files (e.g. `display.json`, `game.json`, `screensaver.json`). */
  readonly missingConfigFiles: readonly string[];
  /** Missing required directories (e.g. `scripts/`). */
  readonly missingDirs: readonly string[];
  /** Combined display items in deterministic order. */
  readonly allMissing: readonly string[];
  /** Stable deduplication signature (empty string when nothing is missing). */
  readonly signature: string;
}

/**
 * Return the required root config filenames (excluding `package.json`, which is already present
 * for detected packages) defined by `PACKAGE_GAME.md` and `PACKAGE_SCREENSAVER.md`.
 */
export function requiredConfigFilesForType(
  packageType: TuiGamePackageType | undefined
): readonly string[] {
  if (packageType === "game") {
    return ["display.json", "game.json"];
  }
  if (packageType === "screensaver") {
    return ["display.json", "screensaver.json"];
  }
  return [];
}

/**
 * Check whether required config files (`display.json`, `game.json` / `screensaver.json`)
 * and the required `scripts/` directory exist in a TUI GAME package root.
 */
export function checkRequiredPackageItems(
  packageRoot: string,
  packageType: TuiGamePackageType | undefined
): RequiredPackageFilesCheck {
  const requiredFiles = requiredConfigFilesForType(packageType);
  if (requiredFiles.length === 0) {
    return {
      missingConfigFiles: [],
      missingDirs: [],
      allMissing: [],
      signature: "",
    };
  }

  const missingConfigFiles: string[] = [];
  for (const fileName of requiredFiles) {
    const fullPath = path.join(packageRoot, fileName);
    let existsAsFile = false;
    try {
      existsAsFile = fs.statSync(fullPath).isFile();
    } catch {
      existsAsFile = false;
    }
    if (!existsAsFile) {
      missingConfigFiles.push(fileName);
    }
  }

  const missingDirs: string[] = [];
  const scriptsPath = path.join(packageRoot, "scripts");
  let scriptsExistsAsDir = false;
  try {
    scriptsExistsAsDir = fs.statSync(scriptsPath).isDirectory();
  } catch {
    scriptsExistsAsDir = false;
  }
  if (!scriptsExistsAsDir) {
    missingDirs.push("scripts/");
  }

  const allMissing = [...missingConfigFiles, ...missingDirs];
  return {
    missingConfigFiles,
    missingDirs,
    allMissing,
    signature: allMissing.join("|"),
  };
}

/**
 * Resolve the absolute path to the configured entry Lua script declared in `game.json`
 * or `screensaver.json` (returns `undefined` if missing or unsafe).
 */
export function resolveConfiguredEntryScriptPath(
  packageRoot: string,
  packageType: TuiGamePackageType | undefined,
  readFileOverride?: (absPath: string) => string | undefined
): string | undefined {
  const configName =
    packageType === "game"
      ? "game.json"
      : packageType === "screensaver"
        ? "screensaver.json"
        : undefined;
  if (!configName) {
    return undefined;
  }

  const configPath = path.join(packageRoot, configName);
  let rawText = readFileOverride?.(configPath);
  if (rawText === undefined) {
    try {
      rawText = fs.readFileSync(configPath, "utf8");
    } catch {
      return undefined;
    }
  }

  try {
    const normalized = rawText.charCodeAt(0) === 0xfeff ? rawText.slice(1) : rawText;
    const parsed = JSON.parse(normalized) as Record<string, unknown>;
    if (typeof parsed?.entry !== "string" || parsed.entry.trim().length === 0) {
      return undefined;
    }
    const parsedRel = parseSafeRelativePath(parsed.entry.trim());
    if (!parsedRel.ok || parsedRel.value.isRoot) {
      return undefined;
    }
    const targetRel = parsedRel.value.extension
      ? parsedRel.value
      : withSafePathExtension(parsedRel.value, "lua");
    if (targetRel.extension?.toLowerCase() !== "lua") {
      return undefined;
    }
    return path.resolve(packageRoot, "scripts", ...targetRel.segments);
  } catch {
    return undefined;
  }
}
