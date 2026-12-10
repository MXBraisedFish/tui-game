import * as vscode from "vscode";
import { normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale } from "../i18n";
import { collectLuaPathCompletionCandidates } from "./luaPathCompletion";
import { findPathCompletionContextAtOffset, scanLuaPathReferences } from "./luaPathScanner";
import {
  LuaPathIssue,
  resolveLuaPathTarget,
  validateLuaDocumentPaths,
} from "./luaPathValidator";

export interface LuaPathFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly locale: SupportedLocale;
  readonly enabled: boolean;
}

const DIAGNOSTIC_SOURCE = "TUI GAME Path";

function toVscodeDiagnostic(document: vscode.TextDocument, issue: LuaPathIssue): vscode.Diagnostic {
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
 * VS Code provider for Lua API path validation, string path auto-completion,
 * and Ctrl+Click navigation across `loader.*`, `file.*`, `image.load`, and `widget.link.*`.
 */
export class LuaPathFeatureProvider
  implements vscode.CompletionItemProvider, vscode.DocumentLinkProvider, vscode.Disposable
{
  private readonly diagnostics = vscode.languages.createDiagnosticCollection("tui-game-lua-path");
  private readonly folderContexts = new Map<string, LuaPathFolderContext>();

  public dispose(): void {
    this.diagnostics.dispose();
  }

  public refreshAll(contexts: readonly LuaPathFolderContext[]): void {
    this.folderContexts.clear();
    for (const ctx of contexts) {
      this.folderContexts.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }
    this.diagnostics.clear();
    for (const doc of vscode.workspace.textDocuments) {
      this.updateDocumentDiagnostics(doc);
    }
  }

  public revalidateFolderByKey(folderKey: string): void {
    const ctx = this.folderContexts.get(folderKey);
    if (!ctx) {
      return;
    }
    for (const doc of vscode.workspace.textDocuments) {
      const docFolder = vscode.workspace.getWorkspaceFolder(doc.uri);
      if (docFolder && normalizeFolderKey(docFolder.uri.fsPath) === folderKey) {
        this.updateDocumentDiagnostics(doc);
      }
    }
  }

  public clearUri(uri: vscode.Uri): void {
    this.diagnostics.delete(uri);
  }

  private getContextForDocument(document: vscode.TextDocument): LuaPathFolderContext | undefined {
    if (document.uri.scheme !== "file" || document.languageId !== "lua") {
      return undefined;
    }
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    if (!folder) {
      return undefined;
    }
    return this.folderContexts.get(normalizeFolderKey(folder.uri.fsPath));
  }

  public updateDocumentDiagnostics(document: vscode.TextDocument): void {
    const ctx = this.getContextForDocument(document);
    if (!ctx || !ctx.enabled) {
      this.diagnostics.delete(document.uri);
      return;
    }
    const issues = validateLuaDocumentPaths(ctx.folder.uri.fsPath, document.getText(), ctx.locale);
    if (issues.length === 0) {
      this.diagnostics.delete(document.uri);
      return;
    }
    this.diagnostics.set(
      document.uri,
      issues.map((issue) => toVscodeDiagnostic(document, issue))
    );
  }

  public provideCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.CompletionItem[] | undefined {
    const ctx = this.getContextForDocument(document);
    if (!ctx || !ctx.enabled) {
      return undefined;
    }
    const offset = document.offsetAt(position);
    const completionCtx = findPathCompletionContextAtOffset(document.getText(), offset);
    if (!completionCtx) {
      return undefined;
    }

    const candidates = collectLuaPathCompletionCandidates(
      ctx.folder.uri.fsPath,
      completionCtx.rule,
      completionCtx.prefix,
      document.uri.fsPath
    );
    if (candidates.length === 0) {
      return undefined;
    }

    const replaceRange = new vscode.Range(
      document.positionAt(completionCtx.contentStart),
      document.positionAt(completionCtx.contentEnd)
    );

    return candidates.map((candidate) => {
      const item = new vscode.CompletionItem(
        candidate.label,
        candidate.kind === "directory"
          ? vscode.CompletionItemKind.Folder
          : vscode.CompletionItemKind.File
      );
      item.insertText = candidate.insertText;
      item.range = replaceRange;
      item.detail = candidate.detail;
      item.sortText = candidate.sortText;
      item.filterText = candidate.label;
      if (candidate.kind === "directory") {
        item.command = {
          command: "editor.action.triggerSuggest",
          title: "Trigger Suggest",
        };
      }
      return item;
    });
  }

  public provideDocumentLinks(document: vscode.TextDocument): vscode.DocumentLink[] | undefined {
    const ctx = this.getContextForDocument(document);
    if (!ctx || !ctx.enabled) {
      return undefined;
    }
    const refs = scanLuaPathReferences(document.getText());
    if (refs.length === 0) {
      return undefined;
    }

    const links: vscode.DocumentLink[] = [];
    for (const ref of refs) {
      const resolved = resolveLuaPathTarget(ctx.folder.uri.fsPath, ref.rule, ref.value);
      if (!resolved) {
        continue;
      }
      // Directory links aren't directly openable as text files in VS Code editor; skip directories.
      if (resolved.kind === "directory") {
        continue;
      }
      const targetUri =
        resolved.kind === "http-url"
          ? vscode.Uri.parse(resolved.target)
          : vscode.Uri.file(resolved.target);
      const range = new vscode.Range(
        document.positionAt(ref.contentStart),
        document.positionAt(ref.contentEnd)
      );
      const link = new vscode.DocumentLink(range, targetUri);
      link.tooltip = resolved.displayPath;
      links.push(link);
    }
    return links;
  }
}
