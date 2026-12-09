import * as vscode from "vscode";
import { TuiGameStyleConfig, resolveStyleConfig } from "./styleSchema";

/**
 * Load effective `tuiGame.styles.*` settings for an optional workspace scope.
 */
export function readStyleConfig(scope?: vscode.ConfigurationScope): TuiGameStyleConfig {
  const cfg = vscode.workspace.getConfiguration("tuiGame", scope);
  return resolveStyleConfig({
    quoteBarColor: cfg.get("styles.quoteBarColor"),
    richText: {
      prefixColor: cfg.get("styles.richText.prefixColor"),
      tagColor: cfg.get("styles.richText.tagColor"),
      placeholderColor: cfg.get("styles.richText.placeholderColor"),
      escapeColor: cfg.get("styles.richText.escapeColor"),
      enableInlineStylePreview: cfg.get("styles.richText.enableInlineStylePreview"),
    },
  });
}
