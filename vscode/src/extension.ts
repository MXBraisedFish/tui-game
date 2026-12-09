import * as path from "node:path";
import * as vscode from "vscode";
import {
  TuiGamePackageType,
  inspectTuiGameFolder,
  normalizeFolderKey,
} from "./core/projectDetector";
import { SupportedLocale, formatMessage, resolveLocale } from "./i18n";
import { applyLuaBridge, revertLuaBridge } from "./lua/luaBridge";
import { TuiGameLuaOptionsProvider } from "./lua/luaOptionsProvider";
import {
  TUI_GAME_SEMANTIC_LEGEND,
  TuiGameLuaSemanticTokensProvider,
} from "./lua/luaSemanticTokens";
import {
  ActiveFolderState,
  ManifestDiagnosticsProvider,
} from "./manifest/diagnosticsProvider";
import { TUI_GAME_PACKAGE_LANGUAGE_ID } from "./npm/npmConfig";
import {
  applyNpmSuppression,
  applyWorkspaceNpmSuppression,
  revertNpmSuppression,
  syncPackageDocumentLanguage,
} from "./npm/npmSuppressor";
import {
  RichTextFeatureProvider,
  RichTextFolderContext,
} from "./richText/richTextProvider";

const CONTEXT_IS_TUI_GAME = "tuiGame.isTuiGameWorkspace";
const WATCHED_MANIFEST_FILES = new Set([
  "package.json",
  "display.json",
  "game.json",
  "screensaver.json",
  "actions.json",
]);

function resolveFolderLocale(folder?: vscode.WorkspaceFolder): SupportedLocale {
  const pref = vscode.workspace
    .getConfiguration("tuiGame", folder?.uri)
    .get<string>("language", "auto");
  return resolveLocale(pref, vscode.env.language);
}

function statusTooltipForTypes(
  types: readonly (TuiGamePackageType | undefined)[],
  locale: SupportedLocale
): string {
  const unique = new Set(types.filter((t): t is TuiGamePackageType => t !== undefined));
  if (unique.size === 1 && unique.has("game")) {
    return formatMessage(locale, "statusBarTooltipGame");
  }
  if (unique.size === 1 && unique.has("screensaver")) {
    return formatMessage(locale, "statusBarTooltipScreensaver");
  }
  return formatMessage(locale, "statusBarTooltipUnknown");
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  const output = vscode.window.createOutputChannel("TUI GAME");
  context.subscriptions.push(output);
  output.appendLine("[info] TUI GAME extension activating...");

  const activeFolderKeys = new Set<string>();
  const activeFolderLocales = new Map<string, SupportedLocale>();
  const manifestDiagnostics = new ManifestDiagnosticsProvider();
  const richTextProvider = new RichTextFeatureProvider();
  context.subscriptions.push(manifestDiagnostics, richTextProvider);

  const statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  statusBarItem.command = "tuiGame.refreshWorkspace";
  context.subscriptions.push(statusBarItem);

  const semanticProvider = new TuiGameLuaSemanticTokensProvider(() => activeFolderKeys);
  const optionsProvider = new TuiGameLuaOptionsProvider(context.extensionPath, (folderKey) =>
    activeFolderLocales.get(folderKey)
  );
  context.subscriptions.push(
    semanticProvider,
    vscode.languages.registerDocumentSemanticTokensProvider(
      { language: "lua", scheme: "file" },
      semanticProvider,
      TUI_GAME_SEMANTIC_LEGEND
    ),
    vscode.languages.registerSignatureHelpProvider(
      { language: "lua", scheme: "file" },
      optionsProvider,
      {
        triggerCharacters: ["(", ",", "{", "="],
        retriggerCharacters: [",", " "],
      }
    ),
    vscode.languages.registerCompletionItemProvider(
      { language: "lua", scheme: "file" },
      optionsProvider,
      "{",
      ",",
      "=",
      " "
    ),
    vscode.languages.registerCompletionItemProvider(
      [
        { language: "lua", scheme: "file" },
        { language: "json", scheme: "file" },
        { language: "jsonc", scheme: "file" },
        { language: TUI_GAME_PACKAGE_LANGUAGE_ID, scheme: "file" },
      ],
      richTextProvider,
      "<",
      "/",
      ":",
      "{"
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
    const activeStates: ActiveFolderState[] = [];
    const richTextContexts: RichTextFolderContext[] = [];

    for (const folder of folders) {
      const folderKey = normalizeFolderKey(folder.uri.fsPath);
      const info = await inspectTuiGameFolder(folder.uri.fsPath);
      const cfg = vscode.workspace.getConfiguration("tuiGame", folder.uri);
      const locale = resolveFolderLocale(folder);
      const enableNpmSuppression = cfg.get<boolean>("enableNpmSuppression", true);
      const enableLuaBridge = cfg.get<boolean>("enableLuaBridge", true);
      const enableManifestValidation = cfg.get<boolean>("enableManifestValidation", true);
      const enableRichText = cfg.get<boolean>("enableRichText", true);

      if (info.isTuiGame) {
        output.appendLine(
          `[info] Detected TUI GAME package at ${folder.uri.fsPath} (type=${info.packageType ?? "unknown"}, locale=${locale})`
        );
        nextActiveKeys.add(folderKey);
        activeStates.push({
          folder,
          packageType: info.packageType,
          locale,
          enableValidation: enableManifestValidation,
        });
        richTextContexts.push({
          folder,
          packageType: info.packageType,
          locale,
          enabled: enableRichText,
        });

        if (enableNpmSuppression) {
          await applyNpmSuppression(folder, output);
        }
        if (enableLuaBridge) {
          await applyLuaBridge(context, folder, locale, output);
        }
      } else if (activeFolderKeys.has(folderKey)) {
        output.appendLine(`[info] Reverted TUI GAME environment for ${folder.uri.fsPath}`);
        await revertNpmSuppression(folder, output);
        await revertLuaBridge(context, folder, output);
      }
    }

    activeFolderKeys.clear();
    activeFolderLocales.clear();
    for (const key of nextActiveKeys) {
      activeFolderKeys.add(key);
    }
    for (const state of activeStates) {
      activeFolderLocales.set(normalizeFolderKey(state.folder.uri.fsPath), state.locale);
    }
    optionsProvider.clearCache();

    const hasAny = activeFolderKeys.size > 0;
    await applyWorkspaceNpmSuppression(hasAny, output);
    await vscode.commands.executeCommand("setContext", CONTEXT_IS_TUI_GAME, hasAny);

    for (const doc of vscode.workspace.textDocuments) {
      await syncPackageDocumentLanguage(doc, activeFolderKeys, output);
    }

    await manifestDiagnostics.refreshAll(activeStates);
    richTextProvider.refreshAll(richTextContexts);

    const uiLocale = resolveFolderLocale(folders[0]);
    if (hasAny) {
      statusBarItem.text = formatMessage(uiLocale, "statusBarText");
      statusBarItem.tooltip = statusTooltipForTypes(
        activeStates.map((s) => s.packageType),
        uiLocale
      );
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

  const isRootManifestFile = (uri: vscode.Uri): boolean => {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) {
      return false;
    }
    const fileName = path.basename(uri.fsPath).toLowerCase();
    if (!WATCHED_MANIFEST_FILES.has(fileName)) {
      return false;
    }
    return normalizeFolderKey(path.dirname(uri.fsPath)) === normalizeFolderKey(folder.uri.fsPath);
  };

  // Watch all root JSON config files across workspace folders.
  const manifestWatcher = vscode.workspace.createFileSystemWatcher(
    "**/{package,display,game,screensaver,actions}.json"
  );
  // Watch package assets & scripts so path/i18n checks update immediately when files are added/edited.
  const resourceWatcher = vscode.workspace.createFileSystemWatcher("**/{assets,scripts}/**");

  const handleManifestFsEvent = (uri: vscode.Uri, deleted: boolean): void => {
    if (!isRootManifestFile(uri)) {
      return;
    }
    const lowerName = path.basename(uri.fsPath).toLowerCase();
    if (lowerName === "package.json") {
      void scheduleRefresh();
      return;
    }
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (lowerName === "actions.json" && folder) {
      richTextProvider.invalidateActions(normalizeFolderKey(folder.uri.fsPath));
    }
    if (deleted) {
      manifestDiagnostics.clearUri(uri);
    } else {
      void manifestDiagnostics.validateFileUri(uri);
    }
  };

  const handleResourceFsEvent = (uri: vscode.Uri): void => {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) {
      return;
    }
    const folderKey = normalizeFolderKey(folder.uri.fsPath);
    if (activeFolderKeys.has(folderKey)) {
      void manifestDiagnostics.revalidateFolderByKey(folderKey);
    }
  };

  context.subscriptions.push(
    manifestWatcher,
    manifestWatcher.onDidCreate((uri) => handleManifestFsEvent(uri, false)),
    manifestWatcher.onDidChange((uri) => handleManifestFsEvent(uri, false)),
    manifestWatcher.onDidDelete((uri) => handleManifestFsEvent(uri, true)),
    resourceWatcher,
    resourceWatcher.onDidCreate(handleResourceFsEvent),
    resourceWatcher.onDidChange(handleResourceFsEvent),
    resourceWatcher.onDidDelete(handleResourceFsEvent),
    vscode.workspace.onDidChangeWorkspaceFolders(() => {
      void scheduleRefresh();
    }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("tuiGame")) {
        void scheduleRefresh();
      }
    }),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      void syncPackageDocumentLanguage(doc, activeFolderKeys, output);
      manifestDiagnostics.validateOpenDocument(doc);
      richTextProvider.updateDocumentDiagnostics(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((event) => {
      if (isRootManifestFile(event.document.uri)) {
        manifestDiagnostics.validateOpenDocument(event.document);
      } else if (event.document.languageId === "lua" && event.document.uri.scheme === "file") {
        const folder = vscode.workspace.getWorkspaceFolder(event.document.uri);
        if (folder) {
          const folderKey = normalizeFolderKey(folder.uri.fsPath);
          if (activeFolderKeys.has(folderKey)) {
            void manifestDiagnostics.revalidateFolderByKey(folderKey);
          }
        }
      }
      richTextProvider.updateDocumentDiagnostics(event.document);
      for (const editor of vscode.window.visibleTextEditors) {
        if (editor.document.uri.toString() === event.document.uri.toString()) {
          richTextProvider.updateEditorDecorations(editor);
        }
      }
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (isRootManifestFile(doc.uri)) {
        const lowerName = path.basename(doc.uri.fsPath).toLowerCase();
        if (lowerName === "package.json") {
          void scheduleRefresh();
          return;
        }
        if (lowerName === "actions.json") {
          const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
          if (folder) {
            richTextProvider.invalidateActions(normalizeFolderKey(folder.uri.fsPath));
          }
        }
        manifestDiagnostics.validateOpenDocument(doc);
      }
    }),
    vscode.window.onDidChangeActiveTextEditor((editor) => {
      if (editor) {
        richTextProvider.updateEditorDecorations(editor);
      }
    }),
    vscode.window.onDidChangeVisibleTextEditors((editors) => {
      for (const editor of editors) {
        richTextProvider.updateEditorDecorations(editor);
      }
    }),
    vscode.commands.registerCommand("tuiGame.refreshWorkspace", async () => {
      await scheduleRefresh();
      const uiLocale = resolveFolderLocale(vscode.workspace.workspaceFolders?.[0]);
      const count = activeFolderKeys.size;
      if (count > 0) {
        vscode.window.showInformationMessage(
          formatMessage(uiLocale, "refreshActiveNotice", { count })
        );
      } else {
        vscode.window.showInformationMessage(formatMessage(uiLocale, "refreshEmptyNotice"));
      }
    })
  );

  await scheduleRefresh();
}

export function deactivate(): void {
  // All disposables are registered on `context.subscriptions`.
}
