import { SupportedLocale, formatMessage } from "../i18n";
import {
  StyleFlagName,
  VALID_PLACEHOLDER_KIND_SET,
  parseRichTextColor,
  resolveStyleFlag,
} from "./richTextSpec";

/** A decoded string literal from Lua or JSON with exact character-to-source offset mapping. */
export interface SourceStringLiteral {
  /** Decoded character sequence (runtime string value). */
  decoded: string;
  /** `offsets[i]` is the start offset in source text for `decoded[i]`. Length = `decoded.length + 1`. */
  offsets: number[];
  /** Start offset of the entire literal including quotes/brackets. */
  rawStart: number;
  /** End offset of the entire literal including quotes/brackets. */
  rawEnd: number;
  /** Start offset of the string inner content (after opening quote/brackets). */
  contentStart: number;
  /** End offset of the string inner content (before closing quote/brackets). */
  contentEnd: number;
}

export interface ActiveRichStyle {
  fgHex?: string;
  bgHex?: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strike: boolean;
  dim: boolean;
}

export type RichTextTokenKind = "prefix" | "tag" | "color" | "placeholder" | "escape" | "body";

export interface RichTextToken {
  kind: RichTextTokenKind;
  start: number;
  end: number;
  colorHex?: string;
  style?: ActiveRichStyle;
}

export interface RichTextIssue {
  severity: "error" | "warning";
  code: string;
  message: string;
  start: number;
  end: number;
}

export interface RichTextParseOutput {
  isRichText: boolean;
  tokens: RichTextToken[];
  issues: RichTextIssue[];
}

export type RichTextCursorContext =
  | { kind: "tag-open" }
  | { kind: "tag-close"; openTags: string[] }
  | { kind: "color"; target: "fg" | "bg" }
  | { kind: "placeholder-kind" }
  | { kind: "placeholder-action"; namespace: "key" | "key_default" };

function matchLongBracketOpen(source: string, index: number): number {
  if (source.charCodeAt(index) !== 91 /* [ */) {
    return -1;
  }
  let pos = index + 1;
  let eqCount = 0;
  while (pos < source.length && source.charCodeAt(pos) === 61 /* = */) {
    eqCount += 1;
    pos += 1;
  }
  if (pos < source.length && source.charCodeAt(pos) === 91 /* [ */) {
    return eqCount;
  }
  return -1;
}

/**
 * Scan all Lua string literals (`"..."`, `'...'`, `[[...]]`, `[=[...]=]`),
 * skipping comments and tracking exact character offsets for escape sequences.
 */
export function scanLuaStringLiterals(source: string): SourceStringLiteral[] {
  const results: SourceStringLiteral[] = [];
  let i = 0;
  const len = source.length;

  while (i < len) {
    const ch = source.charCodeAt(i);

    // Comments: `--` or `--[=[...]=]`
    if (ch === 45 /* - */ && i + 1 < len && source.charCodeAt(i + 1) === 45) {
      i += 2;
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        i += eqCount + 2;
        const closeToken = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closeToken, i);
        i = closeIdx === -1 ? len : closeIdx + closeToken.length;
      } else {
        const nl = source.indexOf("\n", i);
        i = nl === -1 ? len : nl + 1;
      }
      continue;
    }

    // Long bracket string: `[[...]]` or `[=[...]=]`
    if (ch === 91 /* [ */) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        const rawStart = i;
        let contentStart = i + eqCount + 2;
        // Lua spec: an immediate newline right after opening `[[` is ignored
        if (source.startsWith("\r\n", contentStart)) {
          contentStart += 2;
        } else if (source[contentStart] === "\n") {
          contentStart += 1;
        }
        const closeToken = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closeToken, contentStart);
        if (closeIdx === -1) {
          // Still expose unclosed long string while editing
          const contentEnd = len;
          const decoded = source.slice(contentStart, contentEnd);
          const offsets: number[] = [];
          for (let k = contentStart; k <= contentEnd; k += 1) {
            offsets.push(k);
          }
          results.push({ decoded, offsets, rawStart, rawEnd: len, contentStart, contentEnd });
          break;
        }
        const contentEnd = closeIdx;
        const rawEnd = closeIdx + closeToken.length;
        const decoded = source.slice(contentStart, contentEnd);
        const offsets: number[] = [];
        for (let k = contentStart; k <= contentEnd; k += 1) {
          offsets.push(k);
        }
        results.push({ decoded, offsets, rawStart, rawEnd, contentStart, contentEnd });
        i = rawEnd;
        continue;
      }
    }

    // Single or double quoted string: `'...'` or `"..."`
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      const quote = ch;
      const rawStart = i;
      i += 1;
      const contentStart = i;
      const chars: string[] = [];
      const offsets: number[] = [];

      while (i < len) {
        const cur = source.charCodeAt(i);
        if (cur === quote) {
          const contentEnd = i;
          offsets.push(contentEnd);
          i += 1;
          results.push({
            decoded: chars.join(""),
            offsets,
            rawStart,
            rawEnd: i,
            contentStart,
            contentEnd,
          });
          break;
        }
        if (cur === 10 /* \n */ || cur === 13 /* \r */) {
          // Unterminated quoted string while typing on this line
          const contentEnd = i;
          offsets.push(contentEnd);
          results.push({
            decoded: chars.join(""),
            offsets,
            rawStart,
            rawEnd: i,
            contentStart,
            contentEnd,
          });
          break;
        }
        if (cur === 92 /* \ */ && i + 1 < len) {
          const escStart = i;
          const next = source[i + 1];
          offsets.push(escStart);
          if (next === "n") {
            chars.push("\n");
            i += 2;
          } else if (next === "r") {
            chars.push("\r");
            i += 2;
          } else if (next === "t") {
            chars.push("\t");
            i += 2;
          } else if (next === "\\" || next === '"' || next === "'") {
            chars.push(next);
            i += 2;
          } else if (next === "a") {
            chars.push("\x07");
            i += 2;
          } else if (next === "b") {
            chars.push("\b");
            i += 2;
          } else if (next === "f") {
            // Note: in Lua quoted strings `\f` is form feed unless escaped as `\\f`
            chars.push("\f");
            i += 2;
          } else if (next === "v") {
            chars.push("\v");
            i += 2;
          } else if (next === "\n") {
            chars.push("\n");
            i += 2;
          } else {
            // Unknown escape (e.g. `\<`, `\{` when user typed single backslash): preserve char
            chars.push("\\");
            i += 1;
          }
          continue;
        }
        offsets.push(i);
        chars.push(source[i]);
        i += 1;
      }
      if (i === len && (results.length === 0 || results[results.length - 1].rawStart !== rawStart)) {
        offsets.push(len);
        results.push({
          decoded: chars.join(""),
          offsets,
          rawStart,
          rawEnd: len,
          contentStart,
          contentEnd: len,
        });
      }
      continue;
    }

    i += 1;
  }

  return results;
}

/**
 * Scan JSON string value literals (excluding property keys before `:`) with exact offset mapping.
 */
export function scanJsonStringLiterals(source: string): SourceStringLiteral[] {
  const results: SourceStringLiteral[] = [];
  let i = 0;
  const len = source.length;

  while (i < len) {
    if (source.charCodeAt(i) !== 34 /* " */) {
      i += 1;
      continue;
    }
    const rawStart = i;
    i += 1;
    const contentStart = i;
    const chars: string[] = [];
    const offsets: number[] = [];

    while (i < len) {
      const cur = source.charCodeAt(i);
      if (cur === 34) {
        const contentEnd = i;
        offsets.push(contentEnd);
        i += 1;
        // Skip JSON object property keys (string followed by whitespace + `:`)
        let look = i;
        while (look < len && (source[look] === " " || source[look] === "\t" || source[look] === "\r" || source[look] === "\n")) {
          look += 1;
        }
        if (source[look] !== ":") {
          results.push({
            decoded: chars.join(""),
            offsets,
            rawStart,
            rawEnd: i,
            contentStart,
            contentEnd,
          });
        }
        break;
      }
      if (cur === 92 /* \ */ && i + 1 < len) {
        const escStart = i;
        const next = source[i + 1];
        offsets.push(escStart);
        if (next === "n") {
          chars.push("\n");
          i += 2;
        } else if (next === "r") {
          chars.push("\r");
          i += 2;
        } else if (next === "t") {
          chars.push("\t");
          i += 2;
        } else if (next === "b") {
          chars.push("\b");
          i += 2;
        } else if (next === "f") {
          chars.push("\f");
          i += 2;
        } else if (next === '"' || next === "\\" || next === "/") {
          chars.push(next);
          i += 2;
        } else if (next === "u" && i + 5 < len && /^[0-9a-fA-F]{4}$/.test(source.slice(i + 2, i + 6))) {
          chars.push(String.fromCharCode(parseInt(source.slice(i + 2, i + 6), 16)));
          i += 6;
        } else {
          chars.push("\\");
          i += 1;
        }
        continue;
      }
      if (cur === 10 || cur === 13) {
        offsets.push(i);
        results.push({
          decoded: chars.join(""),
          offsets,
          rawStart,
          rawEnd: i,
          contentStart,
          contentEnd: i,
        });
        break;
      }
      offsets.push(i);
      chars.push(source[i]);
      i += 1;
    }
  }

  return results;
}

function cloneStyle(s: ActiveRichStyle): ActiveRichStyle {
  return { ...s };
}

function hasAnyActiveStyle(s: ActiveRichStyle): boolean {
  return Boolean(s.fgHex || s.bgHex || s.bold || s.italic || s.underline || s.strike || s.dim);
}

interface OpenStyleEntry {
  kind: "fg" | "bg" | StyleFlagName;
  openTag: string;
  closeTag: string;
  start: number;
  end: number;
}

/**
 * Parse and validate a `f%`-prefixed rich-text literal into highlight tokens and diagnostics.
 */
export function parseRichTextLiteral(
  literal: SourceStringLiteral,
  locale: SupportedLocale,
  declaredActions?: ReadonlySet<string>
): RichTextParseOutput {
  const text = literal.decoded;
  if (!text.startsWith("f%")) {
    return { isRichText: false, tokens: [], issues: [] };
  }

  const tokens: RichTextToken[] = [];
  const issues: RichTextIssue[] = [];

  const srcOffset = (idx: number): number =>
    literal.offsets[Math.max(0, Math.min(idx, literal.offsets.length - 1))];

  // Prefix `f%`
  tokens.push({
    kind: "prefix",
    start: srcOffset(0),
    end: srcOffset(2),
  });

  const style: ActiveRichStyle = {
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    dim: false,
  };
  const openStack: OpenStyleEntry[] = [];

  let i = 2;
  let bodyStartIdx = 2;

  const flushBody = (endIdx: number) => {
    if (endIdx > bodyStartIdx && hasAnyActiveStyle(style)) {
      tokens.push({
        kind: "body",
        start: srcOffset(bodyStartIdx),
        end: srcOffset(endIdx),
        style: cloneStyle(style),
      });
    }
  };

  while (i < text.length) {
    const ch = text[i];

    // Escape sequence: `\<`, `\>`, `\{`, `\}`, `\\`
    if (ch === "\\" && i + 1 < text.length && "{}<>\\".includes(text[i + 1])) {
      flushBody(i);
      tokens.push({
        kind: "escape",
        start: srcOffset(i),
        end: srcOffset(i + 2),
      });
      i += 2;
      bodyStartIdx = i;
      continue;
    }

    // Replacement placeholder: `{...}`
    if (ch === "{") {
      flushBody(i);
      const startIdx = i;
      let j = i + 1;
      let closed = false;
      let broken = false;
      while (j < text.length) {
        if (text[j] === "{") {
          broken = true;
          break;
        }
        if (text[j] === "\\" && j + 1 < text.length && "{}<>\\".includes(text[j + 1])) {
          j += 2;
          continue;
        }
        if (text[j] === "}") {
          closed = true;
          break;
        }
        j += 1;
      }

      if (!closed || broken) {
        issues.push({
          severity: "warning",
          code: "rich-text-unclosed-placeholder",
          message: formatMessage(locale, "richTextUnclosedPlaceholder"),
          start: srcOffset(startIdx),
          end: srcOffset(Math.min(startIdx + 1, text.length)),
        });
        i = startIdx + 1;
        bodyStartIdx = i;
        continue;
      }

      const endIdx = j + 1;
      const content = text.slice(startIdx + 1, j);
      const colonIdx = content.indexOf(":");
      const spanStart = srcOffset(startIdx);
      const spanEnd = srcOffset(endIdx);

      if (colonIdx === -1) {
        issues.push({
          severity: "error",
          code: "rich-text-invalid-placeholder",
          message: formatMessage(locale, "richTextInvalidPlaceholder", { content }),
          start: spanStart,
          end: spanEnd,
        });
      } else {
        const ns = content.slice(0, colonIdx);
        const key = content.slice(colonIdx + 1);
        if (!VALID_PLACEHOLDER_KIND_SET.has(ns)) {
          issues.push({
            severity: "error",
            code: "rich-text-invalid-placeholder",
            message: formatMessage(locale, "richTextInvalidPlaceholder", { content }),
            start: spanStart,
            end: spanEnd,
          });
        } else if (key.trim().length === 0) {
          issues.push({
            severity: "error",
            code: "rich-text-empty-placeholder-key",
            message: formatMessage(locale, "richTextEmptyPlaceholderKey", { kind: ns }),
            start: spanStart,
            end: spanEnd,
          });
        } else {
          tokens.push({ kind: "placeholder", start: spanStart, end: spanEnd });
          if ((ns === "key" || ns === "key_default") && declaredActions && !declaredActions.has(key)) {
            issues.push({
              severity: "warning",
              code: "rich-text-unknown-action",
              message: formatMessage(locale, "richTextUnknownAction", { action: key }),
              start: srcOffset(startIdx + 1 + colonIdx + 1),
              end: srcOffset(j),
            });
          }
        }
      }

      i = endIdx;
      bodyStartIdx = i;
      continue;
    }

    // Style tag: `<...>`
    if (ch === "<") {
      flushBody(i);
      const startIdx = i;
      let j = i + 1;
      let closed = false;
      let broken = false;
      while (j < text.length) {
        if (text[j] === "<") {
          broken = true;
          break;
        }
        if (text[j] === "\\" && j + 1 < text.length && "{}<>\\".includes(text[j + 1])) {
          j += 2;
          continue;
        }
        if (text[j] === ">") {
          closed = true;
          break;
        }
        j += 1;
      }

      if (!closed || broken) {
        issues.push({
          severity: "warning",
          code: "rich-text-unclosed-tag",
          message: formatMessage(locale, "richTextUnclosedTag"),
          start: srcOffset(startIdx),
          end: srcOffset(Math.min(startIdx + 1, text.length)),
        });
        i = startIdx + 1;
        bodyStartIdx = i;
        continue;
      }

      const endIdx = j + 1;
      const rawTag = text.slice(startIdx + 1, j);
      const tag = rawTag.trim();
      const spanStart = srcOffset(startIdx);
      const spanEnd = srcOffset(endIdx);

      const closeFromStack = (kind: OpenStyleEntry["kind"]) => {
        for (let s = openStack.length - 1; s >= 0; s -= 1) {
          if (openStack[s].kind === kind) {
            openStack.splice(s, 1);
          }
        }
      };

      if (tag === "reset") {
        tokens.push({ kind: "tag", start: spanStart, end: spanEnd });
        style.fgHex = undefined;
        style.bgHex = undefined;
        style.bold = false;
        style.italic = false;
        style.underline = false;
        style.strike = false;
        style.dim = false;
        openStack.length = 0;
      } else if (tag === "/fg") {
        tokens.push({ kind: "tag", start: spanStart, end: spanEnd });
        style.fgHex = undefined;
        closeFromStack("fg");
      } else if (tag === "/bg") {
        tokens.push({ kind: "tag", start: spanStart, end: spanEnd });
        style.bgHex = undefined;
        closeFromStack("bg");
      } else if (tag.startsWith("/")) {
        const flag = resolveStyleFlag(tag.slice(1).trim());
        if (!flag) {
          issues.push({
            severity: "error",
            code: "rich-text-unknown-tag",
            message: formatMessage(locale, "richTextUnknownTag", { tag }),
            start: spanStart,
            end: spanEnd,
          });
        } else {
          tokens.push({ kind: "tag", start: spanStart, end: spanEnd });
          if (flag === "bold") style.bold = false;
          if (flag === "italic") style.italic = false;
          if (flag === "underline") style.underline = false;
          if (flag === "strike") style.strike = false;
          if (flag === "dim") style.dim = false;
          closeFromStack(flag);
        }
      } else if (tag.startsWith("fg:") || tag.startsWith("bg:")) {
        const isFg = tag.startsWith("fg:");
        const colorArg = tag.slice(3);
        const parsedColor = parseRichTextColor(colorArg);
        if (!parsedColor.valid) {
          const argOffset = rawTag.indexOf(":") + 1;
          issues.push({
            severity: "error",
            code: "rich-text-invalid-color",
            message: formatMessage(locale, "richTextInvalidColor", { color: colorArg.trim() }),
            start: srcOffset(startIdx + 1 + argOffset),
            end: srcOffset(j),
          });
        } else {
          const colonPos = rawTag.indexOf(":");
          const colorStart = srcOffset(startIdx + 1 + colonPos + 1);
          const colorEnd = srcOffset(j);
          tokens.push({ kind: "tag", start: spanStart, end: colorStart });
          tokens.push({
            kind: "color",
            start: colorStart,
            end: colorEnd,
            colorHex: parsedColor.previewHex,
          });
          tokens.push({ kind: "tag", start: colorEnd, end: spanEnd });

          if (isFg) {
            style.fgHex = parsedColor.previewHex;
            openStack.push({ kind: "fg", openTag: tag, closeTag: "fg", start: spanStart, end: spanEnd });
          } else {
            style.bgHex = parsedColor.previewHex;
            openStack.push({ kind: "bg", openTag: tag, closeTag: "bg", start: spanStart, end: spanEnd });
          }
        }
      } else {
        const flag = resolveStyleFlag(tag);
        if (!flag) {
          issues.push({
            severity: "error",
            code: "rich-text-unknown-tag",
            message: formatMessage(locale, "richTextUnknownTag", { tag }),
            start: spanStart,
            end: spanEnd,
          });
        } else {
          tokens.push({ kind: "tag", start: spanStart, end: spanEnd });
          if (flag === "bold") style.bold = true;
          if (flag === "italic") style.italic = true;
          if (flag === "underline") style.underline = true;
          if (flag === "strike") style.strike = true;
          if (flag === "dim") style.dim = true;
          openStack.push({ kind: flag, openTag: tag, closeTag: tag, start: spanStart, end: spanEnd });
        }
      }

      i = endIdx;
      bodyStartIdx = i;
      continue;
    }

    i += 1;
  }

  flushBody(text.length);

  // Warn for any style tags left unclosed at the end of the rich-text string
  const warnedKinds = new Set<string>();
  for (const entry of openStack) {
    if (warnedKinds.has(entry.kind)) {
      continue;
    }
    warnedKinds.add(entry.kind);
    issues.push({
      severity: "warning",
      code: "rich-text-unclosed-style",
      message: formatMessage(locale, "richTextUnclosedStyle", {
        tag: entry.openTag,
        closeTag: entry.closeTag,
      }),
      start: entry.start,
      end: entry.end,
    });
  }

  return { isRichText: true, tokens, issues };
}

/**
 * Inspect the cursor position inside a `f%` string literal to drive context-aware completion.
 */
export function analyzeRichTextCursor(
  literal: SourceStringLiteral,
  cursorOffset: number
): RichTextCursorContext | undefined {
  if (!literal.decoded.startsWith("f%")) {
    return undefined;
  }
  if (cursorOffset < literal.contentStart || cursorOffset > literal.contentEnd) {
    return undefined;
  }

  // Convert source offset to decoded index
  let decodedIdx = literal.decoded.length;
  for (let k = 0; k < literal.offsets.length; k += 1) {
    if (literal.offsets[k] >= cursorOffset) {
      decodedIdx = k;
      break;
    }
  }
  if (decodedIdx < 2) {
    return undefined;
  }

  const before = literal.decoded.slice(2, decodedIdx);

  // Find last unescaped `<`, `>`, `{`, `}`
  let lastOpenTag = -1;
  let lastOpenBrace = -1;
  const openStack: string[] = [];

  for (let i = 0; i < before.length; i += 1) {
    const ch = before[i];
    if (ch === "\\" && i + 1 < before.length && "{}<>\\".includes(before[i + 1])) {
      i += 1;
      continue;
    }
    if (ch === "<") {
      lastOpenTag = i;
    } else if (ch === ">") {
      if (lastOpenTag !== -1) {
        const tag = before.slice(lastOpenTag + 1, i).trim();
        if (tag === "reset") {
          openStack.length = 0;
        } else if (tag.startsWith("/")) {
          const closed = tag.slice(1).trim();
          const idx = openStack.lastIndexOf(closed);
          if (idx !== -1) {
            openStack.splice(idx, 1);
          }
        } else if (tag.startsWith("fg:")) {
          openStack.push("fg");
        } else if (tag.startsWith("bg:")) {
          openStack.push("bg");
        } else if (resolveStyleFlag(tag)) {
          openStack.push(tag);
        }
      }
      lastOpenTag = -1;
    } else if (ch === "{") {
      lastOpenBrace = i;
    } else if (ch === "}") {
      lastOpenBrace = -1;
    }
  }

  if (lastOpenTag > lastOpenBrace && lastOpenTag !== -1) {
    const partial = before.slice(lastOpenTag + 1);
    if (partial.startsWith("/")) {
      return { kind: "tag-close", openTags: [...openStack].reverse() };
    }
    if (partial.startsWith("fg:")) {
      return { kind: "color", target: "fg" };
    }
    if (partial.startsWith("bg:")) {
      return { kind: "color", target: "bg" };
    }
    return { kind: "tag-open" };
  }

  if (lastOpenBrace > lastOpenTag && lastOpenBrace !== -1) {
    const partial = before.slice(lastOpenBrace + 1);
    if (partial.startsWith("key:")) {
      return { kind: "placeholder-action", namespace: "key" };
    }
    if (partial.startsWith("key_default:")) {
      return { kind: "placeholder-action", namespace: "key_default" };
    }
    if (!partial.includes(":")) {
      return { kind: "placeholder-kind" };
    }
  }

  return undefined;
}
