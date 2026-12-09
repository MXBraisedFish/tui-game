import * as vscode from "vscode";
import { normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale } from "../i18n";
import { formatHtmlQuoteCallout } from "../theme/styleSchema";
import { readStyleConfig } from "../theme/styleLoader";
import {
  ApiIndex,
  formatWritableValuesHint,
  loadApiIndex,
  resolveWritableValues,
} from "./luaApiIndex";
import { analyzeLuaCallContext, formatLuaTableKey } from "./luaCallContext";

function getDocumentPrefix(document: vscode.TextDocument, position: vscode.Position): string {
  const startLine = Math.max(0, position.line - 80);
  const range = new vscode.Range(new vscode.Position(startLine, 0), position);
  return document.getText(range);
}

/**
 * Provides options-table-aware Signature Help and Completion inside TUI GAME Lua workspaces.
 *
 * - In Signature Help (`(` / `,` / `{` / `=`): expands the trailing `options` table directly
 *   with writable field names, types, defaults, and allowed constant/boolean values.
 * - In Completion (`{` / `,` / `=` / ` `): auto-suggests unwritten option keys and immediately
 *   suggests valid values/constants after `=`.
 */
export class TuiGameLuaOptionsProvider
  implements vscode.SignatureHelpProvider, vscode.CompletionItemProvider
{
  private readonly cache = new Map<SupportedLocale, ApiIndex | undefined>();

  constructor(
    private readonly extensionPath: string,
    private readonly getActiveFolderLocale: (folderKey: string) => SupportedLocale | undefined
  ) {}

  public clearCache(): void {
    this.cache.clear();
  }

  private resolveIndexForDocument(document: vscode.TextDocument): ApiIndex | undefined {
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    if (!folder) {
      return undefined;
    }
    const locale = this.getActiveFolderLocale(normalizeFolderKey(folder.uri.fsPath));
    if (!locale) {
      return undefined;
    }
    if (!this.cache.has(locale)) {
      this.cache.set(locale, loadApiIndex(this.extensionPath, locale));
    }
    return this.cache.get(locale);
  }

  public provideSignatureHelp(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.ProviderResult<vscode.SignatureHelp> {
    const index = this.resolveIndexForDocument(document);
    if (!index) {
      return undefined;
    }

    const ctx = analyzeLuaCallContext(getDocumentPrefix(document, position));
    if (!ctx) {
      return undefined;
    }

    const method = index.methods[ctx.callee];
    if (!method || method.optional.length === 0) {
      return undefined;
    }

    const optionsParamIndex = method.required.length;
    // Provide our enriched Signature Help specifically when editing the trailing options table
    // (or right at the options argument slot), avoiding redundant noise on required positional args.
    if (ctx.argIndex !== optionsParamIndex) {
      return undefined;
    }

    const paramLabels: string[] = method.required.map((p) => `${p.name}: ${p.type}`);
    const previewKeys = method.optional
      .slice(0, 4)
      .map((o) => `${formatLuaTableKey(o.name)}?`)
      .join(", ");
    const ellipsis = method.optional.length > 4 ? ", ..." : "";
    const optionsLabel = `options?: { ${previewKeys}${ellipsis} }`;
    paramLabels.push(optionsLabel);

    const retSuffix = method.returns.length > 0 ? ` -> ${method.returns.join(", ")}` : "";
    const sigLabel = `${ctx.callee}(${paramLabels.join(", ")})${retSuffix}`;

    const signature = new vscode.SignatureInformation(sigLabel);
    signature.parameters = [
      ...method.required.map(
        (p) => new vscode.ParameterInformation(`${p.name}: ${p.type}`, p.description)
      ),
      new vscode.ParameterInformation(optionsLabel),
    ];

    const md = new vscode.MarkdownString();
    md.isTrusted = false;

    if (ctx.insideOptionsTable && ctx.tablePhase === "value" && ctx.currentKey) {
      const activeOpt = method.optional.find((o) => o.name === ctx.currentKey);
      if (activeOpt) {
        const defaultText = activeOpt.default ? `，默认 ${activeOpt.default}` : "";
        md.appendMarkdown(
          `**当前选填项**：\`${formatLuaTableKey(activeOpt.name)}\` (\`${activeOpt.type}\`${defaultText})\n\n`
        );
        md.appendMarkdown(`${activeOpt.description}\n\n`);
        const values = resolveWritableValues(activeOpt, index);
        if (values.length > 0) {
          md.appendMarkdown(`---\n\n**可写值**：\n`);
          for (const val of values.slice(0, 14)) {
            const valHint = val.value ? `（${val.value}）` : "";
            md.appendMarkdown(`- \`${val.symbol}\`${valHint} — ${val.summary}\n`);
          }
          if (values.length > 14) {
            md.appendMarkdown(`- ……共 ${values.length} 项（输入或按 Ctrl+Space 查看全部补全）\n`);
          }
        }
      }
    }

    if (md.value.length === 0) {
      const title = "**选填参数**";
      md.appendMarkdown(`${method.summary}\n\n---\n\n${title}\n`);
      for (const opt of method.optional) {
        const usedMark = ctx.usedKeys.has(opt.name) ? "*(已填)* " : "";
        const defaultPart = opt.default ? `，默认 ${opt.default}` : "";
        const values = resolveWritableValues(opt, index);
        const valuesHint = formatWritableValuesHint(values);
        const valuesPart = valuesHint ? `；可写值：${valuesHint}` : "";
        md.appendMarkdown(
          `- ${usedMark}\`${formatLuaTableKey(opt.name)}\` (\`${opt.type}\`${defaultPart}) — ${opt.description}${valuesPart}\n`
        );
      }
    }

    signature.documentation = md;

    const help = new vscode.SignatureHelp();
    help.signatures = [signature];
    help.activeSignature = 0;
    help.activeParameter = optionsParamIndex;
    return help;
  }

  public provideCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.ProviderResult<vscode.CompletionItem[]> {
    const index = this.resolveIndexForDocument(document);
    if (!index) {
      return undefined;
    }

    const ctx = analyzeLuaCallContext(getDocumentPrefix(document, position));
    if (!ctx || !ctx.insideOptionsTable) {
      return undefined;
    }

    const method = index.methods[ctx.callee];
    if (!method || method.optional.length === 0 || ctx.argIndex !== method.required.length) {
      return undefined;
    }

    // 1. Suggest option keys inside `{ ... }`
    if (ctx.tablePhase === "key") {
      const items: vscode.CompletionItem[] = [];
      method.optional.forEach((opt, idx) => {
        if (ctx.usedKeys.has(opt.name)) {
          return;
        }
        const keyText = formatLuaTableKey(opt.name);
        const item = new vscode.CompletionItem(keyText, vscode.CompletionItemKind.Field);
        item.detail = `${opt.type}${opt.default ? `（默认 ${opt.default}）` : ""}`;
        item.sortText = `00_${String(idx).padStart(3, "0")}`;
        item.filterText = `${opt.name} ${keyText}`;
        item.insertText = new vscode.SnippetString(`${keyText} = $0`);

        const values = resolveWritableValues(opt, index);
        if (values.length > 0) {
          item.command = {
            command: "editor.action.triggerSuggest",
            title: "触发可写值补全",
          };
        }

        const style = readStyleConfig(document.uri);
        const doc = new vscode.MarkdownString();
        doc.supportHtml = true;
        doc.appendMarkdown(`${opt.description}\n\n`);
        if (opt.default) {
          doc.appendMarkdown(`${formatHtmlQuoteCallout(`**默认值**：${opt.default}`, style.quoteBarColor)}\n\n`);
        }
        const hint = formatWritableValuesHint(values);
        if (hint) {
          doc.appendMarkdown(`**可写值**：${hint}`);
        }
        item.documentation = doc;
        items.push(item);
      });
      return items;
    }

    // 2. Suggest writable values after `optionKey = `
    if (ctx.tablePhase === "value" && ctx.currentKey) {
      const opt = method.optional.find((o) => o.name === ctx.currentKey);
      if (!opt) {
        return undefined;
      }
      const values = resolveWritableValues(opt, index);
      if (values.length === 0) {
        return undefined;
      }
      const normalizedDefault = opt.default.replace(/`/g, "").trim();
      return values.map((val, idx) => {
        const isDefault = val.symbol === normalizedDefault;
        const kind =
          val.symbol === "true" || val.symbol === "false"
            ? vscode.CompletionItemKind.Keyword
            : vscode.CompletionItemKind.EnumMember;
        const item = new vscode.CompletionItem(val.symbol, kind);
        item.detail = isDefault
          ? `${opt.name} 的默认值`
          : val.value
            ? `等值 ${val.value}`
            : opt.type;
        item.sortText = `${isDefault ? "00" : "01"}_${String(idx).padStart(3, "0")}`;
        const style = readStyleConfig(document.uri);
        const doc = new vscode.MarkdownString();
        doc.supportHtml = true;
        doc.appendMarkdown(`${val.summary}`);
        if (val.value) {
          doc.appendMarkdown(
            `\n\n${formatHtmlQuoteCallout(`**等值**：\`${val.value}\``, style.quoteBarColor)}`
          );
        }
        item.documentation = doc;
        return item;
      });
    }

    return undefined;
  }
}
