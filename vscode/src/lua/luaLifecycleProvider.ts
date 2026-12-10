import * as vscode from "vscode";
import { TuiGamePackageType, normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale, formatMessage } from "../i18n";
import { resolveConfiguredEntryScriptPath } from "../manifest/requiredFilesChecker";
import { LuaLifecycleIssue, analyzeLuaLifecycle } from "./luaLifecycleAnalyzer";
import { ALL_LIFECYCLE_CALLBACK_NAMES, LIFECYCLE_CALLBACK_SPECS } from "./luaLifecycleSpec";

export interface LuaLifecycleFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly packageType: TuiGamePackageType | undefined;
  readonly locale: SupportedLocale;
  readonly enabled: boolean;
}

const DIAGNOSTIC_SOURCE = "TUI GAME Lifecycle";

function readOpenEditorText(absPath: string): string | undefined {
  const targetKey = normalizeFolderKey(absPath);
  const doc = vscode.workspace.textDocuments.find(
    (item) => item.uri.scheme === "file" && normalizeFolderKey(item.uri.fsPath) === targetKey
  );
  return doc?.getText();
}

function toVscodeDiagnostic(
  document: vscode.TextDocument,
  issue: LuaLifecycleIssue
): vscode.Diagnostic {
  const start = document.positionAt(issue.start);
  const end = document.positionAt(Math.max(issue.end, issue.start));
  const severity =
    issue.severity === "error"
      ? vscode.DiagnosticSeverity.Error
      : vscode.DiagnosticSeverity.Warning;
  const diag = new vscode.Diagnostic(new vscode.Range(start, end), issue.message, severity);
  diag.source = DIAGNOSTIC_SOURCE;
  diag.code = issue.code;
  return diag;
}

/**
 * VS Code provider for TUI GAME Lua lifecycle diagnostics, parameter QuickFixes,
 * and entry-script callback signature completion.
 */
export class LuaLifecycleFeatureProvider
  implements vscode.CodeActionProvider, vscode.CompletionItemProvider, vscode.Disposable
{
  private readonly diagnostics = vscode.languages.createDiagnosticCollection(
    "tui-game-lua-lifecycle"
  );
  private readonly folderContexts = new Map<string, LuaLifecycleFolderContext>();
  private readonly entryKeyByFolder = new Map<string, string | undefined>();
  private readonly issuesByDocUri = new Map<string, readonly LuaLifecycleIssue[]>();

  public dispose(): void {
    this.diagnostics.dispose();
    this.issuesByDocUri.clear();
  }

  public refreshAll(contexts: readonly LuaLifecycleFolderContext[]): void {
    this.folderContexts.clear();
    this.entryKeyByFolder.clear();
    this.issuesByDocUri.clear();
    this.diagnostics.clear();

    for (const ctx of contexts) {
      const key = normalizeFolderKey(ctx.folder.uri.fsPath);
      this.folderContexts.set(key, ctx);
      this.refreshEntryCache(key, ctx);
    }

    for (const doc of vscode.workspace.textDocuments) {
      this.updateDocumentDiagnostics(doc);
    }
  }

  public revalidateFolderByKey(folderKey: string): void {
    const ctx = this.folderContexts.get(folderKey);
    if (!ctx) {
      return;
    }
    this.refreshEntryCache(folderKey, ctx);
    for (const doc of vscode.workspace.textDocuments) {
      const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
      if (folder && normalizeFolderKey(folder.uri.fsPath) === folderKey) {
        this.updateDocumentDiagnostics(doc);
      }
    }
  }

  public clearUri(uri: vscode.Uri): void {
    this.diagnostics.delete(uri);
    this.issuesByDocUri.delete(uri.toString());
  }

  private refreshEntryCache(folderKey: string, ctx: LuaLifecycleFolderContext): void {
    const entryPath = resolveConfiguredEntryScriptPath(
      ctx.folder.uri.fsPath,
      ctx.packageType,
      readOpenEditorText
    );
    this.entryKeyByFolder.set(folderKey, entryPath ? normalizeFolderKey(entryPath) : undefined);
  }

  private resolveDocumentContext(
    document: vscode.TextDocument
  ): { ctx: LuaLifecycleFolderContext; isEntryScript: boolean } | undefined {
    if (document.uri.scheme !== "file" || document.languageId !== "lua") {
      return undefined;
    }
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    if (!folder) {
      return undefined;
    }
    const folderKey = normalizeFolderKey(folder.uri.fsPath);
    const ctx = this.folderContexts.get(folderKey);
    if (!ctx || !ctx.enabled) {
      return undefined;
    }
    const entryKey = this.entryKeyByFolder.get(folderKey);
    const isEntryScript =
      entryKey !== undefined && normalizeFolderKey(document.uri.fsPath) === entryKey;
    return { ctx, isEntryScript };
  }

  public updateDocumentDiagnostics(document: vscode.TextDocument): void {
    const resolved = this.resolveDocumentContext(document);
    if (!resolved) {
      this.clearUri(document.uri);
      return;
    }

    const issues = analyzeLuaLifecycle(document.getText(), {
      isEntryScript: resolved.isEntryScript,
      packageType: resolved.ctx.packageType,
      locale: resolved.ctx.locale,
    });
    if (issues.length === 0) {
      this.clearUri(document.uri);
      return;
    }

    this.issuesByDocUri.set(document.uri.toString(), issues);
    this.diagnostics.set(
      document.uri,
      issues.map((issue) => toVscodeDiagnostic(document, issue))
    );
  }

  /** Offer 1-click QuickFixes to normalize lifecycle callback parameter declarations. */
  public provideCodeActions(
    document: vscode.TextDocument,
    range: vscode.Range
  ): vscode.CodeAction[] | undefined {
    const resolved = this.resolveDocumentContext(document);
    if (!resolved) {
      return undefined;
    }
    const issues = this.issuesByDocUri.get(document.uri.toString());
    if (!issues || issues.length === 0) {
      return undefined;
    }

    const actions: vscode.CodeAction[] = [];
    for (const issue of issues) {
      if (!issue.quickFix) {
        continue;
      }
      const issueRange = new vscode.Range(
        document.positionAt(issue.start),
        document.positionAt(Math.max(issue.end, issue.start))
      );
      if (!issueRange.intersection(range)) {
        continue;
      }
      const fix = issue.quickFix;
      const signature = `${fix.callbackName}${fix.replacement}`;
      const title = formatMessage(resolved.ctx.locale, "lifecycleQuickFixParams", {
        name: fix.callbackName,
        signature,
      });
      const action = new vscode.CodeAction(title, vscode.CodeActionKind.QuickFix);
      const edit = new vscode.WorkspaceEdit();
      edit.replace(
        document.uri,
        new vscode.Range(document.positionAt(fix.rangeStart), document.positionAt(fix.rangeEnd)),
        fix.replacement
      );
      action.edit = edit;
      action.isPreferred = true;
      actions.push(action);
    }
    return actions.length > 0 ? actions : undefined;
  }

  /** Suggest canonical lifecycle callback signatures after `function ` in the entry script. */
  public provideCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.CompletionItem[] | undefined {
    const resolved = this.resolveDocumentContext(document);
    if (!resolved || !resolved.isEntryScript) {
      return undefined;
    }

    const linePrefix = document.lineAt(position.line).text.slice(0, position.character);
    const match = /^\s*function\s+([A-Za-z_][A-Za-z0-9_]*)?$/.exec(linePrefix);
    if (!match) {
      return undefined;
    }

    const typed = match[1] ?? "";
    const replaceRange = new vscode.Range(
      position.line,
      position.character - typed.length,
      position.line,
      position.character
    );

    const items: vscode.CompletionItem[] = [];
    for (const cbName of ALL_LIFECYCLE_CALLBACK_NAMES) {
      if (
        resolved.ctx.packageType === "screensaver" &&
        (cbName === "SaveGame" || cbName === "SaveBest")
      ) {
        continue;
      }
      const spec = LIFECYCLE_CALLBACK_SPECS[cbName];
      const signature = `${cbName}(${spec.params.join(", ")})`;
      const item = new vscode.CompletionItem(signature, vscode.CompletionItemKind.Function);
      item.filterText = cbName;
      item.range = replaceRange;
      item.detail = `TUI GAME 生命周期回调 — ${signature}`;
      item.documentation = new vscode.MarkdownString(spec.summary);
      item.sortText = `0_${cbName}`;

      if (cbName === "SaveBest") {
        item.insertText = new vscode.SnippetString(
          `SaveBest()\n\treturn {\n\t\tbest_string = "\${1:}",\n\t}\nend`
        );
      } else if (cbName === "SaveGame") {
        item.insertText = new vscode.SnippetString(`SaveGame()\n\treturn {\n\t\t\${1:}\n\t}\nend`);
      } else {
        item.insertText = new vscode.SnippetString(`${signature}\n\t\${0}\nend`);
      }
      items.push(item);
    }

    return items;
  }
}
