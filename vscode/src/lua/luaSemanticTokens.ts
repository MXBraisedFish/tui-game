import * as vscode from "vscode";
import { normalizeFolderKey } from "../core/projectDetector";
import {
  SEMANTIC_TOKEN_MODIFIERS,
  SEMANTIC_TOKEN_TYPES,
  tokenizeTuiGameLua,
} from "./luaLexer";

export const TUI_GAME_SEMANTIC_LEGEND = new vscode.SemanticTokensLegend(
  [...SEMANTIC_TOKEN_TYPES],
  [...SEMANTIC_TOKEN_MODIFIERS]
);

/**
 * Semantic token provider active ONLY for Lua files belonging to detected TUI GAME workspaces.
 *
 * Overrides VS Code's built-in Lua TextMate highlights for redirected/removed native Lua APIs
 * while highlighting TUI GAME libraries, constants, and lifecycle callbacks.
 */
export class TuiGameLuaSemanticTokensProvider implements vscode.DocumentSemanticTokensProvider {
  private readonly emitter = new vscode.EventEmitter<void>();
  public readonly onDidChangeSemanticTokens = this.emitter.event;

  constructor(private readonly getActiveFolderKeys: () => ReadonlySet<string>) {}

  public refresh(): void {
    this.emitter.fire();
  }

  public dispose(): void {
    this.emitter.dispose();
  }

  public provideDocumentSemanticTokens(
    document: vscode.TextDocument
  ): vscode.ProviderResult<vscode.SemanticTokens> {
    const folder = vscode.workspace.getWorkspaceFolder(document.uri);
    if (!folder) {
      return undefined;
    }
    if (!this.getActiveFolderKeys().has(normalizeFolderKey(folder.uri.fsPath))) {
      return undefined;
    }

    const enabled = vscode.workspace
      .getConfiguration("tuiGame", folder.uri)
      .get<boolean>("enableSemanticHighlighting", true);
    if (!enabled) {
      return undefined;
    }

    const builder = new vscode.SemanticTokensBuilder(TUI_GAME_SEMANTIC_LEGEND);
    for (const item of tokenizeTuiGameLua(document.getText())) {
      builder.push(
        item.line,
        item.startChar,
        item.length,
        item.tokenType,
        item.tokenModifiers
      );
    }
    return builder.build();
  }
}
