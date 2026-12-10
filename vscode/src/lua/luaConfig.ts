import * as path from "node:path";

/** Lua runtime version targeted by TUI GAME. */
export const TUI_GAME_LUA_VERSION = "Lua 5.4";

/**
 * Native LuaLS stdlib modules disabled for TUI GAME workspaces.
 *
 * `builtin` remains enabled because LuaLS defines core primitive types
 * (`any`, `nil`, `boolean`, `number`, `integer`, `string`, `table`, `function`) there.
 */
export const TUI_GAME_DISABLED_BUILTINS: Readonly<Record<string, string>> = Object.freeze({
  basic: "disable",
  bit: "disable",
  bit32: "disable",
  builtin: "enable",
  coroutine: "disable",
  debug: "disable",
  ffi: "disable",
  io: "disable",
  jit: "disable",
  "jit.profile": "disable",
  "jit.util": "disable",
  math: "disable",
  os: "disable",
  package: "disable",
  string: "disable",
  "string.buffer": "disable",
  table: "disable",
  "table.clear": "disable",
  "table.new": "disable",
  utf8: "disable",
});

/**
 * Module loader mappings so LuaLS resolves `loader.require` and `loader.dofile`
 * with full cross-file return-type inference while keeping `loader.loadfile` returning a chunk function.
 */
export const TUI_GAME_RUNTIME_SPECIAL: Readonly<Record<string, string>> = Object.freeze({
  "loader.require": "require",
  "loader.dofile": "require",
  "loader.loadfile": "loadfile",
});

/** Default module search paths for TUI GAME packages (`.lua` suffix optional, rooted at `scripts/`). */
export const TUI_GAME_RUNTIME_PATH: readonly string[] = Object.freeze([
  "scripts/?.lua",
  "scripts/?",
]);

/** Legacy default written by v0.1.x–v0.3.x so existing workspaces migrate cleanly. */
const LEGACY_TUI_GAME_RUNTIME_PATH: readonly string[] = Object.freeze([
  "scripts/?.lua",
  "scripts/?/init.lua",
  "?.lua",
  "?/init.lua",
]);

/** Path separator used in TUI GAME module paths (prevents `.lua` from being split on `.`). */
export const TUI_GAME_REQUIRE_SEPARATOR = "/";

/** Restrict LuaLS require matching strictly to configured `scripts/` searchers. */
export const TUI_GAME_PATH_STRICT = true;

/** Root directories for `loader.loadfile` / `dofile` resolution in LuaLS. */
export const TUI_GAME_DOFILE_ROOTS: readonly string[] = Object.freeze(["scripts"]);

/**
 * LuaLS diagnostics disabled for TUI GAME because `loader.require` normalizes paths
 * (optional `.lua`, `./`, `\`) to one canonical module cache key.
 */
export const TUI_GAME_DISABLED_DIAGNOSTICS: readonly string[] = Object.freeze([
  "different-requires",
]);

/** Preferred auto-require function name for LuaLS completion. */
export const TUI_GAME_REQUIRE_FUNCTION = "loader.require";

/** Normalize a filesystem path to forward slashes for LuaLS settings. */
export function toLuaLsPath(targetPath: string): string {
  return path.resolve(targetPath).replace(/\\/g, "/");
}

function samePath(left: string, right: string): boolean {
  const a = left.replace(/\\/g, "/").replace(/\/+$/, "");
  const b = right.replace(/\\/g, "/").replace(/\/+$/, "");
  return process.platform === "win32" ? a.toLowerCase() === b.toLowerCase() : a === b;
}

function isManagedTuiGameMetaPath(entry: string): boolean {
  const normalized = entry.replace(/\\/g, "/").toLowerCase().replace(/\/+$/, "");
  return (
    normalized.includes("tui-game-vscode") &&
    /\/lua-meta(?:\/(?:zh_cn|en_us))?\/library$/.test(normalized)
  );
}

function isManagedTuiGamePluginPath(entry: string): boolean {
  const normalized = entry.replace(/\\/g, "/").toLowerCase().replace(/\/+$/, "");
  return (
    normalized.includes("tui-game-vscode") &&
    /\/lua-meta\/plugin\/tui_game_loader\.lua$/.test(normalized)
  );
}

function stringArraysEqual(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((item, idx) => item === right[idx]);
}

/**
 * Merge the bundled TUI GAME `lua-meta/<locale>/library` path into `Lua.workspace.library`
 * while replacing any stale managed path from earlier extension versions or locales.
 */
export function mergeWorkspaceLibrary(
  existing: unknown,
  metaLibraryPath: string,
  previousManagedPath?: string
): { changed: boolean; value: string[] } {
  const normalizedTarget = toLuaLsPath(metaLibraryPath);
  const current = Array.isArray(existing)
    ? existing.filter((item): item is string => typeof item === "string")
    : [];

  const filtered = current.filter((entry) => {
    if (previousManagedPath && samePath(entry, previousManagedPath)) {
      return false;
    }
    if (isManagedTuiGameMetaPath(entry)) {
      return false;
    }
    return !samePath(entry, normalizedTarget);
  });

  const next = [...filtered, normalizedTarget];
  const changed = !stringArraysEqual(next, current);
  return { changed, value: next };
}

/**
 * Remove our managed `lua-meta` entries from `Lua.workspace.library`.
 */
export function removeWorkspaceLibrary(
  existing: unknown,
  managedPaths: readonly string[]
): { changed: boolean; value: string[] | undefined } {
  if (!Array.isArray(existing)) {
    return { changed: false, value: undefined };
  }
  const current = existing.filter((item): item is string => typeof item === "string");
  const next = current.filter(
    (entry) =>
      !isManagedTuiGameMetaPath(entry) &&
      !managedPaths.some((managed) => samePath(entry, managed))
  );
  if (next.length === current.length) {
    return { changed: false, value: current };
  }
  return { changed: true, value: next.length > 0 ? next : undefined };
}

/**
 * Merge the bundled TUI GAME loader resolver plugin into `Lua.runtime.plugin`,
 * preserving any user-configured LuaLS plugins while replacing stale managed paths.
 */
export function mergeRuntimePlugin(
  existing: unknown,
  pluginPath: string,
  previousManagedPluginPath?: string
): { changed: boolean; value: string | string[] } {
  const normalizedTarget = toLuaLsPath(pluginPath);
  const current: string[] =
    typeof existing === "string" && existing.trim().length > 0
      ? [existing]
      : Array.isArray(existing)
        ? existing.filter((item): item is string => typeof item === "string" && item.trim().length > 0)
        : [];

  const filtered = current.filter((entry) => {
    if (previousManagedPluginPath && samePath(entry, previousManagedPluginPath)) {
      return false;
    }
    if (isManagedTuiGamePluginPath(entry)) {
      return false;
    }
    return !samePath(entry, normalizedTarget);
  });

  const nextList = [...filtered, normalizedTarget];
  const nextValue: string | string[] = nextList.length === 1 ? nextList[0] : nextList;
  const changed =
    typeof existing === "string"
      ? typeof nextValue !== "string" || nextValue !== existing
      : Array.isArray(existing)
        ? !Array.isArray(nextValue) || !stringArraysEqual(nextValue, current)
        : true;
  return { changed, value: nextValue };
}

/**
 * Remove our managed LuaLS plugin path from `Lua.runtime.plugin`.
 */
export function removeRuntimePlugin(
  existing: unknown,
  managedPluginPaths: readonly string[]
): { changed: boolean; value: string | string[] | undefined } {
  const current: string[] =
    typeof existing === "string" && existing.trim().length > 0
      ? [existing]
      : Array.isArray(existing)
        ? existing.filter((item): item is string => typeof item === "string" && item.trim().length > 0)
        : [];
  if (current.length === 0) {
    return { changed: false, value: undefined };
  }

  const next = current.filter(
    (entry) =>
      !isManagedTuiGamePluginPath(entry) &&
      !managedPluginPaths.some((managed) => samePath(entry, managed))
  );
  if (next.length === current.length) {
    return { changed: false, value: typeof existing === "string" ? existing : current };
  }
  if (next.length === 0) {
    return { changed: true, value: undefined };
  }
  return { changed: true, value: next.length === 1 ? next[0] : next };
}

/**
 * Merge TUI GAME module search paths into `Lua.runtime.path`.
 * Automatically migrates the legacy v0.1–v0.3 default array while preserving user additions.
 */
export function mergeRuntimePath(
  existing: unknown
): { changed: boolean; value: string[] } {
  const current = Array.isArray(existing)
    ? existing.filter((item): item is string => typeof item === "string")
    : undefined;

  if (!current || current.length === 0 || stringArraysEqual(current, LEGACY_TUI_GAME_RUNTIME_PATH)) {
    const next = [...TUI_GAME_RUNTIME_PATH];
    return { changed: !current || !stringArraysEqual(current, next), value: next };
  }

  const next = [...current];
  let changed = false;
  for (const requiredEntry of TUI_GAME_RUNTIME_PATH) {
    if (!next.includes(requiredEntry)) {
      next.push(requiredEntry);
      changed = true;
    }
  }
  return { changed, value: next };
}

/**
 * Merge `scripts` into `Lua.workspace.dofileRoots`.
 */
export function mergeDofileRoots(
  existing: unknown
): { changed: boolean; value: string[] } {
  const current = Array.isArray(existing)
    ? existing.filter((item): item is string => typeof item === "string")
    : [];
  const next = [...current];
  let changed = false;
  for (const requiredRoot of TUI_GAME_DOFILE_ROOTS) {
    if (!next.some((entry) => entry.replace(/\\/g, "/").replace(/\/+$/, "") === requiredRoot)) {
      next.push(requiredRoot);
      changed = true;
    }
  }
  return { changed, value: next };
}

/**
 * Merge TUI GAME-specific disabled diagnostics into `Lua.diagnostics.disable`.
 */
export function mergeDiagnosticsDisable(
  existing: unknown
): { changed: boolean; value: string[] } {
  const current = Array.isArray(existing)
    ? existing.filter((item): item is string => typeof item === "string")
    : [];
  const next = [...current];
  let changed = false;
  for (const diagCode of TUI_GAME_DISABLED_DIAGNOSTICS) {
    if (!next.includes(diagCode)) {
      next.push(diagCode);
      changed = true;
    }
  }
  return { changed, value: next };
}

/**
 * Merge TUI GAME disabled built-in library settings into `Lua.runtime.builtin`.
 */
export function mergeRuntimeBuiltin(
  existing: unknown
): { changed: boolean; value: Record<string, string> } {
  const base: Record<string, string> =
    typeof existing === "object" && existing !== null && !Array.isArray(existing)
      ? { ...(existing as Record<string, string>) }
      : {};
  let changed = false;
  for (const [key, desired] of Object.entries(TUI_GAME_DISABLED_BUILTINS)) {
    if (base[key] !== desired) {
      base[key] = desired;
      changed = true;
    }
  }
  return { changed, value: base };
}

/**
 * Merge TUI GAME loader special function mappings into `Lua.runtime.special`.
 */
export function mergeRuntimeSpecial(
  existing: unknown
): { changed: boolean; value: Record<string, string> } {
  const base: Record<string, string> =
    typeof existing === "object" && existing !== null && !Array.isArray(existing)
      ? { ...(existing as Record<string, string>) }
      : {};
  let changed = false;
  for (const [key, desired] of Object.entries(TUI_GAME_RUNTIME_SPECIAL)) {
    if (base[key] !== desired) {
      base[key] = desired;
      changed = true;
    }
  }
  return { changed, value: base };
}
