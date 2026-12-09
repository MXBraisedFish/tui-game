import * as path from "node:path";
import * as vscode from "vscode";
import { TuiGamePackageType, normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale } from "../i18n";
import { loadDeclaredActionIds } from "../manifest/resourceValidator";
import { TuiGameStyleConfig } from "../theme/styleSchema";
import { readStyleConfig } from "../theme/styleLoader";
import {
  SourceStringLiteral,
  analyzeRichTextCursor,
  parseRichTextLiteral,
  scanJsonStringLiterals,
  scanLuaStringLiterals,
} from "./richTextParser";
import { PLACEHOLDER_KINDS, STYLE_TAGS, TERMINAL_COLORS } from "./richTextSpec";

export interface RichTextFolderContext {
  folder: vscode.WorkspaceFolder;
  packageType: TuiGamePackageType | undefined;
  locale: SupportedLocale;
  enabled: boolean;
}

function isSupportedRichTextDocument(
  document: vscode.TextDocument,
  folderPath: string
): "lua" | "json" | undefined {
  if (document.uri.scheme !== "file") {
    return undefined;
  }
  if (document.languageId === "lua") {
    return "lua";
  }
  if (
    document.languageId === "json" ||
    document.languageId === "jsonc" ||
    document.languageId === "tui-game-package"
  ) {
    const rel = path.relative(folderPath, document.uri.fsPath).replace(/\\/g, "/").toLowerCase();
    // Apply to root package configs and `assets/language/**/*.json`
    if (
      rel === "package.json" ||
      rel === "display.json" ||
      rel === "game.json" ||
      rel === "screensaver.json" ||
      rel === "actions.json" ||
      (rel.startsWith("assets/language/") && rel.endsWith(".json"))
    ) {
      return "json";
    }
  }
  return undefined;
}

function scanDocumentLiterals(text: string, mode: "lua" | "json"): SourceStringLiteral[] {
  return mode === "lua" ? scanLuaStringLiterals(text) : scanJsonStringLiterals(text);
}

/**
 * Provides rich-text (`f%...`) editor decorations, diagnostics, and context-aware completions
 * for Lua (`"..."`, `'...'`, `[[...]]`) and TUI GAME JSON files inside TUI GAME workspaces.
 */
export class RichTextFeatureProvider
  implements vscode.CompletionItemProvider, vscode.Disposable
{
  private readonly diagnostics: vscode.DiagnosticCollection;
  private readonly folderContexts = new Map<string, RichTextFolderContext>();
  private readonly actionCache = new Map<string, string[]>();

  private prefixDeco!: vscode.TextEditorDecorationType;
  private tagDeco!: vscode.TextEditorDecorationType;
  private placeholderDeco!: vscode.TextEditorDecorationType;
  private escapeDeco!: vscode.TextEditorDecorationType;
  private colorTokenDeco!: vscode.TextEditorDecorationType;
  private readonly bodyStyleDecos = new Map<string, vscode.TextEditorDecorationType>();

  private activeStyle: TuiGameStyleConfig;

  constructor() {
    this.diagnostics = vscode.languages.createDiagnosticCollection("tui-game-rich-text");
    this.activeStyle = readStyleConfig();
    this.rebuildDecorations();
  }

  public dispose(): void {
    this.diagnostics.dispose();
    this.disposeDecorations();
  }

  private disposeDecorations(): void {
    this.prefixDeco?.dispose();
    this.tagDeco?.dispose();
    this.placeholderDeco?.dispose();
    this.escapeDeco?.dispose();
    this.colorTokenDeco?.dispose();
    for (const deco of this.bodyStyleDecos.values()) {
      deco.dispose();
    }
    this.bodyStyleDecos.clear();
  }

  private rebuildDecorations(): void {
    this.disposeDecorations();
    const rt = this.activeStyle.richText;
    this.prefixDeco = vscode.window.createTextEditorDecorationType({
      color: rt.prefixColor,
      fontWeight: "bold",
    });
    this.tagDeco = vscode.window.createTextEditorDecorationType({
      color: rt.tagColor,
    });
    this.placeholderDeco = vscode.window.createTextEditorDecorationType({
      color: rt.placeholderColor,
    });
    this.escapeDeco = vscode.window.createTextEditorDecorationType({
      color: rt.escapeColor,
    });
    this.colorTokenDeco = vscode.window.createTextEditorDecorationType({});
  }

  private getOrCreateBodyDecoration(styleKey: string, options: vscode.DecorationRenderOptions): vscode.TextEditorDecorationType {
    const existing = this.bodyStyleDecos.get(styleKey);
    if (existing) {
      return existing;
    }
    const created = vscode.window.createTextEditorDecorationType(options);
    this.bodyStyleDecos.set(styleKey, created);
    return created;
  }

  /** Reload theme tokens & folder contexts, then refresh all open editors and diagnostics. */
  public refreshAll(contexts: readonly RichTextFolderContext[]): void {
    this.folderContexts.clear();
    this.actionCache.clear();
    this.diagnostics.clear();

    for (const ctx of contexts) {
      this.folderContexts.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }

    this.activeStyle = readStyleConfig(contexts[0]?.folder.uri);
    this.rebuildDecorations();

    for (const doc of vscode.workspace.textDocuments) {
      this.updateDocumentDiagnostics(doc);
    }
    for (const editor of vscode.window.visibleTextEditors) {
      this.updateEditorDecorations(editor);
    }
  }

  /** Invalidate cached `actions.json` action IDs for a folder and refresh open documents. */
  public invalidateActions(folderKey: string): void {
    this.actionCache.delete(folderKey);
    for (const doc of vscode.workspace.textDocuments) {
      const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
      if (folder && normalizeFolderKey(folder.uri.fsPath) === folderKey) {
        this.updateDocumentDiagnostics(doc);
      }
    }
  }

  private getFolderContext(uri: vscode.Uri): RichTextFolderContext | undefined {
    const folder = vscode.workspace.getWorkspaceFolder(uri);
    if (!folder) {
      return undefined;
    }
    const ctx = this.folderContexts.get(normalizeFolderKey(folder.uri.fsPath));
    return ctx?.enabled ? ctx : undefined;
  }

  private getDeclaredActions(ctx: RichTextFolderContext): string[] | undefined {
    if (ctx.packageType !== "game") {
      return undefined;
    }
    const key = normalizeFolderKey(ctx.folder.uri.fsPath);
    if (!this.actionCache.has(key)) {
      this.actionCache.set(key, loadDeclaredActionIds(ctx.folder.uri.fsPath));
    }
    return this.actionCache.get(key);
  }

  public updateDocumentDiagnostics(document: vscode.TextDocument): void {
    const ctx = this.getFolderContext(document.uri);
    if (!ctx) {
      this.diagnostics.delete(document.uri);
      return;
    }
    const mode = isSupportedRichTextDocument(document, ctx.folder.uri.fsPath);
    if (!mode) {
      this.diagnostics.delete(document.uri);
      return;
    }

    const actions = this.getDeclaredActions(ctx);
    const actionSet = actions && actions.length > 0 ? new Set(actions) : undefined;
    const text = document.getText();
    const literals = scanDocumentLiterals(text, mode);
    const diags: vscode.Diagnostic[] = [];

    for (const lit of literals) {
      const parsed = parseRichTextLiteral(lit, ctx.locale, actionSet);
      if (!parsed.isRichText) {
        continue;
      }
      for (const issue of parsed.issues) {
        const startPos = document.positionAt(issue.start);
        const endPos = document.positionAt(Math.max(issue.end, issue.start + 1));
        const severity =
          issue.severity === "error"
            ? vscode.DiagnosticSeverity.Error
            : vscode.DiagnosticSeverity.Warning;
        const diag = new vscode.Diagnostic(new vscode.Range(startPos, endPos), issue.message, severity);
        diag.source = "TUI GAME RichText";
        diag.code = issue.code;
        diags.push(diag);
      }
    }

    this.diagnostics.set(document.uri, diags);
  }

  public updateEditorDecorations(editor: vscode.TextEditor): void {
    const document = editor.document;
    const ctx = this.getFolderContext(document.uri);
    const mode = ctx ? isSupportedRichTextDocument(document, ctx.folder.uri.fsPath) : undefined;
    if (!ctx || !mode) {
      editor.setDecorations(this.prefixDeco, []);
      editor.setDecorations(this.tagDeco, []);
      editor.setDecorations(this.placeholderDeco, []);
      editor.setDecorations(this.escapeDeco, []);
      editor.setDecorations(this.colorTokenDeco, []);
      for (const deco of this.bodyStyleDecos.values()) {
        editor.setDecorations(deco, []);
      }
      return;
    }

    const prefixRanges: vscode.Range[] = [];
    const tagRanges: vscode.Range[] = [];
    const placeholderRanges: vscode.Range[] = [];
    const escapeRanges: vscode.Range[] = [];
    const colorOptions: vscode.DecorationOptions[] = [];
    const bodyRangesByKey = new Map<string, { opts: vscode.DecorationRenderOptions; ranges: vscode.Range[] }>();

    const enablePreview = this.activeStyle.richText.enableInlineStylePreview;
    const literals = scanDocumentLiterals(document.getText(), mode);

    for (const lit of literals) {
      const parsed = parseRichTextLiteral(lit, ctx.locale);
      if (!parsed.isRichText) {
        continue;
      }
      for (const tok of parsed.tokens) {
        if (tok.end <= tok.start) {
          continue;
        }
        const range = new vscode.Range(
          document.positionAt(tok.start),
          document.positionAt(tok.end)
        );
        switch (tok.kind) {
          case "prefix":
            prefixRanges.push(range);
            break;
          case "tag":
            tagRanges.push(range);
            break;
          case "placeholder":
            placeholderRanges.push(range);
            break;
          case "escape":
            escapeRanges.push(range);
            break;
          case "color":
            colorOptions.push({
              range,
              renderOptions: tok.colorHex
                ? {
                    before: {
                      contentText: "■",
                      color: tok.colorHex,
                      margin: "0 3px 0 1px",
                    },
                  }
                : undefined,
            });
            break;
          case "body":
            if (enablePreview && tok.style) {
              const decParts: string[] = [];
              if (tok.style.underline) decParts.push("underline");
              if (tok.style.strike) decParts.push("line-through");
              const textDec = decParts.length > 0 ? decParts.join(" ") : undefined;
              const styleKey = [
                tok.style.fgHex ?? "",
                tok.style.bgHex ?? "",
                tok.style.bold ? "b" : "",
                tok.style.italic ? "i" : "",
                textDec ?? "",
                tok.style.dim ? "d" : "",
              ].join("|");
              let bucket = bodyRangesByKey.get(styleKey);
              if (!bucket) {
                bucket = {
                  opts: {
                    color: tok.style.fgHex,
                    backgroundColor: tok.style.bgHex,
                    fontWeight: tok.style.bold ? "bold" : undefined,
                    fontStyle: tok.style.italic ? "italic" : undefined,
                    textDecoration: textDec,
                    opacity: tok.style.dim ? "0.65" : undefined,
                  },
                  ranges: [],
                };
                bodyRangesByKey.set(styleKey, bucket);
              }
              bucket.ranges.push(range);
            }
            break;
        }
      }
    }

    editor.setDecorations(this.prefixDeco, prefixRanges);
    editor.setDecorations(this.tagDeco, tagRanges);
    editor.setDecorations(this.placeholderDeco, placeholderRanges);
    editor.setDecorations(this.escapeDeco, escapeRanges);
    editor.setDecorations(this.colorTokenDeco, colorOptions);

    for (const [key, deco] of this.bodyStyleDecos.entries()) {
      if (!bodyRangesByKey.has(key)) {
        editor.setDecorations(deco, []);
      }
    }
    for (const [key, bucket] of bodyRangesByKey.entries()) {
      const deco = this.getOrCreateBodyDecoration(key, bucket.opts);
      editor.setDecorations(deco, bucket.ranges);
    }
  }

  public provideCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.ProviderResult<vscode.CompletionItem[]> {
    const ctx = this.getFolderContext(document.uri);
    if (!ctx) {
      return undefined;
    }
    const mode = isSupportedRichTextDocument(document, ctx.folder.uri.fsPath);
    if (!mode) {
      return undefined;
    }

    const cursorOffset = document.offsetAt(position);
    const literals = scanDocumentLiterals(document.getText(), mode);
    const activeLit = literals.find(
      (lit) => cursorOffset >= lit.contentStart && cursorOffset <= lit.contentEnd
    );
    if (!activeLit) {
      return undefined;
    }

    const cursorCtx = analyzeRichTextCursor(activeLit, cursorOffset);
    if (!cursorCtx) {
      return undefined;
    }

    // 1. Style open tags after `<`
    if (cursorCtx.kind === "tag-open") {
      const items: vscode.CompletionItem[] = [];
      const addTag = (
        label: string,
        insert: string,
        detail: string,
        sortPrefix: string,
        triggerNext = false
      ) => {
        const item = new vscode.CompletionItem(label, vscode.CompletionItemKind.Keyword);
        item.insertText = new vscode.SnippetString(insert);
        item.detail = detail;
        item.sortText = sortPrefix;
        if (triggerNext) {
          item.command = {
            command: "editor.action.triggerSuggest",
            title: "触发颜色补全",
          };
        }
        items.push(item);
      };

      addTag("fg:", "fg:$0>", "前景色标签 <fg:颜色>", "00_fg", true);
      addTag("bg:", "bg:$0>", "背景色标签 <bg:颜色>", "00_bg", true);
      addTag("reset", "reset>", "重置全部富文本样式", "00_reset");

      STYLE_TAGS.forEach((spec, idx) => {
        const pad = String(idx).padStart(2, "0");
        addTag(spec.tag, `${spec.tag}>`, `${spec.label}样式 <${spec.tag}>`, `01_${pad}_a`);
        if (spec.shortTag) {
          addTag(
            spec.shortTag,
            `${spec.shortTag}>`,
            `${spec.label}简写 <${spec.shortTag}>`,
            `01_${pad}_b`
          );
        }
      });
      return items;
    }

    // 2. Style closing tags after `</`
    if (cursorCtx.kind === "tag-close") {
      const items: vscode.CompletionItem[] = [];
      const seen = new Set<string>();

      // Prioritize currently open tags (innermost first!)
      cursorCtx.openTags.forEach((tag, idx) => {
        if (seen.has(tag)) {
          return;
        }
        seen.add(tag);
        const item = new vscode.CompletionItem(tag, vscode.CompletionItemKind.Keyword);
        item.insertText = `${tag}>`;
        item.detail = `关闭当前未闭合的 <${tag}>`;
        item.sortText = `00_${String(idx).padStart(2, "0")}`;
        items.push(item);
      });

      const allClose = ["fg", "bg", ...STYLE_TAGS.flatMap((s) => (s.shortTag ? [s.tag, s.shortTag] : [s.tag]))];
      allClose.forEach((tag, idx) => {
        if (seen.has(tag)) {
          return;
        }
        seen.add(tag);
        const item = new vscode.CompletionItem(tag, vscode.CompletionItemKind.Keyword);
        item.insertText = `${tag}>`;
        item.detail = `关闭 </${tag}>`;
        item.sortText = `01_${String(idx).padStart(2, "0")}`;
        items.push(item);
      });
      return items;
    }

    // 3. Color codes after `<fg:` or `<bg:`
    if (cursorCtx.kind === "color") {
      const items: vscode.CompletionItem[] = [];

      TERMINAL_COLORS.forEach((col, idx) => {
        const item = new vscode.CompletionItem(col.name, vscode.CompletionItemKind.Color);
        item.detail = `${col.label}（${col.previewHex}）`;
        item.documentation = col.previewHex;
        item.sortText = `00_${String(idx).padStart(2, "0")}`;
        items.push(item);
      });

      const rev = new vscode.CompletionItem("reverse", vscode.CompletionItemKind.Keyword);
      rev.detail = cursorCtx.target === "fg" ? "反色前景" : "反色背景";
      rev.sortText = "01_reverse";
      items.push(rev);

      const hexSnippet = new vscode.CompletionItem("#RRGGBB", vscode.CompletionItemKind.Snippet);
      hexSnippet.insertText = new vscode.SnippetString("#${1:ff8800}");
      hexSnippet.detail = "6 位十六进制 RGB 颜色";
      hexSnippet.sortText = "02_hex";
      items.push(hexSnippet);

      const rgbSnippet = new vscode.CompletionItem("rgb(r,g,b)", vscode.CompletionItemKind.Snippet);
      rgbSnippet.insertText = new vscode.SnippetString("rgb(${1:255},${2:128},${3:0})");
      rgbSnippet.detail = "十进制 RGB 颜色（0–255）";
      rgbSnippet.sortText = "02_rgb";
      items.push(rgbSnippet);

      return items;
    }

    // 4. Replacement placeholder namespaces after `{`
    if (cursorCtx.kind === "placeholder-kind") {
      return PLACEHOLDER_KINDS.map((p, idx) => {
        const item = new vscode.CompletionItem(`${p.kind}:`, vscode.CompletionItemKind.Variable);
        item.insertText = new vscode.SnippetString(`${p.kind}:$0}`);
        item.detail = p.label;
        item.sortText = `00_${idx}`;
        if (p.kind === "key" || p.kind === "key_default") {
          item.command = {
            command: "editor.action.triggerSuggest",
            title: "触发动作 ID 补全",
          };
        }
        return item;
      });
    }

    // 5. Action IDs from `actions.json` after `{key:` or `{key_default:`
    if (cursorCtx.kind === "placeholder-action") {
      const actions = this.getDeclaredActions(ctx) ?? [];
      return actions.map((actionId, idx) => {
        const item = new vscode.CompletionItem(actionId, vscode.CompletionItemKind.EnumMember);
        item.detail = "来自 actions.json 的游戏动作 ID";
        item.sortText = `00_${String(idx).padStart(3, "0")}`;
        return item;
      });
    }

    return undefined;
  }
}
