import * as path from "node:path";
import * as vscode from "vscode";
import { applyLuaBridge, revertLuaBridge } from "./luaBridge";
import {
  TUI_GAME_SEMANTIC_LEGEND,
  TuiGameLuaSemanticTokensProvider,
} from "./luaSemanticTokens";
import { TUI_GAME_PACKAGE_LANGUAGE_ID } from "./npmConfig";
import {
  applyNpmSuppression,
  applyWorkspaceNpmSuppression,
  revertNpmSuppression,
  syncPackageDocumentLanguage,
} from "./npmSuppressor";
import { isTuiGameFolder, normalizeFolderKey } from "./projectDetector";

const CONTEXT_IS_TUI_GAME = "tuiGame.isTuiGameWorkspace";

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  const output = vscode.window.createOutputChannel("TUI GAME");
  context.subscriptions.push(output);
  output.appendLine("[info] TUI GAME extension activating...");

  const activeFolderKeys = new Set<string>();

  const statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  statusBarItem.text = "$(game) TUI GAME";
  statusBarItem.tooltip =
    "TUI GAME package detected (Lua 5.4 sandbox active, npm scanning suppressed)";
  statusBarItem.command = "tuiGame.refreshWorkspace";
  context.subscriptions.push(statusBarItem);

  const semanticProvider = new TuiGameLuaSemanticTokensProvider(() => activeFolderKeys);
  context.subscriptions.push(
    semanticProvider,
    vscode.languages.registerDocumentSemanticTokensProvider(
      { language: "lua", scheme: "file" },
      semanticProvider,
      TUI_GAME_SEMANTIC_LEGEND
    )
  );

  // Basic JSON formatting for `tui-game-package` so root `package.json` stays convenient to edit.
  context.subscriptions.push(
    vscode.languages.registerDocumentFormattingEditProvider(TUI_GAME_PACKAGE_LANGUAGE_ID, {
      provideDocumentFormattingEdits(document, options) {
        try {
          const parsed = JSON.parse(document.getText());
          const indent = options.insertSpaces ? options.tabSize : "\t";
          const formatted = `${JSON.stringify(parsed, null, indent)}\n`;
          const fullRange = new vscode.Range(
            document.positionAt(0),
            document.positionAt(document.getText().length)
          );
          return [vscode.TextEdit.replace(fullRange, formatted)];
        } catch {
          return [];
        }
      },
    })
  );

  let refreshInFlight: Promise<void> | undefined;

  const refreshWorkspace = async (): Promise<void> => {
    const folders = vscode.workspace.workspaceFolders ?? [];
    const nextActiveKeys = new Set<string>();

    for (const folder of folders) {
      const folderKey = normalizeFolderKey(folder.uri.fsPath);
      const matched = await isTuiGameFolder(folder.uri.fsPath);
      const cfg = vscode.workspace.getConfiguration("tuiGame", folder.uri);
      const enableNpmSuppression = cfg.get<boolean>("enableNpmSuppression", true);
      const enableLuaBridge = cfg.get<boolean>("enableLuaBridge", true);

      if (matched) {
        output.appendLine(`[info] Detected TUI GAME package at ${folder.uri.fsPath}`);
        nextActiveKeys.add(folderKey);
        if (enableNpmSuppression) {
          await applyNpmSuppression(folder, output);
        }
        if (enableLuaBridge) {
          await applyLuaBridge(context, folder, output);
        }
      } else if (activeFolderKeys.has(folderKey)) {
        output.appendLine(`[info] Reverted TUI GAME environment for ${folder.uri.fsPath}`);
        await revertNpmSuppression(folder, output);
        await revertLuaBridge(context, folder, output);
      }
    }

    activeFolderKeys.clear();
    for (const key of nextActiveKeys) {
      activeFolderKeys.add(key);
    }

    const hasAny = activeFolderKeys.size > 0;
    await applyWorkspaceNpmSuppression(hasAny, output);
    await vscode.commands.executeCommand("setContext", CONTEXT_IS_TUI_GAME, hasAny);

    for (const doc of vscode.workspace.textDocuments) {
      await syncPackageDocumentLanguage(doc, activeFolderKeys, output);
    }

    if (hasAny) {
      statusBarItem.show();
    } else {
      statusBarItem.hide();
    }
    semanticProvider.refresh();
  };

  const scheduleRefresh = (): Promise<void> => {
    refreshInFlight = (refreshInFlight ?? Promise.resolve())
      .then(refreshWorkspace)
      .catch((error) => {
        output.appendLine(`[error] Refresh failed: ${String(error)}`);
      });
    return refreshInFlight;
  };

  // Watch root `package.json` across workspace folders.
  const packageWatcher = vscode.workspace.createFileSystemWatcher("**/package.json");
  const isWorkspaceRootPackage = (uri: vscode.Uri): boolean => {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) {
      return false;
    }
    return normalizeFolderKey(path.dirname(uri.fsPath)) === normalizeFolderKey(folder.uri.fsPath);
  };

  context.subscriptions.push(
    packageWatcher,
    packageWatcher.onDidCreate((uri) => {
      if (isWorkspaceRootPackage(uri)) {
        void scheduleRefresh();
      }
    }),
    packageWatcher.onDidChange((uri) => {
      if (isWorkspaceRootPackage(uri)) {
        void scheduleRefresh();
      }
    }),
    packageWatcher.onDidDelete((uri) => {
      if (isWorkspaceRootPackage(uri)) {
        void scheduleRefresh();
      }
    }),
    vscode.workspace.onDidChangeWorkspaceFolders(() => {
      void scheduleRefresh();
    }),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      void syncPackageDocumentLanguage(doc, activeFolderKeys, output);
    }),
    vscode.commands.registerCommand("tuiGame.refreshWorkspace", async () => {
      await scheduleRefresh();
      const count = activeFolderKeys.size;
      if (count > 0) {
        vscode.window.showInformationMessage(
          `TUI GAME environment active for ${count} workspace folder(s).`
        );
      } else {
        vscode.window.showInformationMessage(
          'No root package.json with "package": "tui game" found in this workspace.'
        );
      }
    })
  );

  await scheduleRefresh();
}

export function deactivate(): void {
  // All disposables are registered on `context.subscriptions`.
}
