import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import { TuiGamePackageType, normalizeFolderKey } from "../core/projectDetector";
import { SupportedLocale } from "../i18n";
import { validateManifestResources } from "./resourceValidator";
import {
  ManifestFileKind,
  ManifestIssue,
  applicableConfigFiles,
  validateManifestFile,
} from "./validator";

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

/** Convert a UTF-16 character offset in `text` to a VS Code `Position`. */
function offsetToPosition(text: string, offset: number): vscode.Position {
  const clamped = Math.max(0, Math.min(offset, text.length));
  let line = 0;
  let lastLineStart = 0;
  for (let i = 0; i < clamped; i += 1) {
    if (text.charCodeAt(i) === 10 /* \n */) {
      line += 1;
      lastLineStart = i + 1;
    }
  }
  return new vscode.Position(line, clamped - lastLineStart);
}

function toVsCodeDiagnostics(text: string, issues: readonly ManifestIssue[]): vscode.Diagnostic[] {
  return issues.map((issue) => {
    const startPos = offsetToPosition(text, issue.start);
    const endOffset = issue.end > issue.start ? issue.end : Math.min(issue.start + 1, text.length);
    const endPos = offsetToPosition(text, endOffset);
    const severity =
      issue.severity === "error"
        ? vscode.DiagnosticSeverity.Error
        : vscode.DiagnosticSeverity.Warning;
    const diag = new vscode.Diagnostic(new vscode.Range(startPos, endPos), issue.message, severity);
    diag.source = "TUI GAME";
    diag.code = issue.code;
    return diag;
  });
}

export interface ActiveFolderState {
  folder: vscode.WorkspaceFolder;
  packageType: TuiGamePackageType | undefined;
  locale: SupportedLocale;
  enableValidation: boolean;
}

function readOpenEditorText(absPath: string): string | undefined {
  const targetKey = normalizeFolderKey(absPath);
  const doc = vscode.workspace.textDocuments.find(
    (item) => item.uri.scheme === "file" && normalizeFolderKey(item.uri.fsPath) === targetKey
  );
  return doc?.getText();
}

/**
 * Manages VS Code Diagnostics for TUI GAME package config files
 * (`package.json`, `display.json`, `game.json`, `screensaver.json`, `actions.json`).
 */
export class ManifestDiagnosticsProvider implements vscode.Disposable {
  private readonly collection: vscode.DiagnosticCollection;
  private readonly folderStates = new Map<string, ActiveFolderState>();

  constructor() {
    this.collection = vscode.languages.createDiagnosticCollection("tui-game-manifest");
  }

  public dispose(): void {
    this.collection.dispose();
  }

  /** Replace tracked TUI GAME folders and revalidate all applicable config files. */
  public async refreshAll(states: readonly ActiveFolderState[]): Promise<void> {
    this.folderStates.clear();
    this.collection.clear();

    for (const state of states) {
      const key = normalizeFolderKey(state.folder.uri.fsPath);
      this.folderStates.set(key, state);
      if (state.enableValidation) {
        await this.validateFolder(state);
      }
    }
  }

  /** Revalidate a single open/edited document if it is a root manifest in an active TUI GAME folder. */
  public validateOpenDocument(document: vscode.TextDocument): void {
    if (document.uri.scheme !== "file") {
      return;
    }
    const kind = asManifestFileKind(path.basename(document.uri.fsPath));
    if (!kind) {
      return;
    }
    const dirKey = normalizeFolderKey(path.dirname(document.uri.fsPath));
    const state = this.folderStates.get(dirKey);
    if (!state || !state.enableValidation) {
      this.collection.delete(document.uri);
      return;
    }

    const text = document.getText();
    const fieldIssues = validateManifestFile(kind, state.packageType, text, state.locale);
    if (!fieldIssues) {
      this.collection.delete(document.uri);
      return;
    }
    const resourceIssues = validateManifestResources(
      state.folder.uri.fsPath,
      kind,
      state.packageType,
      text,
      state.locale,
      readOpenEditorText
    );
    this.collection.set(document.uri, toVsCodeDiagnostics(text, [...fieldIssues, ...resourceIssues]));
  }

  /** Revalidate a root config file by URI (preferring open editor buffer over disk content). */
  public async validateFileUri(uri: vscode.Uri): Promise<void> {
    if (uri.scheme !== "file") {
      return;
    }
    const kind = asManifestFileKind(path.basename(uri.fsPath));
    if (!kind) {
      return;
    }
    const dirKey = normalizeFolderKey(path.dirname(uri.fsPath));
    const state = this.folderStates.get(dirKey);
    if (!state || !state.enableValidation) {
      this.collection.delete(uri);
      return;
    }

    const openDoc = vscode.workspace.textDocuments.find(
      (doc) => normalizeFolderKey(doc.uri.fsPath) === normalizeFolderKey(uri.fsPath)
    );
    if (openDoc) {
      this.validateOpenDocument(openDoc);
      return;
    }

    try {
      const text = await fs.promises.readFile(uri.fsPath, "utf8");
      const fieldIssues = validateManifestFile(kind, state.packageType, text, state.locale);
      if (!fieldIssues) {
        this.collection.delete(uri);
        return;
      }
      const resourceIssues = validateManifestResources(
        state.folder.uri.fsPath,
        kind,
        state.packageType,
        text,
        state.locale
      );
      this.collection.set(uri, toVsCodeDiagnostics(text, [...fieldIssues, ...resourceIssues]));
    } catch {
      this.collection.delete(uri);
    }
  }

  /** Revalidate all config files in a specific active folder (e.g. after asset/language edits). */
  public async revalidateFolderByKey(folderKey: string): Promise<void> {
    const state = this.folderStates.get(folderKey);
    if (state && state.enableValidation) {
      await this.validateFolder(state);
    }
  }

  public clearUri(uri: vscode.Uri): void {
    this.collection.delete(uri);
  }

  private async validateFolder(state: ActiveFolderState): Promise<void> {
    const applicable = new Set(applicableConfigFiles(state.packageType));
    for (const fileKind of ALL_MANIFEST_FILES) {
      const filePath = path.join(state.folder.uri.fsPath, fileKind);
      const uri = vscode.Uri.file(filePath);
      if (!applicable.has(fileKind)) {
        this.collection.delete(uri);
        continue;
      }
      await this.validateFileUri(uri);
    }
  }
}
