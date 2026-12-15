import * as vscode from "vscode";
import { TuiGamePackageType, normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale } from "./index";
import {
  LuaI18nIndex,
  findLuaI18nCompletionContext,
  loadLuaI18nIndex,
  resolveLuaI18nHover,
  resolveLuaI18nLinks,
  validateLuaI18nCalls,
} from "./luaI18nIndex";

export interface LuaI18nFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly packageType: TuiGamePackageType | undefined;
  readonly locale: SupportedLocale;
  readonly enabled: boolean;
}

/**
 * Provides completion, hover translation preview, diagnostics, and `Ctrl+Click` navigation
 * for `i18n.get_value(namespace, key)` calls in Lua scripts.
 */
export class LuaI18nFeatureProvider
  implements
    vscode.CompletionItemProvider,
    vscode.HoverProvider,
    vscode.DocumentLinkProvider,
    vscode.Disposable
{
  private readonly diagnostics: vscode.DiagnosticCollection;
  private readonly folders = new Map<string, LuaI18nFolderContext>();
  private readonly indexCache = new Map<string, LuaI18nIndex>();

  constructor() {
    this.diagnostics = vscode.languages.createDiagnosticCollection("tui-game-lua-i18n");
  }

  public dispose(): void {
    this.diagnostics.dispose();
  }

  public refreshFolders(contexts: readonly LuaI18nFolderContext[]): void {
    this.folders.clear();
    this.indexCache.clear();
    this.diagnostics.clear();
    for (const ctx of contexts) {
      this.folders.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }
    this.validateAllOpenDocuments();
  }

  /** Invalidate cached translation index for a folder and revalidate its open Lua documents. */
  public invalidateFolder(folderKey: string): void {
    this.indexCache.delete(folderKey);
    const ctx = this.folders.get(folderKey);
    if (!ctx) {
      return;
    }
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.languageId !== "lua" || doc.uri.scheme !== "file") {
        continue;
      }
      const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
      if (folder && normalizeFolderKey(folder.uri.fsPath) === folderKey) {
        this.validateDocument(doc);
      }
    }
  }

  public validateAllOpenDocuments(): void {
    for (const doc of vscode.workspace.textDocuments) {
      if (doc.languageId === "lua") {
        this.validateDocument(doc);
      }
    }
  }

  public clearDocument(uri: vscode.Uri): void {
    this.diagnostics.delete(uri);
  }

  private getFolderContext(document: vscode.TextDocument): LuaI18nFolderContext | undefined {
    if (document.uri.scheme !== "file" || document.languageId !== "lua") {
      return undefined;
    }
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    if (!folder) {
      return undefined;
    }
    const ctx = this.folders.get(normalizeFolderKey(folder.uri.fsPath));
    if (!ctx || !ctx.enabled) {
      return undefined;
    }
    return ctx;
  }

  private getIndex(ctx: LuaI18nFolderContext): LuaI18nIndex {
    const key = normalizeFolderKey(ctx.folder.uri.fsPath);
    const cached = this.indexCache.get(key);
    if (cached) {
      return cached;
    }
    const built = loadLuaI18nIndex(ctx.folder.uri.fsPath, ctx.packageType);
    this.indexCache.set(key, built);
    return built;
  }

  public validateDocument(document: vscode.TextDocument): void {
    const ctx = this.getFolderContext(document);
    if (!ctx) {
      this.diagnostics.delete(document.uri);
      return;
    }
    const index = this.getIndex(ctx);
    const issues = validateLuaI18nCalls(document.getText(), index, ctx.locale);
    const diags = issues.map((issue) => {
      const range = new vscode.Range(
        document.positionAt(issue.start),
        document.positionAt(issue.end)
      );
      const diag = new vscode.Diagnostic(range, issue.message, vscode.DiagnosticSeverity.Warning);
      diag.source = "TUI GAME";
      diag.code = issue.code;
      return diag;
    });
    this.diagnostics.set(document.uri, diags);
  }

  public provideCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.CompletionItem[] | undefined {
    const ctx = this.getFolderContext(document);
    if (!ctx) {
      return undefined;
    }
    const text = document.getText();
    const offset = document.offsetAt(position);
    const compCtx = findLuaI18nCompletionContext(text, offset);
    if (!compCtx) {
      return undefined;
    }

    const index = this.getIndex(ctx);
    const range = new vscode.Range(
      document.positionAt(compCtx.replaceStart),
      document.positionAt(compCtx.replaceEnd)
    );

    if (compCtx.argIndex === 0) {
      const items: vscode.CompletionItem[] = [];
      const sortedNs = [...index.namespaces.keys()].sort();
      for (let i = 0; i < sortedNs.length; i += 1) {
        const ns = sortedNs[i];
        const langMap = index.namespaces.get(ns)!;
        const langs = [...langMap.keys()].sort();
        const item = new vscode.CompletionItem(ns, vscode.CompletionItemKind.Module);
        item.detail = `i18n 命名空间（${langs.join(", ")}）`;
        const lines = langs.map((lang) => `- \`${lang}\`：${langMap.get(lang)!.keys.size} 条翻译`);
        item.documentation = new vscode.MarkdownString(
          `**i18n 命名空间 \`${ns}\`**\n\n${lines.join("\n")}`
        );
        item.range = range;
        item.sortText = `0_${String(i).padStart(3, "0")}_${ns}`;
        items.push(item);
      }
      return items;
    }

    if (compCtx.argIndex === 1 && compCtx.namespaceValue) {
      const langMap = index.namespaces.get(compCtx.namespaceValue);
      if (!langMap) {
        return undefined;
      }
      const allKeys = new Set<string>();
      for (const fileEntry of langMap.values()) {
        for (const k of fileEntry.keys.keys()) {
          allKeys.add(k);
        }
      }
      const sortedLangs = [...langMap.keys()].sort();
      const preferredLang = langMap.has(ctx.locale) ? ctx.locale : sortedLangs[0];
      const sortedKeys = [...allKeys].sort();

      return sortedKeys.map((k, idx) => {
        const preferredVal =
          langMap.get(preferredLang)?.keys.get(k)?.value ??
          sortedLangs.map((l) => langMap.get(l)?.keys.get(k)?.value).find((v) => v !== undefined) ??
          "";
        const item = new vscode.CompletionItem(k, vscode.CompletionItemKind.Text);
        item.detail = preferredVal.replace(/\r?\n/g, " ↵ ");
        const lines = sortedLangs.map((lang) => {
          const val = langMap.get(lang)?.keys.get(k)?.value;
          return val !== undefined
            ? `- **\`${lang}\`**：${val.replace(/\r?\n/g, " ↵ ")}`
            : `- **\`${lang}\`**：*（未定义）*`;
        });
        item.documentation = new vscode.MarkdownString(
          `**i18n \`${compCtx.namespaceValue}.${k}\`**\n\n${lines.join("\n")}`
        );
        item.range = range;
        item.sortText = `0_${String(idx).padStart(4, "0")}_${k}`;
        return item;
      });
    }

    return undefined;
  }

  public provideHover(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.Hover | undefined {
    const ctx = this.getFolderContext(document);
    if (!ctx) {
      return undefined;
    }
    const index = this.getIndex(ctx);
    const result = resolveLuaI18nHover(document.getText(), document.offsetAt(position), index);
    if (!result) {
      return undefined;
    }
    return new vscode.Hover(
      new vscode.MarkdownString(result.markdown),
      new vscode.Range(document.positionAt(result.start), document.positionAt(result.end))
    );
  }

  public provideDocumentLinks(document: vscode.TextDocument): vscode.DocumentLink[] | undefined {
    const ctx = this.getFolderContext(document);
    if (!ctx) {
      return undefined;
    }
    const index = this.getIndex(ctx);
    const links = resolveLuaI18nLinks(document.getText(), index, ctx.locale);
    return links.map((link) => {
      const range = new vscode.Range(
        document.positionAt(link.start),
        document.positionAt(link.end)
      );
      const target = vscode.Uri.file(link.filePath).with({
        fragment: `L${link.line + 1},${link.character + 1}`,
      });
      const docLink = new vscode.DocumentLink(range, target);
      docLink.tooltip = link.tooltip;
      return docLink;
    });
  }
}
