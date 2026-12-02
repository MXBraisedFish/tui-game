import * as path from "node:path";
import * as vscode from "vscode";
import {
  getScopedConfigValue,
  resourceTargetForWorkspace,
  safeUpdateConfig,
} from "./configUtils";
import {
  NPM_EXCLUDE_GLOB,
  TUI_GAME_PACKAGE_LANGUAGE_ID,
  mergeFileAssociation,
  mergeNpmExclude,
  mergeStringArray,
  removeFileAssociation,
  removeFromStringArray,
  removeNpmExclude,
} from "./npmConfig";
import { normalizeFolderKey } from "./projectDetector";

function packageJsonAssociationPattern(folder: vscode.WorkspaceFolder): string {
  const folderCount = vscode.workspace.workspaceFolders?.length ?? 0;
  return folderCount > 1 ? `**/${folder.name}/package.json` : "package.json";
}

/**
 * Suppress VS Code's built-in npm / Node scanning and take ownership of `package.json`
 * for a verified TUI GAME workspace folder.
 */
export async function applyNpmSuppression(
  folder: vscode.WorkspaceFolder,
  output?: vscode.OutputChannel
): Promise<void> {
  const resourceTarget = resourceTargetForWorkspace();
  const npmCfg = vscode.workspace.getConfiguration("npm", folder.uri);

  if (getScopedConfigValue<string>(npmCfg, "autoDetect", resourceTarget) !== "off") {
    await safeUpdateConfig(npmCfg, "npm", "autoDetect", "off", resourceTarget, output);
  }

  const excludeMerged = mergeNpmExclude(
    getScopedConfigValue(npmCfg, "exclude", resourceTarget)
  );
  if (excludeMerged.changed) {
    await safeUpdateConfig(npmCfg, "npm", "exclude", excludeMerged.value, resourceTarget, output);
  }

  const explorerMerged = mergeStringArray(
    getScopedConfigValue(npmCfg, "scriptExplorerExclude", resourceTarget),
    NPM_EXCLUDE_GLOB
  );
  if (explorerMerged.changed) {
    await safeUpdateConfig(
      npmCfg,
      "npm",
      "scriptExplorerExclude",
      explorerMerged.value,
      resourceTarget,
      output
    );
  }

  // `files.associations` is window-scoped in VS Code, so it MUST target `Workspace` (not `WorkspaceFolder`).
  const filesCfg = vscode.workspace.getConfiguration("files");
  const pattern = packageJsonAssociationPattern(folder);
  const assocMerged = mergeFileAssociation(
    getScopedConfigValue(filesCfg, "associations", vscode.ConfigurationTarget.Workspace),
    pattern,
    TUI_GAME_PACKAGE_LANGUAGE_ID
  );
  if (assocMerged.changed) {
    await safeUpdateConfig(
      filesCfg,
      "files",
      "associations",
      assocMerged.value,
      vscode.ConfigurationTarget.Workspace,
      output
    );
  }
}

/**
 * Apply window-scoped npm / TypeScript suppression at Workspace target
 * when at least one workspace folder is a TUI GAME project.
 */
export async function applyWorkspaceNpmSuppression(
  hasAnyTuiGameFolder: boolean,
  output?: vscode.OutputChannel
): Promise<void> {
  if (!hasAnyTuiGameFolder) {
    return;
  }

  const npmCfg = vscode.workspace.getConfiguration("npm");
  if (npmCfg.inspect<boolean>("fetchOnlinePackageInfo")?.workspaceValue !== false) {
    await safeUpdateConfig(
      npmCfg,
      "npm",
      "fetchOnlinePackageInfo",
      false,
      vscode.ConfigurationTarget.Workspace,
      output
    );
  }
  if (npmCfg.inspect<boolean>("scriptHover")?.workspaceValue !== false) {
    await safeUpdateConfig(
      npmCfg,
      "npm",
      "scriptHover",
      false,
      vscode.ConfigurationTarget.Workspace,
      output
    );
  }

  const tsCfg = vscode.workspace.getConfiguration("typescript");
  if (tsCfg.inspect<boolean>("disableAutomaticTypeAcquisition")?.workspaceValue !== true) {
    await safeUpdateConfig(
      tsCfg,
      "typescript",
      "disableAutomaticTypeAcquisition",
      true,
      vscode.ConfigurationTarget.Workspace,
      output
    );
  }
}

/**
 * Revert only the npm suppression settings previously applied by this extension
 * when a folder no longer declares `"package": "tui game"`.
 */
export async function revertNpmSuppression(
  folder: vscode.WorkspaceFolder,
  output?: vscode.OutputChannel
): Promise<void> {
  const resourceTarget = resourceTargetForWorkspace();
  const npmCfg = vscode.workspace.getConfiguration("npm", folder.uri);

  if (getScopedConfigValue<string>(npmCfg, "autoDetect", resourceTarget) === "off") {
    await safeUpdateConfig(npmCfg, "npm", "autoDetect", undefined, resourceTarget, output);
  }

  const excludeCleaned = removeNpmExclude(
    getScopedConfigValue(npmCfg, "exclude", resourceTarget)
  );
  if (excludeCleaned.changed) {
    await safeUpdateConfig(npmCfg, "npm", "exclude", excludeCleaned.value, resourceTarget, output);
  }

  const explorerCleaned = removeFromStringArray(
    getScopedConfigValue(npmCfg, "scriptExplorerExclude", resourceTarget),
    NPM_EXCLUDE_GLOB
  );
  if (explorerCleaned.changed) {
    await safeUpdateConfig(
      npmCfg,
      "npm",
      "scriptExplorerExclude",
      explorerCleaned.value,
      resourceTarget,
      output
    );
  }

  const filesCfg = vscode.workspace.getConfiguration("files");
  const pattern = packageJsonAssociationPattern(folder);
  const assocCleaned = removeFileAssociation(
    getScopedConfigValue(filesCfg, "associations", vscode.ConfigurationTarget.Workspace),
    pattern,
    TUI_GAME_PACKAGE_LANGUAGE_ID
  );
  if (assocCleaned.changed) {
    await safeUpdateConfig(
      filesCfg,
      "files",
      "associations",
      assocCleaned.value,
      vscode.ConfigurationTarget.Workspace,
      output
    );
  }
}

/**
 * Ensure an open root `package.json` document uses `tui-game-package` inside TUI GAME folders
 * (blocking npm JSON schema validation) and falls back to `json` otherwise.
 */
export async function syncPackageDocumentLanguage(
  document: vscode.TextDocument,
  activeTuiGameFolderKeys: ReadonlySet<string>,
  output?: vscode.OutputChannel
): Promise<void> {
  if (document.uri.scheme !== "file") {
    return;
  }
  if (path.basename(document.uri.fsPath).toLowerCase() !== "package.json") {
    return;
  }

  const dirKey = normalizeFolderKey(path.dirname(document.uri.fsPath));
  const isTuiGameRoot = activeTuiGameFolderKeys.has(dirKey);

  try {
    if (isTuiGameRoot && document.languageId !== TUI_GAME_PACKAGE_LANGUAGE_ID) {
      await vscode.languages.setTextDocumentLanguage(document, TUI_GAME_PACKAGE_LANGUAGE_ID);
    } else if (!isTuiGameRoot && document.languageId === TUI_GAME_PACKAGE_LANGUAGE_ID) {
      await vscode.languages.setTextDocumentLanguage(document, "json");
    }
  } catch (error) {
    output?.appendLine(
      `[warn] Failed to update language mode for ${document.uri.fsPath}: ${String(error)}`
    );
  }
}
