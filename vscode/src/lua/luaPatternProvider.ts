import * as vscode from "vscode";
import { normalizeFolderKey } from "../core/projectDetector";
import { readStyleConfig } from "../theme/styleLoader";
import { PatternHighlightStyleTokens } from "../theme/styleSchema";
import {
  PatternHighlightCategory,
  scanLuaPatternHighlights,
} from "./luaPatternHighlighter";

export interface LuaPatternFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly enabled: boolean;
}

const ALL_CATEGORIES: readonly PatternHighlightCategory[] = [
  "specifier",
  "escape",
  "charClass",
  "group",
  "quantifier",
  "anchor",
  "invalid",
];

/**
 * VS Code editor decoration provider applying syntax colors inside binary pack,
 * regular expression, Lua pattern, and `string.format` template literals.
 */
export class LuaPatternFeatureProvider implements vscode.Disposable {
  private readonly folderContexts = new Map<string, LuaPatternFolderContext>();
  private decorationTypes = new Map<PatternHighlightCategory, vscode.TextEditorDecorationType>();
  private currentPaletteKey = "";

  public dispose(): void {
    this.disposeDecorations();
  }

  private disposeDecorations(): void {
    for (const dec of this.decorationTypes.values()) {
      dec.dispose();
    }
    this.decorationTypes.clear();
    this.currentPaletteKey = "";
  }

  private ensureDecorations(palette: PatternHighlightStyleTokens): void {
    const key = JSON.stringify(palette);
    if (key === this.currentPaletteKey && this.decorationTypes.size > 0) {
      return;
    }
    this.disposeDecorations();
    this.currentPaletteKey = key;

    const colorMap: Record<PatternHighlightCategory, string> = {
      specifier: palette.specifierColor,
      escape: palette.escapeColor,
      charClass: palette.charClassColor,
      group: palette.groupColor,
      quantifier: palette.quantifierColor,
      anchor: palette.anchorColor,
      invalid: palette.invalidColor,
    };

    for (const category of ALL_CATEGORIES) {
      this.decorationTypes.set(
        category,
        vscode.window.createTextEditorDecorationType({
          color: colorMap[category],
          fontWeight: category === "specifier" || category === "invalid" ? "bold" : undefined,
          textDecoration:
            category === "invalid" ? `underline wavy ${colorMap[category]}` : undefined,
        })
      );
    }
  }

  public refreshAll(contexts: readonly LuaPatternFolderContext[]): void {
    this.folderContexts.clear();
    for (const ctx of contexts) {
      this.folderContexts.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }
    // Force decoration reload in case `tuiGame.styles.pattern.*` changed.
    this.disposeDecorations();
    for (const editor of vscode.window.visibleTextEditors) {
      this.updateEditorDecorations(editor);
    }
  }

  public updateEditorDecorations(editor: vscode.TextEditor): void {
    const doc = editor.document;
    if (doc.uri.scheme !== "file" || doc.languageId !== "lua") {
      this.clearEditor(editor);
      return;
    }
    const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
    if (!folder) {
      this.clearEditor(editor);
      return;
    }
    const ctx = this.folderContexts.get(normalizeFolderKey(folder.uri.fsPath));
    if (!ctx || !ctx.enabled) {
      this.clearEditor(editor);
      return;
    }

    const styles = readStyleConfig(folder.uri);
    this.ensureDecorations(styles.pattern);

    const spans = scanLuaPatternHighlights(doc.getText());
    const grouped = new Map<PatternHighlightCategory, vscode.Range[]>();
    for (const category of ALL_CATEGORIES) {
      grouped.set(category, []);
    }
    for (const span of spans) {
      const range = new vscode.Range(doc.positionAt(span.start), doc.positionAt(span.end));
      grouped.get(span.category)?.push(range);
    }

    for (const category of ALL_CATEGORIES) {
      const dec = this.decorationTypes.get(category);
      if (dec) {
        editor.setDecorations(dec, grouped.get(category) ?? []);
      }
    }
  }

  private clearEditor(editor: vscode.TextEditor): void {
    for (const dec of this.decorationTypes.values()) {
      editor.setDecorations(dec, []);
    }
  }
}
