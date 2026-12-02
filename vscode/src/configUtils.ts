import * as vscode from "vscode";

/**
 * Choose the appropriate configuration target for a resource-scoped setting.
 *
 * In single-folder workspaces `Workspace` writes directly to `<folder>/.vscode/settings.json`
 * without scope restrictions; in multi-root workspaces `WorkspaceFolder` isolates per-folder config.
 */
export function resourceTargetForWorkspace(): vscode.ConfigurationTarget {
  const folderCount = vscode.workspace.workspaceFolders?.length ?? 0;
  return folderCount > 1
    ? vscode.ConfigurationTarget.WorkspaceFolder
    : vscode.ConfigurationTarget.Workspace;
}

/**
 * Read the value currently configured at the target scope (folder or workspace).
 */
export function getScopedConfigValue<T>(
  config: vscode.WorkspaceConfiguration,
  key: string,
  target: vscode.ConfigurationTarget
): T | undefined {
  const inspected = config.inspect<T>(key);
  if (!inspected) {
    return undefined;
  }
  if (target === vscode.ConfigurationTarget.WorkspaceFolder) {
    return inspected.workspaceFolderValue;
  }
  return inspected.workspaceValue ?? inspected.workspaceFolderValue;
}

/**
 * Update a VS Code setting safely, falling back from `WorkspaceFolder` to `Workspace`
 * if the setting only supports window scope, and logging errors instead of aborting activation.
 */
export async function safeUpdateConfig(
  config: vscode.WorkspaceConfiguration,
  sectionName: string,
  key: string,
  value: unknown,
  target: vscode.ConfigurationTarget,
  output?: vscode.OutputChannel
): Promise<boolean> {
  try {
    await config.update(key, value, target);
    return true;
  } catch (error) {
    if (target === vscode.ConfigurationTarget.WorkspaceFolder) {
      try {
        await config.update(key, value, vscode.ConfigurationTarget.Workspace);
        return true;
      } catch (fallbackError) {
        output?.appendLine(
          `[warn] Failed to update ${sectionName}.${key}: ${String(fallbackError)}`
        );
        return false;
      }
    }
    output?.appendLine(`[warn] Failed to update ${sectionName}.${key}: ${String(error)}`);
    return false;
  }
}
