import * as vscode from "vscode";
import { normalizeFolderKey } from "../core/projectDetector";
import { TUI_GAME_PACKAGE_LANGUAGE_ID } from "../npm/npmConfig";
import {
  ColorLiteralFormat,
  formatColorLiteral,
  scanJsonColorLiterals,
  scanLuaColorLiterals,
} from "./colorLiteralScanner";

export interface ColorPickerFolderContext {
  readonly folder: vscode.WorkspaceFolder;
  readonly enabled: boolean;
}

/**
 * Provides native VS Code inline color swatches and interactive color picker
 * for `#RRGGBB` and `rgb(r, g, b)` literals in TUI GAME Lua scripts and JSON rich-text strings.
 */
export class TuiGameColorProvider implements vscode.DocumentColorProvider {
  private readonly folders = new Map<string, ColorPickerFolderContext>();

  public refreshFolders(contexts: readonly ColorPickerFolderContext[]): void {
    this.folders.clear();
    for (const ctx of contexts) {
      this.folders.set(normalizeFolderKey(ctx.folder.uri.fsPath), ctx);
    }
  }

  private isEnabledForDocument(document: vscode.TextDocument): boolean {
    if (document.uri.scheme !== "file") {
      return false;
    }
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    if (!folder) {
      return false;
    }
    const ctx = this.folders.get(normalizeFolderKey(folder.uri.fsPath));
    return Boolean(ctx && ctx.enabled);
  }

  public provideDocumentColors(document: vscode.TextDocument): vscode.ColorInformation[] {
    if (!this.isEnabledForDocument(document)) {
      return [];
    }

    const text = document.getText();
    const matches =
      document.languageId === "lua"
        ? scanLuaColorLiterals(text)
        : document.languageId === "json" ||
            document.languageId === "jsonc" ||
            document.languageId === TUI_GAME_PACKAGE_LANGUAGE_ID
          ? scanJsonColorLiterals(text)
          : [];

    return matches.map((m) => {
      const range = new vscode.Range(document.positionAt(m.start), document.positionAt(m.end));
      const color = new vscode.Color(m.red / 255, m.green / 255, m.blue / 255, 1);
      return new vscode.ColorInformation(range, color);
    });
  }

  public provideColorPresentations(
    color: vscode.Color,
    context: { readonly document: vscode.TextDocument; readonly range: vscode.Range }
  ): vscode.ColorPresentation[] {
    const r = Math.round(color.red * 255);
    const g = Math.round(color.green * 255);
    const b = Math.round(color.blue * 255);

    const existing = context.document.getText(context.range).trim();
    let preferredFormat: ColorLiteralFormat = "hex-lower";
    if (existing.startsWith("rgb(")) {
      preferredFormat = "rgb";
    } else if (/^#[0-9A-F]{6}$/.test(existing) && /[A-F]/.test(existing)) {
      preferredFormat = "hex-upper";
    }

    const hexText = formatColorLiteral(r, g, b, preferredFormat === "hex-upper" ? "hex-upper" : "hex-lower");
    const rgbText = formatColorLiteral(r, g, b, "rgb");

    const ordered = preferredFormat === "rgb" ? [rgbText, hexText] : [hexText, rgbText];
    return ordered.map((label) => {
      const pres = new vscode.ColorPresentation(label);
      pres.textEdit = vscode.TextEdit.replace(context.range, label);
      return pres;
    });
  }
}
