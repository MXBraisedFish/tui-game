/**
 * Centralized style configuration schema for TUI GAME VS Code extension.
 *
 * Kept independent from VS Code APIs so defaults, validation, and formatting
 * can be shared and unit-tested cleanly. Future visual features should add
 * style tokens here and expose matching `tuiGame.styles.*` settings.
 */

export interface RichTextStyleTokens {
  /** Color of the `f%` rich-text prefix. */
  prefixColor: string;
  /** Color of style tags such as `<fg:red>`, `<b>`, `</fg>`, `<reset>`. */
  tagColor: string;
  /** Color of replacement placeholders `{value:...}`, `{key:...}`, `{key_default:...}`. */
  placeholderColor: string;
  /** Color of escape sequences `\<`, `\>`, `\{`, `\}`, `\\`, `\f`. */
  escapeColor: string;
  /** Whether to render live bold/italic/underline/strike & color previews on rich-text body segments. */
  enableInlineStylePreview: boolean;
}

export interface PatternHighlightStyleTokens {
  /** Format / binary type specifiers (`%d`, `f`, `I`, `c`, `s`). */
  specifierColor: string;
  /** Character classes & escape sequences (`\d`, `\s`, `%a`, `%d`, `%%`, `x`, `X`). */
  escapeColor: string;
  /** Bracketed character classes (`[a-z]`, `[^%s]`). */
  charClassColor: string;
  /** Capture groups & regex group headers (`(`, `)`, `(?:`, `(?P<name>`). */
  groupColor: string;
  /** Quantifiers, widths, precisions & binary sizes (`+`, `*`, `?`, `{1,3}`, `.2`, `4`). */
  quantifierColor: string;
  /** Anchors, alternation, wildcards & endianness prefixes (`^`, `$`, `|`, `.`, `<`, `>`, `=`, `!`). */
  anchorColor: string;
  /** Invalid or unrecognized format / binary specifiers. */
  invalidColor: string;
}

export interface TuiGameStyleConfig {
  /** Color of the `▌` callout bar in extension-rendered Markdown popups (light green by default). */
  quoteBarColor: string;
  /** Rich-text editor decoration palette and preview toggles. */
  richText: RichTextStyleTokens;
  /** Binary, regex, Lua pattern, and format string syntax highlighting palette. */
  pattern: PatternHighlightStyleTokens;
}

export const DEFAULT_STYLE_CONFIG: Readonly<TuiGameStyleConfig> = Object.freeze({
  quoteBarColor: "#8fd694",
  richText: Object.freeze({
    prefixColor: "#4ec9b0",
    tagColor: "#c586c0",
    placeholderColor: "#dcdcaa",
    escapeColor: "#d7ba7d",
    enableInlineStylePreview: true,
  }),
  pattern: Object.freeze({
    specifierColor: "#4fc1ff",
    escapeColor: "#dcdcaa",
    charClassColor: "#d16969",
    groupColor: "#c586c0",
    quantifierColor: "#b5cea8",
    anchorColor: "#569cd6",
    invalidColor: "#f44747",
  }),
});

const SAFE_CSS_COLOR_PATTERN =
  /^(?:#[0-9a-fA-F]{3,8}|rgb\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*\)|rgba\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*(?:0|1|0?\.\d+)\s*\))$/;

/** Return `candidate` if it is a safe hex/rgb(a) CSS color string, otherwise `fallback`. */
export function sanitizeCssColor(candidate: unknown, fallback: string): string {
  if (typeof candidate !== "string") {
    return fallback;
  }
  const trimmed = candidate.trim();
  return SAFE_CSS_COLOR_PATTERN.test(trimmed) ? trimmed : fallback;
}

export interface StyleConfigOverrides {
  quoteBarColor?: unknown;
  richText?: {
    prefixColor?: unknown;
    tagColor?: unknown;
    placeholderColor?: unknown;
    escapeColor?: unknown;
    enableInlineStylePreview?: unknown;
  };
  pattern?: {
    specifierColor?: unknown;
    escapeColor?: unknown;
    charClassColor?: unknown;
    groupColor?: unknown;
    quantifierColor?: unknown;
    anchorColor?: unknown;
    invalidColor?: unknown;
  };
}

/** Merge user overrides with `DEFAULT_STYLE_CONFIG`, sanitizing color tokens. */
export function resolveStyleConfig(overrides?: StyleConfigOverrides): TuiGameStyleConfig {
  const rt = overrides?.richText;
  const pt = overrides?.pattern;
  return {
    quoteBarColor: sanitizeCssColor(overrides?.quoteBarColor, DEFAULT_STYLE_CONFIG.quoteBarColor),
    richText: {
      prefixColor: sanitizeCssColor(rt?.prefixColor, DEFAULT_STYLE_CONFIG.richText.prefixColor),
      tagColor: sanitizeCssColor(rt?.tagColor, DEFAULT_STYLE_CONFIG.richText.tagColor),
      placeholderColor: sanitizeCssColor(
        rt?.placeholderColor,
        DEFAULT_STYLE_CONFIG.richText.placeholderColor
      ),
      escapeColor: sanitizeCssColor(rt?.escapeColor, DEFAULT_STYLE_CONFIG.richText.escapeColor),
      enableInlineStylePreview:
        typeof rt?.enableInlineStylePreview === "boolean"
          ? rt.enableInlineStylePreview
          : DEFAULT_STYLE_CONFIG.richText.enableInlineStylePreview,
    },
    pattern: {
      specifierColor: sanitizeCssColor(
        pt?.specifierColor,
        DEFAULT_STYLE_CONFIG.pattern.specifierColor
      ),
      escapeColor: sanitizeCssColor(pt?.escapeColor, DEFAULT_STYLE_CONFIG.pattern.escapeColor),
      charClassColor: sanitizeCssColor(
        pt?.charClassColor,
        DEFAULT_STYLE_CONFIG.pattern.charClassColor
      ),
      groupColor: sanitizeCssColor(pt?.groupColor, DEFAULT_STYLE_CONFIG.pattern.groupColor),
      quantifierColor: sanitizeCssColor(
        pt?.quantifierColor,
        DEFAULT_STYLE_CONFIG.pattern.quantifierColor
      ),
      anchorColor: sanitizeCssColor(pt?.anchorColor, DEFAULT_STYLE_CONFIG.pattern.anchorColor),
      invalidColor: sanitizeCssColor(pt?.invalidColor, DEFAULT_STYLE_CONFIG.pattern.invalidColor),
    },
  };
}

/**
 * Format a `▌ text` callout line for extension-owned `MarkdownString` (`supportHtml = true`),
 * coloring only the `▌` bar while leaving body text in the theme's default foreground.
 */
export function formatHtmlQuoteCallout(text: string, quoteBarColor: string): string {
  const safeColor = sanitizeCssColor(quoteBarColor, DEFAULT_STYLE_CONFIG.quoteBarColor);
  return `<span style="color:${safeColor};">▌</span> ${text}`;
}
