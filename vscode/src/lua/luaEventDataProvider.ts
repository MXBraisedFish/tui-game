import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import { TuiGamePackageType, normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale } from "../i18n";
import { PHYSICAL_KEY_CODES } from "../manifest/keyCodes";
import { ActionSummary, extractActionSummaries } from "../manifest/manifestIntellisense";
import {
  collectFieldsForEventTypes,
  findEventDataCompletionContext,
  findEventTypeComparisonIssues,
  formatEventFieldMarkdown,
  resolveEventDataHover,
} from "./luaEventContext";

export interface LuaEventDataFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly packageType: TuiGamePackageType | undefined;
  readonly locale: SupportedLocale;
  readonly enabled: boolean;
}

/**
 * Provides context-aware `event.data` field completion, enum/action/key value completion,
 * hover documentation, and screensaver game-only event diagnostics inside `event.type == "..."` branches.
 */
export class LuaEventDataProvider
  implements vscode.CompletionItemProvider, vscode.HoverProvider, vscode.Disposable
{
  private readonly diagnostics: vscode.DiagnosticCollection;
  private readonly folders = new Map<string, LuaEventDataFolderContext>();
  private readonly actionsCache = new Map<string, readonly ActionSummary[]>();

  constructor() {
    this.diagnostics = vscode.languages.createDiagnosticCollection("tui-game-lua-events");
  }

  public dispose(): void {
    this.diagnostics.dispose();
  }

  public refreshFolders(contexts: readonly LuaEventDataFolderContext[]): void {
    this.folders.clear();
    this.actionsCache.clear();
    this.diagnostics.clear();
    for (const ctx of contexts) {
      this.folders.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }
    this.validateAllOpenDocuments();
  }

  public invalidateActionsForFolder(folderKey: string): void {
    this.actionsCache.delete(folderKey);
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

  private getFolderContext(document: vscode.TextDocument): LuaEventDataFolderContext | undefined {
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

  public validateDocument(document: vscode.TextDocument): void {
    const ctx = this.getFolderContext(document);
    if (!ctx || ctx.packageType !== "screensaver") {
      this.diagnostics.delete(document.uri);
      return;
    }
    const issues = findEventTypeComparisonIssues(
      document.getText(),
      ctx.packageType,
      ctx.locale
    );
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

  private getActions(ctx: LuaEventDataFolderContext): readonly ActionSummary[] {
    const key = normalizeFolderKey(ctx.folder.uri.fsPath);
    const cached = this.actionsCache.get(key);
    if (cached) {
      return cached;
    }
    const actionsPath = path.join(ctx.folder.uri.fsPath, "actions.json");
    let summaries: readonly ActionSummary[] = [];
    try {
      const openDoc = vscode.workspace.textDocuments.find(
        (doc) =>
          doc.uri.scheme === "file" &&
          normalizeFolderKey(doc.uri.fsPath) === normalizeFolderKey(actionsPath)
      );
      const raw = openDoc ? openDoc.getText() : fs.readFileSync(actionsPath, "utf8");
      summaries = extractActionSummaries(raw);
    } catch {
      summaries = [];
    }
    this.actionsCache.set(key, summaries);
    return summaries;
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
    const compCtx = findEventDataCompletionContext(text, offset, ctx.packageType);
    if (!compCtx) {
      return undefined;
    }

    const range = new vscode.Range(
      document.positionAt(compCtx.replaceStart),
      document.positionAt(compCtx.replaceEnd)
    );

    if (compCtx.kind === "field") {
      const fields = collectFieldsForEventTypes(compCtx.eventTypes);
      return fields.map((entry, idx) => {
        const item = new vscode.CompletionItem(entry.field.name, vscode.CompletionItemKind.Field);
        item.detail = `${entry.field.type} — ${entry.field.description}`;
        item.documentation = new vscode.MarkdownString(
          formatEventFieldMarkdown(entry.field, entry.eventTypes)
        );
        item.range = range;
        item.sortText = `0_${String(idx).padStart(2, "0")}_${entry.field.name}`;
        return item;
      });
    }

    // `fieldValue` completion
    const fields = collectFieldsForEventTypes(compCtx.eventTypes);
    const matched = fields.find((entry) => entry.field.name === compCtx.fieldName);
    if (!matched) {
      return undefined;
    }

    const items: vscode.CompletionItem[] = [];

    if (matched.field.enumValues && matched.field.enumValues.length > 0) {
      const allowedEnums =
        ctx.packageType === "screensaver"
          ? matched.field.enumValues.filter((opt) => opt.screensaverSupported !== false)
          : matched.field.enumValues;

      for (let idx = 0; idx < allowedEnums.length; idx += 1) {
        const opt = allowedEnums[idx];
        const isStr = typeof opt.value === "string";
        if (compCtx.inString && !isStr) {
          continue;
        }
        const label = String(opt.value);
        const insertText = isStr
          ? compCtx.inString
            ? String(opt.value)
            : `"${opt.value}"`
          : String(opt.value);
        const item = new vscode.CompletionItem(label, vscode.CompletionItemKind.EnumMember);
        item.detail = opt.description;
        item.documentation = new vscode.MarkdownString(
          `**\`event.data.${matched.field.name} == ${JSON.stringify(opt.value)}\`**\n\n${opt.description}`
        );
        item.insertText = insertText;
        item.range = range;
        item.sortText = `0_${String(idx).padStart(2, "0")}_${label}`;
        items.push(item);
      }
      return items;
    }

    if (matched.field.dynamicKind === "actionId") {
      const actions = this.getActions(ctx);
      return actions.map((act, idx) => {
        const item = new vscode.CompletionItem(act.id, vscode.CompletionItemKind.EnumMember);
        item.detail = act.keysPreview
          ? `${act.description || "游戏动作"} [${act.keysPreview}]`
          : act.description || "游戏动作";
        const keysLine = act.keysPreview ? `\n\n默认按键：\`${act.keysPreview}\`` : "";
        item.documentation = new vscode.MarkdownString(
          `**动作 ID \`${act.id}\`**（定义于 \`actions.json\`）\n\n${act.description || "游戏动作"}${keysLine}`
        );
        item.insertText = compCtx.inString ? act.id : `"${act.id}"`;
        item.range = range;
        item.sortText = `0_${String(idx).padStart(3, "0")}_${act.id}`;
        return item;
      });
    }

    if (matched.field.dynamicKind === "keyCode") {
      return PHYSICAL_KEY_CODES.map((keyInfo, idx) => {
        const item = new vscode.CompletionItem(keyInfo.code, vscode.CompletionItemKind.EnumMember);
        item.detail = `${keyInfo.group} — ${keyInfo.description}`;
        item.documentation = new vscode.MarkdownString(
          `**物理键码 \`${keyInfo.code}\`**（${keyInfo.group}）\n\n${keyInfo.description}`
        );
        item.insertText = compCtx.inString ? keyInfo.code : `"${keyInfo.code}"`;
        item.range = range;
        item.sortText = `0_${String(idx).padStart(3, "0")}_${keyInfo.code}`;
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
    const actions = this.getActions(ctx);
    const result = resolveEventDataHover(
      document.getText(),
      document.offsetAt(position),
      actions,
      ctx.packageType
    );
    if (!result) {
      return undefined;
    }
    return new vscode.Hover(
      new vscode.MarkdownString(result.markdown),
      new vscode.Range(document.positionAt(result.start), document.positionAt(result.end))
    );
  }
}
