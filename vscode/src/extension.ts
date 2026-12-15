import * as path from "node:path";
import * as vscode from "vscode";
import {
  TuiGamePackageType,
  inspectTuiGameFolder,
  normalizeFolderKey,
} from "./core/projectDetector";
import { SupportedLocale, formatMessage, resolveLocale } from "./i18n";
import { LuaI18nFeatureProvider, LuaI18nFolderContext } from "./i18n/luaI18nProvider";
import { applyLuaBridge, revertLuaBridge } from "./lua/luaBridge";
import { LuaEventDataFolderContext, LuaEventDataProvider } from "./lua/luaEventDataProvider";
import {
  LuaLifecycleFeatureProvider,
  LuaLifecycleFolderContext,
} from "./lua/luaLifecycleProvider";
import {
  LuaPatternFeatureProvider,
  LuaPatternFolderContext,
} from "./lua/luaPatternProvider";
import { TuiGameLuaOptionsProvider } from "./lua/luaOptionsProvider";
import {
  TUI_GAME_SEMANTIC_LEGEND,
  TuiGameLuaSemanticTokensProvider,
} from "./lua/luaSemanticTokens";
import {
  ActiveFolderState,
  ManifestDiagnosticsProvider,
} from "./manifest/diagnosticsProvider";
import {
  ManifestIntellisenseFolderContext,
  ManifestIntellisenseProvider,
} from "./manifest/manifestIntellisenseProvider";
import { checkRequiredPackageItems } from "./manifest/requiredFilesChecker";
import { TUI_GAME_PACKAGE_LANGUAGE_ID } from "./npm/npmConfig";
import {
  applyNpmSuppression,
  applyWorkspaceNpmSuppression,
  revertNpmSuppression,
  syncPackageDocumentLanguage,
} from "./npm/npmSuppressor";
import {
  LuaPathFeatureProvider,
  LuaPathFolderContext,
} from "./paths/luaPathProvider";
import {
  RichTextFeatureProvider,
  RichTextFolderContext,
} from "./richText/richTextProvider";
import { ColorPickerFolderContext, TuiGameColorProvider } from "./theme/colorProvider";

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
  const activeFolderTypes = new Map<string, TuiGamePackageType | undefined>();
  const notifiedMissingSignatures = new Map<string, string>();
  const manifestDiagnostics = new ManifestDiagnosticsProvider();
  const manifestIntellisense = new ManifestIntellisenseProvider();
  const richTextProvider = new RichTextFeatureProvider();
  const luaPathProvider = new LuaPathFeatureProvider();
  const luaI18nProvider = new LuaI18nFeatureProvider();
  const luaLifecycleProvider = new LuaLifecycleFeatureProvider();
  const luaPatternProvider = new LuaPatternFeatureProvider();
  const luaEventDataProvider = new LuaEventDataProvider();
  const colorProvider = new TuiGameColorProvider();
  context.subscriptions.push(
    manifestDiagnostics,
    richTextProvider,
    luaPathProvider,
    luaI18nProvider,
    luaLifecycleProvider,
    luaPatternProvider,
    luaEventDataProvider
  );

  const checkAndNotifyMissingRequiredItems = (
    folder: vscode.WorkspaceFolder,
    packageType: TuiGamePackageType | undefined,
    locale: SupportedLocale,
    enabled: boolean
  ): void => {
    const folderKey = normalizeFolderKey(folder.uri.fsPath);
    if (!enabled || !packageType) {
      notifiedMissingSignatures.delete(folderKey);
      return;
    }
    const result = checkRequiredPackageItems(folder.uri.fsPath, packageType);
    if (result.allMissing.length === 0) {
      notifiedMissingSignatures.delete(folderKey);
      return;
    }
    if (notifiedMissingSignatures.get(folderKey) === result.signature) {
      return;
    }
    notifiedMissingSignatures.set(folderKey, result.signature);
    const msgKey =
      packageType === "game"
        ? "missingRequiredPackageItemsGame"
        : "missingRequiredPackageItemsScreensaver";
    void vscode.window.showErrorMessage(
      formatMessage(locale, msgKey, {
        folder: folder.name,
        items: result.allMissing.join("、"),
      })
    );
  };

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
    ),
    vscode.languages.registerCompletionItemProvider(
      { language: "lua", scheme: "file" },
      luaPathProvider,
      "\"",
      "'",
      "/",
      "."
    ),
    vscode.languages.registerDocumentLinkProvider(
      { language: "lua", scheme: "file" },
      luaPathProvider
    ),
    vscode.languages.registerCodeActionsProvider(
      { language: "lua", scheme: "file" },
      luaLifecycleProvider,
      { providedCodeActionKinds: [vscode.CodeActionKind.QuickFix] }
    ),
    vscode.languages.registerCompletionItemProvider(
      { language: "lua", scheme: "file" },
      luaLifecycleProvider,
      " "
    ),
    vscode.languages.registerCompletionItemProvider(
      [
        { language: "json", scheme: "file" },
        { language: "jsonc", scheme: "file" },
        { language: TUI_GAME_PACKAGE_LANGUAGE_ID, scheme: "file" },
      ],
      manifestIntellisense,
      '"',
      ":",
      " ",
      "[",
      ","
    ),
    vscode.languages.registerHoverProvider(
      [
        { language: "json", scheme: "file" },
        { language: "jsonc", scheme: "file" },
        { language: TUI_GAME_PACKAGE_LANGUAGE_ID, scheme: "file" },
      ],
      manifestIntellisense
    ),
    vscode.languages.registerCompletionItemProvider(
      { language: "lua", scheme: "file" },
      luaI18nProvider,
      '"',
      "'",
      "."
    ),
    vscode.languages.registerHoverProvider(
      { language: "lua", scheme: "file" },
      luaI18nProvider
    ),
    vscode.languages.registerDocumentLinkProvider(
      { language: "lua", scheme: "file" },
      luaI18nProvider
    ),
    vscode.languages.registerCompletionItemProvider(
      { language: "lua", scheme: "file" },
      luaEventDataProvider,
      ".",
      '"',
      "'",
      " "
    ),
    vscode.languages.registerHoverProvider(
      { language: "lua", scheme: "file" },
      luaEventDataProvider
    ),
    vscode.languages.registerColorProvider(
      [
        { language: "lua", scheme: "file" },
        { language: "json", scheme: "file" },
        { language: "jsonc", scheme: "file" },
        { language: TUI_GAME_PACKAGE_LANGUAGE_ID, scheme: "file" },
      ],
      colorProvider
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
    const manifestIntellisenseContexts: ManifestIntellisenseFolderContext[] = [];
    const richTextContexts: RichTextFolderContext[] = [];
    const luaPathContexts: LuaPathFolderContext[] = [];
    const luaI18nContexts: LuaI18nFolderContext[] = [];
    const luaLifecycleContexts: LuaLifecycleFolderContext[] = [];
    const luaPatternContexts: LuaPatternFolderContext[] = [];
    const luaEventDataContexts: LuaEventDataFolderContext[] = [];
    const colorPickerContexts: ColorPickerFolderContext[] = [];

    for (const folder of folders) {
      const folderKey = normalizeFolderKey(folder.uri.fsPath);
      const info = await inspectTuiGameFolder(folder.uri.fsPath);
      const cfg = vscode.workspace.getConfiguration("tuiGame", folder.uri);
      const locale = resolveFolderLocale(folder);
      const enableNpmSuppression = cfg.get<boolean>("enableNpmSuppression", true);
      const enableLuaBridge = cfg.get<boolean>("enableLuaBridge", true);
      const enableManifestValidation = cfg.get<boolean>("enableManifestValidation", true);
      const enableRichText = cfg.get<boolean>("enableRichText", true);
      const enableLuaPathValidation = cfg.get<boolean>("enableLuaPathValidation", true);
      const enableLuaI18nSupport = cfg.get<boolean>("enableLuaI18nSupport", true);
      const enableLifecycleValidation = cfg.get<boolean>("enableLifecycleValidation", true);
      const enablePatternHighlighting = cfg.get<boolean>("enablePatternHighlighting", true);
      const enableEventDataCompletion = cfg.get<boolean>("enableEventDataCompletion", true);
      const enableColorPicker = cfg.get<boolean>("enableColorPicker", true);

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
        manifestIntellisenseContexts.push({
          folder,
          packageType: info.packageType,
          enabled: enableManifestValidation,
        });
        richTextContexts.push({
          folder,
          packageType: info.packageType,
          locale,
          enabled: enableRichText,
        });
        luaPathContexts.push({
          folder,
          locale,
          enabled: enableLuaPathValidation,
        });
        luaI18nContexts.push({
          folder,
          packageType: info.packageType,
          locale,
          enabled: enableLuaI18nSupport,
        });
        luaLifecycleContexts.push({
          folder,
          packageType: info.packageType,
          locale,
          enabled: enableLifecycleValidation,
        });
        luaPatternContexts.push({
          folder,
          enabled: enablePatternHighlighting,
        });
        luaEventDataContexts.push({
          folder,
          packageType: info.packageType,
          locale,
          enabled: enableEventDataCompletion,
        });
        colorPickerContexts.push({
          folder,
          enabled: enableColorPicker,
        });

        checkAndNotifyMissingRequiredItems(
          folder,
          info.packageType,
          locale,
          enableManifestValidation
        );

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
    activeFolderTypes.clear();
    for (const key of nextActiveKeys) {
      activeFolderKeys.add(key);
    }
    for (const state of activeStates) {
      const key = normalizeFolderKey(state.folder.uri.fsPath);
      activeFolderLocales.set(key, state.locale);
      activeFolderTypes.set(key, state.packageType);
    }
    for (const cachedKey of [...notifiedMissingSignatures.keys()]) {
      if (!activeFolderKeys.has(cachedKey)) {
        notifiedMissingSignatures.delete(cachedKey);
      }
    }
    optionsProvider.clearCache();

    const hasAny = activeFolderKeys.size > 0;
    await applyWorkspaceNpmSuppression(hasAny, output);
    await vscode.commands.executeCommand("setContext", CONTEXT_IS_TUI_GAME, hasAny);

    for (const doc of vscode.workspace.textDocuments) {
      await syncPackageDocumentLanguage(doc, activeFolderKeys, output);
    }

    await manifestDiagnostics.refreshAll(activeStates);
    manifestIntellisense.refreshFolders(manifestIntellisenseContexts);
    richTextProvider.refreshAll(richTextContexts);
    luaPathProvider.refreshAll(luaPathContexts);
    luaI18nProvider.refreshFolders(luaI18nContexts);
    luaLifecycleProvider.refreshAll(luaLifecycleContexts);
    luaPatternProvider.refreshAll(luaPatternContexts);
    luaEventDataProvider.refreshFolders(luaEventDataContexts);
    colorProvider.refreshFolders(colorPickerContexts);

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
  // Watch package assets & scripts so path/i18n/required-dir checks update immediately.
  const resourceWatcher = vscode.workspace.createFileSystemWatcher("**/{assets,scripts}/**");
  const scriptsDirWatcher = vscode.workspace.createFileSystemWatcher("**/scripts");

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
    if (folder) {
      const folderKey = normalizeFolderKey(folder.uri.fsPath);
      if (lowerName === "actions.json") {
        richTextProvider.invalidateActions(folderKey);
        luaEventDataProvider.invalidateActionsForFolder(folderKey);
      }
      if (lowerName === "game.json") {
        luaI18nProvider.invalidateFolder(folderKey);
      }
      if (lowerName === "game.json" || lowerName === "screensaver.json") {
        luaLifecycleProvider.revalidateFolderByKey(folderKey);
      }
      if (activeFolderKeys.has(folderKey)) {
        const enableManifest = vscode.workspace
          .getConfiguration("tuiGame", folder.uri)
          .get<boolean>("enableManifestValidation", true);
        checkAndNotifyMissingRequiredItems(
          folder,
          activeFolderTypes.get(folderKey),
          activeFolderLocales.get(folderKey) ?? resolveFolderLocale(folder),
          enableManifest
        );
      }
    }
    if (deleted) {
      manifestDiagnostics.clearUri(uri);
    } else {
      void manifestDiagnostics.validateFileUri(uri);
    }
  };

  const handleScriptsDirFsEvent = (uri: vscode.Uri): void => {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) {
      return;
    }
    if (normalizeFolderKey(path.dirname(uri.fsPath)) !== normalizeFolderKey(folder.uri.fsPath)) {
      return;
    }
    const folderKey = normalizeFolderKey(folder.uri.fsPath);
    if (!activeFolderKeys.has(folderKey)) {
      return;
    }
    const enableManifest = vscode.workspace
      .getConfiguration("tuiGame", folder.uri)
      .get<boolean>("enableManifestValidation", true);
    checkAndNotifyMissingRequiredItems(
      folder,
      activeFolderTypes.get(folderKey),
      activeFolderLocales.get(folderKey) ?? resolveFolderLocale(folder),
      enableManifest
    );
    void manifestDiagnostics.revalidateFolderByKey(folderKey);
    luaPathProvider.revalidateFolderByKey(folderKey);
    luaLifecycleProvider.revalidateFolderByKey(folderKey);
  };

  const handleResourceFsEvent = (uri: vscode.Uri): void => {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) {
      return;
    }
    const folderKey = normalizeFolderKey(folder.uri.fsPath);
    if (activeFolderKeys.has(folderKey)) {
      void manifestDiagnostics.revalidateFolderByKey(folderKey);
      luaPathProvider.revalidateFolderByKey(folderKey);
      luaI18nProvider.invalidateFolder(folderKey);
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
    scriptsDirWatcher,
    scriptsDirWatcher.onDidCreate(handleScriptsDirFsEvent),
    scriptsDirWatcher.onDidDelete(handleScriptsDirFsEvent),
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
      luaPathProvider.updateDocumentDiagnostics(doc);
      luaI18nProvider.validateDocument(doc);
      luaLifecycleProvider.updateDocumentDiagnostics(doc);
      luaEventDataProvider.validateDocument(doc);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      luaPathProvider.clearUri(doc.uri);
      luaI18nProvider.clearDocument(doc.uri);
      luaLifecycleProvider.clearUri(doc.uri);
      luaEventDataProvider.clearDocument(doc.uri);
    }),
    vscode.workspace.onDidChangeTextDocument((event) => {
      if (isRootManifestFile(event.document.uri)) {
        manifestDiagnostics.validateOpenDocument(event.document);
        const lowerName = path.basename(event.document.uri.fsPath).toLowerCase();
        const folder = vscode.workspace.getWorkspaceFolder(event.document.uri);
        if (folder) {
          const folderKey = normalizeFolderKey(folder.uri.fsPath);
          if (lowerName === "actions.json") {
            luaEventDataProvider.invalidateActionsForFolder(folderKey);
          }
          if (lowerName === "game.json" || lowerName === "screensaver.json") {
            luaLifecycleProvider.revalidateFolderByKey(folderKey);
          }
        }
      } else if (event.document.languageId === "lua" && event.document.uri.scheme === "file") {
        const folder = vscode.workspace.getWorkspaceFolder(event.document.uri);
        if (folder) {
          const folderKey = normalizeFolderKey(folder.uri.fsPath);
          if (activeFolderKeys.has(folderKey)) {
            void manifestDiagnostics.revalidateFolderByKey(folderKey);
          }
        }
        luaPathProvider.updateDocumentDiagnostics(event.document);
        luaI18nProvider.validateDocument(event.document);
        luaLifecycleProvider.updateDocumentDiagnostics(event.document);
        luaEventDataProvider.validateDocument(event.document);
      }
      richTextProvider.updateDocumentDiagnostics(event.document);
      for (const editor of vscode.window.visibleTextEditors) {
        if (editor.document.uri.toString() === event.document.uri.toString()) {
          richTextProvider.updateEditorDecorations(editor);
          luaPatternProvider.updateEditorDecorations(editor);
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
            const folderKey = normalizeFolderKey(folder.uri.fsPath);
            richTextProvider.invalidateActions(folderKey);
            luaEventDataProvider.invalidateActionsForFolder(folderKey);
          }
        }
        if (lowerName === "game.json") {
          const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
          if (folder) {
            luaI18nProvider.invalidateFolder(normalizeFolderKey(folder.uri.fsPath));
          }
        }
        manifestDiagnostics.validateOpenDocument(doc);
      } else if (doc.uri.scheme === "file" && doc.uri.fsPath.toLowerCase().endsWith(".json")) {
        const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
        if (folder) {
          const folderKey = normalizeFolderKey(folder.uri.fsPath);
          if (activeFolderKeys.has(folderKey)) {
            luaI18nProvider.invalidateFolder(folderKey);
          }
        }
      }
    }),
    vscode.window.onDidChangeActiveTextEditor((editor) => {
      if (editor) {
        richTextProvider.updateEditorDecorations(editor);
        luaPatternProvider.updateEditorDecorations(editor);
      }
    }),
    vscode.window.onDidChangeVisibleTextEditors((editors) => {
      for (const editor of editors) {
        richTextProvider.updateEditorDecorations(editor);
        luaPatternProvider.updateEditorDecorations(editor);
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
