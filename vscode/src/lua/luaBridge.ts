import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import {
  getScopedConfigValue,
  resourceTargetForWorkspace,
  safeUpdateConfig,
} from "../core/configUtils";
import { SupportedLocale } from "../i18n";
import {
  TUI_GAME_LUA_VERSION,
  TUI_GAME_REQUIRE_FUNCTION,
  TUI_GAME_RUNTIME_PATH,
  mergeRuntimeBuiltin,
  mergeRuntimeSpecial,
  mergeWorkspaceLibrary,
  removeWorkspaceLibrary,
  toLuaLsPath,
} from "./luaConfig";

const STATE_KEY_MANAGED_META_PATH = "tuiGame.managedLuaMetaLibraryPath";

/**
 * Resolve the bundled `lua-meta/<locale>/library` path, falling back to `zh_cn`
 * when a locale's Lua meta library has not been translated yet.
 */
export function resolveMetaLibraryPath(
  extensionPath: string,
  locale: SupportedLocale
): string | undefined {
  const candidateRoots = [
    path.join(extensionPath, "lua-meta"),
    path.resolve(extensionPath, "..", "lua-meta"),
  ];
  const localeOrder: SupportedLocale[] = locale === "zh_cn" ? ["zh_cn"] : [locale, "zh_cn"];

  for (const root of candidateRoots) {
    for (const loc of localeOrder) {
      const candidate = path.join(root, loc, "library");
      if (fs.existsSync(candidate) && fs.existsSync(path.join(candidate, "_types.lua"))) {
        return toLuaLsPath(candidate);
      }
    }
  }
  return undefined;
}

/**
 * Configure Lua Language Server (`sumneko.lua`) for a detected TUI GAME workspace folder.
 */
export async function applyLuaBridge(
  context: vscode.ExtensionContext,
  folder: vscode.WorkspaceFolder,
  locale: SupportedLocale,
  output?: vscode.OutputChannel
): Promise<void> {
  const metaLibraryPath = resolveMetaLibraryPath(context.extensionPath, locale);
  if (!metaLibraryPath) {
    output?.appendLine(
      `[error] Could not locate lua-meta/${locale}/library under ${context.extensionPath}`
    );
    return;
  }

  const target = resourceTargetForWorkspace();
  const luaCfg = vscode.workspace.getConfiguration("Lua", folder.uri);
  const previousPath = context.workspaceState.get<string>(STATE_KEY_MANAGED_META_PATH);

  if (getScopedConfigValue<string>(luaCfg, "runtime.version", target) !== TUI_GAME_LUA_VERSION) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.version",
      TUI_GAME_LUA_VERSION,
      target,
      output
    );
  }

  const builtinMerged = mergeRuntimeBuiltin(
    getScopedConfigValue(luaCfg, "runtime.builtin", target)
  );
  if (builtinMerged.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.builtin",
      builtinMerged.value,
      target,
      output
    );
  }

  const specialMerged = mergeRuntimeSpecial(
    getScopedConfigValue(luaCfg, "runtime.special", target)
  );
  if (specialMerged.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.special",
      specialMerged.value,
      target,
      output
    );
  }

  if (
    getScopedConfigValue<string>(luaCfg, "completion.requireFunction", target) !==
    TUI_GAME_REQUIRE_FUNCTION
  ) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "completion.requireFunction",
      TUI_GAME_REQUIRE_FUNCTION,
      target,
      output
    );
  }

  if (getScopedConfigValue<string[]>(luaCfg, "runtime.path", target) === undefined) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.path",
      [...TUI_GAME_RUNTIME_PATH],
      target,
      output
    );
  }

  const libraryMerged = mergeWorkspaceLibrary(
    getScopedConfigValue(luaCfg, "workspace.library", target),
    metaLibraryPath,
    previousPath
  );
  if (libraryMerged.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "workspace.library",
      libraryMerged.value,
      target,
      output
    );
  }

  if (getScopedConfigValue<boolean>(luaCfg, "semantic.enable", target) !== true) {
    await safeUpdateConfig(luaCfg, "Lua", "semantic.enable", true, target, output);
  }

  if (previousPath !== metaLibraryPath) {
    await context.workspaceState.update(STATE_KEY_MANAGED_META_PATH, metaLibraryPath);
  }

  output?.appendLine(
    `[info] Configured LuaLS for ${folder.name} (locale=${locale}, library=${metaLibraryPath})`
  );
}

/**
 * Remove our managed `lua-meta` entries if a folder is no longer a TUI GAME project.
 */
export async function revertLuaBridge(
  context: vscode.ExtensionContext,
  folder: vscode.WorkspaceFolder,
  output?: vscode.OutputChannel
): Promise<void> {
  const target = resourceTargetForWorkspace();
  const luaCfg = vscode.workspace.getConfiguration("Lua", folder.uri);
  const managedPaths: string[] = [];
  for (const loc of ["zh_cn", "en_us"] as const) {
    const p = resolveMetaLibraryPath(context.extensionPath, loc);
    if (p) {
      managedPaths.push(p);
    }
  }
  const previousPath = context.workspaceState.get<string>(STATE_KEY_MANAGED_META_PATH);
  if (previousPath) {
    managedPaths.push(previousPath);
  }

  const cleaned = removeWorkspaceLibrary(
    getScopedConfigValue(luaCfg, "workspace.library", target),
    managedPaths
  );
  if (cleaned.changed) {
    await safeUpdateConfig(luaCfg, "Lua", "workspace.library", cleaned.value, target, output);
  }
}
