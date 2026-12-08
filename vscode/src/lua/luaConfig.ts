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

/** Module loader mappings so LuaLS resolves `loader.require` like native `require`. */
export const TUI_GAME_RUNTIME_SPECIAL: Readonly<Record<string, string>> = Object.freeze({
  "loader.require": "require",
  "loader.dofile": "dofile",
  "loader.loadfile": "loadfile",
});

/** Default module search paths for TUI GAME packages. */
export const TUI_GAME_RUNTIME_PATH: readonly string[] = Object.freeze([
  "scripts/?.lua",
  "scripts/?/init.lua",
  "?.lua",
  "?/init.lua",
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
  const changed =
    next.length !== current.length ||
    next.some((entry, idx) => entry !== current[idx]);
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
