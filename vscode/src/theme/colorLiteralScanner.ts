/**
 * Pure scanner for TUI GAME color literals (`#RRGGBB` and `rgb(r, g, b)`)
 * inside Lua scripts and JSON rich-text strings.
 */

export type ColorLiteralFormat = "hex-lower" | "hex-upper" | "rgb";

export interface ColorLiteralMatch {
  /** Start offset of the color literal (e.g. `#ff8000` or `rgb(255, 128, 0)`). */
  readonly start: number;
  /** Exclusive end offset of the color literal. */
  readonly end: number;
  /** Red channel in `[0, 255]`. */
  readonly red: number;
  /** Green channel in `[0, 255]`. */
  readonly green: number;
  /** Blue channel in `[0, 255]`. */
  readonly blue: number;
  readonly format: ColorLiteralFormat;
}

const EXACT_HEX_RE = /^#([0-9a-fA-F]{6})$/;
const EXACT_RGB_RE = /^rgb\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\)$/;
const RICH_TEXT_COLOR_TAG_RE = /<(?:fg|bg):(#([0-9a-fA-F]{6})|rgb\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*\))>/g;

function parseHexColor(hex6: string): { red: number; green: number; blue: number; format: ColorLiteralFormat } {
  const red = Number.parseInt(hex6.slice(0, 2), 16);
  const green = Number.parseInt(hex6.slice(2, 4), 16);
  const blue = Number.parseInt(hex6.slice(4, 6), 16);
  const hasUpper = /[A-F]/.test(hex6) && !/[a-f]/.test(hex6);
  return { red, green, blue, format: hasUpper ? "hex-upper" : "hex-lower" };
}

function parseRgbChannels(
  rStr: string,
  gStr: string,
  bStr: string
): { red: number; green: number; blue: number } | undefined {
  const red = Number.parseInt(rStr, 10);
  const green = Number.parseInt(gStr, 10);
  const blue = Number.parseInt(bStr, 10);
  if (red > 255 || green > 255 || blue > 255) {
    return undefined;
  }
  return { red, green, blue };
}

function scanRichTextContent(rawContent: string, baseOffset: number, out: ColorLiteralMatch[]): void {
  if (!rawContent.startsWith("f%")) {
    return;
  }
  RICH_TEXT_COLOR_TAG_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = RICH_TEXT_COLOR_TAG_RE.exec(rawContent)) !== null) {
    const colorText = match[1];
    // `<fg:` or `<bg:` is 4 characters
    const colorStart = baseOffset + match.index + 4;
    const colorEnd = colorStart + colorText.length;

    if (match[2] !== undefined) {
      const parsed = parseHexColor(match[2]);
      out.push({ start: colorStart, end: colorEnd, ...parsed });
    } else if (match[3] !== undefined && match[4] !== undefined && match[5] !== undefined) {
      const rgb = parseRgbChannels(match[3], match[4], match[5]);
      if (rgb) {
        out.push({ start: colorStart, end: colorEnd, ...rgb, format: "rgb" });
      }
    }
  }
}

function scanStandaloneColorContent(
  rawContent: string,
  baseOffset: number,
  out: ColorLiteralMatch[]
): boolean {
  const trimmed = rawContent.trim();
  if (trimmed.length === 0) {
    return false;
  }
  const leadingWs = rawContent.indexOf(trimmed);

  const hexMatch = EXACT_HEX_RE.exec(trimmed);
  if (hexMatch) {
    const parsed = parseHexColor(hexMatch[1]);
    out.push({
      start: baseOffset + leadingWs,
      end: baseOffset + leadingWs + trimmed.length,
      ...parsed,
    });
    return true;
  }

  const rgbMatch = EXACT_RGB_RE.exec(trimmed);
  if (rgbMatch) {
    const rgb = parseRgbChannels(rgbMatch[1], rgbMatch[2], rgbMatch[3]);
    if (rgb) {
      out.push({
        start: baseOffset + leadingWs,
        end: baseOffset + leadingWs + trimmed.length,
        ...rgb,
        format: "rgb",
      });
      return true;
    }
  }

  return false;
}

function matchLongBracketOpen(source: string, index: number): number {
  if (source.charCodeAt(index) !== 91 /* [ */) {
    return -1;
  }
  let pos = index + 1;
  let eq = 0;
  while (pos < source.length && source.charCodeAt(pos) === 61 /* = */) {
    eq += 1;
    pos += 1;
  }
  return pos < source.length && source.charCodeAt(pos) === 91 /* [ */ ? eq : -1;
}

/**
 * Scan all TUI GAME color literals in a Lua document:
 * 1. Standalone color strings (`"#ff8000"`, `'rgb(255, 128, 0)'`, `[[#112233]]`)
 * 2. Rich-text `<fg:...>` / `<bg:...>` color tags inside `f%` strings.
 */
export function scanLuaColorLiterals(source: string): ColorLiteralMatch[] {
  const matches: ColorLiteralMatch[] = [];
  const len = source.length;
  let i = 0;

  while (i < len) {
    const ch = source.charCodeAt(i);

    // Skip comments
    if (ch === 45 && i + 1 < len && source.charCodeAt(i + 1) === 45) {
      const longEq = matchLongBracketOpen(source, i + 2);
      if (longEq >= 0) {
        const closeSeq = `]${"=".repeat(longEq)}]`;
        const closeIdx = source.indexOf(closeSeq, i + 4 + longEq);
        i = closeIdx >= 0 ? closeIdx + closeSeq.length : len;
      } else {
        const nl = source.indexOf("\n", i + 2);
        i = nl >= 0 ? nl + 1 : len;
      }
      continue;
    }

    // Short string `"..."` or `'...'`
    if (ch === 34 || ch === 39) {
      const quote = ch;
      const contentStart = i + 1;
      i += 1;
      let closed = false;
      while (i < len) {
        const c = source.charCodeAt(i);
        if (c === 92 /* \ */) {
          i += i + 1 < len ? 2 : 1;
          continue;
        }
        if (c === quote) {
          closed = true;
          const raw = source.slice(contentStart, i);
          if (!scanStandaloneColorContent(raw, contentStart, matches)) {
            scanRichTextContent(raw, contentStart, matches);
          }
          i += 1;
          break;
        }
        if (c === 10 || c === 13) {
          break;
        }
        i += 1;
      }
      if (!closed) {
        // Ignore unclosed string
      }
      continue;
    }

    // Long string `[[...]]` or `[=[...]=]`
    if (ch === 91 /* [ */) {
      const eq = matchLongBracketOpen(source, i);
      if (eq >= 0) {
        const contentStart = i + eq + 2;
        const closeSeq = `]${"=".repeat(eq)}]`;
        const closeIdx = source.indexOf(closeSeq, contentStart);
        if (closeIdx >= 0) {
          const raw = source.slice(contentStart, closeIdx);
          if (!scanStandaloneColorContent(raw, contentStart, matches)) {
            scanRichTextContent(raw, contentStart, matches);
          }
          i = closeIdx + closeSeq.length;
        } else {
          i = len;
        }
        continue;
      }
    }

    i += 1;
  }

  return matches;
}

/**
 * Scan TUI GAME rich-text `<fg:...>` / `<bg:...>` color literals inside JSON string values.
 */
export function scanJsonColorLiterals(source: string): ColorLiteralMatch[] {
  const matches: ColorLiteralMatch[] = [];
  const len = source.length;
  let i = 0;

  while (i < len) {
    const ch = source.charCodeAt(i);
    if (ch !== 34 /* " */) {
      i += 1;
      continue;
    }
    const contentStart = i + 1;
    i += 1;
    while (i < len) {
      const c = source.charCodeAt(i);
      if (c === 92 /* \ */) {
        i += i + 1 < len ? 2 : 1;
        continue;
      }
      if (c === 34) {
        const raw = source.slice(contentStart, i);
        scanRichTextContent(raw, contentStart, matches);
        i += 1;
        break;
      }
      if (c === 10 || c === 13) {
        break;
      }
      i += 1;
    }
  }

  return matches;
}

function toHex2(value: number): string {
  const clamped = Math.max(0, Math.min(255, Math.round(value)));
  return clamped.toString(16).padStart(2, "0");
}

/** Format an RGB color (0..255 channels) as `#rrggbb`, `#RRGGBB`, or `rgb(r, g, b)`. */
export function formatColorLiteral(
  red: number,
  green: number,
  blue: number,
  format: ColorLiteralFormat
): string {
  const r = Math.max(0, Math.min(255, Math.round(red)));
  const g = Math.max(0, Math.min(255, Math.round(green)));
  const b = Math.max(0, Math.min(255, Math.round(blue)));
  if (format === "rgb") {
    return `rgb(${r}, ${g}, ${b})`;
  }
  const hex = `#${toHex2(r)}${toHex2(g)}${toHex2(b)}`;
  return format === "hex-upper" ? hex.toUpperCase() : hex;
}
