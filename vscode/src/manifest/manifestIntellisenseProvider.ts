import * as path from "node:path";
import * as vscode from "vscode";
import { TuiGamePackageType, normalizeFolderKey } from "../core/projectDetector";
import {
  ManifestCompletionCandidate,
  getManifestCompletions,
  resolveManifestHover,
} from "./manifestIntellisense";
import { ManifestFileKind, applicableConfigFiles } from "./validator";

const ALL_MANIFEST_FILES: readonly ManifestFileKind[] = [
  "package.json",
  "display.json",
  "game.json",
  "screensaver.json",
  "actions.json",
];

function asManifestFileKind(fileName: string): ManifestFileKind | undefined {
  const lower = fileName.toLowerCase();
  return ALL_MANIFEST_FILES.find((kind) => kind === lower);
}

function mapCompletionKind(kind: ManifestCompletionCandidate["kind"]): vscode.CompletionItemKind {
  switch (kind) {
    case "property":
      return vscode.CompletionItemKind.Property;
    case "enum":
      return vscode.CompletionItemKind.EnumMember;
    case "snippet":
      return vscode.CompletionItemKind.Snippet;
    case "file":
      return vscode.CompletionItemKind.File;
    case "keyword":
      return vscode.CompletionItemKind.Keyword;
    default:
      return vscode.CompletionItemKind.Value;
  }
}

export interface ManifestIntellisenseFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly packageType: TuiGamePackageType | undefined;
  readonly enabled: boolean;
}

/**
 * Provides schema-driven completion and hover documentation for TUI GAME root JSON configs
 * (`package.json`, `display.json`, `game.json`, `screensaver.json`, `actions.json`).
 */
export class ManifestIntellisenseProvider
  implements vscode.CompletionItemProvider, vscode.HoverProvider
{
  private readonly folderMap = new Map<string, ManifestIntellisenseFolderContext>();

  public refreshFolders(contexts: readonly ManifestIntellisenseFolderContext[]): void {
    this.folderMap.clear();
    for (const ctx of contexts) {
      this.folderMap.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }
  }

  private resolveTarget(
    document: vscode.TextDocument
  ): { fileKind: ManifestFileKind; packageRoot: string } | undefined {
    if (document.uri.scheme !== "file") {
      return undefined;
    }
    const fileKind = asManifestFileKind(path.basename(document.uri.fsPath));
    if (!fileKind) {
      return undefined;
    }
    const dirKey = normalizeFolderKey(path.dirname(document.uri.fsPath));
    const ctx = this.folderMap.get(dirKey);
    if (!ctx || !ctx.enabled) {
      return undefined;
    }
    if (!applicableConfigFiles(ctx.packageType).includes(fileKind)) {
      return undefined;
    }
    return { fileKind, packageRoot: ctx.folder.uri.fsPath };
  }

  public provideCompletionItems(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.CompletionItem[] | undefined {
    const target = this.resolveTarget(document);
    if (!target) {
      return undefined;
    }
    const text = document.getText();
    const offset = document.offsetAt(position);
    const candidates = getManifestCompletions(target.fileKind, text, offset, target.packageRoot);
    if (candidates.length === 0) {
      return undefined;
    }

    return candidates.map((cand) => {
      const item = new vscode.CompletionItem(cand.label, mapCompletionKind(cand.kind));
      item.detail = cand.detail;
      item.documentation = new vscode.MarkdownString(cand.documentation);
      item.sortText = cand.sortText;
      item.range = new vscode.Range(
        document.positionAt(cand.replaceStart),
        document.positionAt(cand.replaceEnd)
      );
      item.insertText = cand.isSnippet
        ? new vscode.SnippetString(cand.insertText)
        : cand.insertText;
      return item;
    });
  }

  public provideHover(
    document: vscode.TextDocument,
    position: vscode.Position
  ): vscode.Hover | undefined {
    const target = this.resolveTarget(document);
    if (!target) {
      return undefined;
    }
    const text = document.getText();
    const offset = document.offsetAt(position);
    const result = resolveManifestHover(target.fileKind, text, offset);
    if (!result) {
      return undefined;
    }
    const md = new vscode.MarkdownString(result.markdown);
    return new vscode.Hover(
      md,
      new vscode.Range(document.positionAt(result.start), document.positionAt(result.end))
    );
  }
}
