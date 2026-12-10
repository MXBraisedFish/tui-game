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
  TUI_GAME_PATH_STRICT,
  TUI_GAME_REQUIRE_FUNCTION,
  TUI_GAME_REQUIRE_SEPARATOR,
  mergeDiagnosticsDisable,
  mergeDofileRoots,
  mergeRuntimeBuiltin,
  mergeRuntimePath,
  mergeRuntimePlugin,
  mergeRuntimeSpecial,
  mergeWorkspaceLibrary,
  removeRuntimePlugin,
  removeWorkspaceLibrary,
  toLuaLsPath,
} from "./luaConfig";

const STATE_KEY_MANAGED_META_PATH = "tuiGame.managedLuaMetaLibraryPath";
const STATE_KEY_MANAGED_PLUGIN_PATH = "tuiGame.managedLuaLoaderPluginPath";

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
 * Resolve the bundled `lua-meta/plugin/tui_game_loader.lua` LuaLS plugin path.
 */
export function resolveLoaderPluginPath(extensionPath: string): string | undefined {
  const candidateRoots = [
    path.join(extensionPath, "lua-meta"),
    path.resolve(extensionPath, "..", "lua-meta"),
  ];
  for (const root of candidateRoots) {
    const candidate = path.join(root, "plugin", "tui_game_loader.lua");
    if (fs.existsSync(candidate)) {
      return toLuaLsPath(candidate);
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
  const previousPluginPath = context.workspaceState.get<string>(STATE_KEY_MANAGED_PLUGIN_PATH);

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

  if (
    getScopedConfigValue<string>(luaCfg, "completion.requireSeparator", target) !==
    TUI_GAME_REQUIRE_SEPARATOR
  ) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "completion.requireSeparator",
      TUI_GAME_REQUIRE_SEPARATOR,
      target,
      output
    );
  }

  const runtimePathMerged = mergeRuntimePath(getScopedConfigValue(luaCfg, "runtime.path", target));
  if (runtimePathMerged.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.path",
      runtimePathMerged.value,
      target,
      output
    );
  }

  if (getScopedConfigValue<boolean>(luaCfg, "runtime.pathStrict", target) !== TUI_GAME_PATH_STRICT) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.pathStrict",
      TUI_GAME_PATH_STRICT,
      target,
      output
    );
  }

  const dofileRootsMerged = mergeDofileRoots(
    getScopedConfigValue(luaCfg, "workspace.dofileRoots", target)
  );
  if (dofileRootsMerged.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "workspace.dofileRoots",
      dofileRootsMerged.value,
      target,
      output
    );
  }

  const diagDisableMerged = mergeDiagnosticsDisable(
    getScopedConfigValue(luaCfg, "diagnostics.disable", target)
  );
  if (diagDisableMerged.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "diagnostics.disable",
      diagDisableMerged.value,
      target,
      output
    );
  }

  const loaderPluginPath = resolveLoaderPluginPath(context.extensionPath);
  if (loaderPluginPath) {
    const pluginMerged = mergeRuntimePlugin(
      getScopedConfigValue(luaCfg, "runtime.plugin", target),
      loaderPluginPath,
      previousPluginPath
    );
    if (pluginMerged.changed) {
      await safeUpdateConfig(
        luaCfg,
        "Lua",
        "runtime.plugin",
        pluginMerged.value,
        target,
        output
      );
    }
    if (previousPluginPath !== loaderPluginPath) {
      await context.workspaceState.update(STATE_KEY_MANAGED_PLUGIN_PATH, loaderPluginPath);
    }
  } else {
    output?.appendLine(
      `[warn] Could not locate lua-meta/plugin/tui_game_loader.lua under ${context.extensionPath}`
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
    `[info] Configured LuaLS for ${folder.name} (locale=${locale}, library=${metaLibraryPath}, plugin=${loaderPluginPath ?? "none"})`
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

  const managedPlugins: string[] = [];
  const currentPlugin = resolveLoaderPluginPath(context.extensionPath);
  if (currentPlugin) {
    managedPlugins.push(currentPlugin);
  }
  const previousPlugin = context.workspaceState.get<string>(STATE_KEY_MANAGED_PLUGIN_PATH);
  if (previousPlugin) {
    managedPlugins.push(previousPlugin);
  }
  const cleanedPlugin = removeRuntimePlugin(
    getScopedConfigValue(luaCfg, "runtime.plugin", target),
    managedPlugins
  );
  if (cleanedPlugin.changed) {
    await safeUpdateConfig(
      luaCfg,
      "Lua",
      "runtime.plugin",
      cleanedPlugin.value,
      target,
      output
    );
  }
}
