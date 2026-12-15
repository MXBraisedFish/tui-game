/** Kind of specialized syntax string passed to a TUI GAME Lua API. */
export type PatternStringKind = "binary" | "regex" | "lua-pattern" | "format";

/** Semantic highlight bucket for a span inside a binary/regex/pattern/format string literal. */
export type PatternHighlightCategory =
  | "specifier"
  | "escape"
  | "charClass"
  | "group"
  | "quantifier"
  | "anchor"
  | "invalid";

export interface PatternHighlightSpan {
  readonly category: PatternHighlightCategory;
  /** Absolute character offset in the Lua document. */
  readonly start: number;
  /** Exclusive character offset in the Lua document. */
  readonly end: number;
  readonly kind: PatternStringKind;
}

export interface LuaPatternApiRule {
  readonly callee: string;
  /** 0-based positional argument index of the pattern/format string. */
  readonly argIndex: number;
  readonly kind: PatternStringKind;
  /** When true, skip highlighting if the trailing options table sets `plain = true`. */
  readonly skipIfPlainOption?: boolean;
  /** Index of the options table when `skipIfPlainOption` is true. */
  readonly optionTableArgIndex?: number;
}

/**
 * Declarative registry of TUI GAME Lua APIs that accept binary pack format strings,
 * regular expressions, Lua patterns, or `string.format` templates.
 */
export const LUA_PATTERN_API_RULES: readonly LuaPatternApiRule[] = Object.freeze([
  // Binary pack/unpack APIs (`serialization.md`)
  { callee: "serialization.binary_pack", argIndex: 0, kind: "binary" },
  { callee: "serialization.binary_unpack", argIndex: 0, kind: "binary" },
  { callee: "serialization.binary_packsize", argIndex: 0, kind: "binary" },
  // Format string API (`string.md`)
  { callee: "string.format", argIndex: 0, kind: "format" },
  // Lua pattern matching APIs (`string.md`)
  {
    callee: "string.find",
    argIndex: 1,
    kind: "lua-pattern",
    skipIfPlainOption: true,
    optionTableArgIndex: 2,
  },
  { callee: "string.match", argIndex: 1, kind: "lua-pattern" },
  { callee: "string.gmatch", argIndex: 1, kind: "lua-pattern" },
  { callee: "string.gsub", argIndex: 1, kind: "lua-pattern" },
  // Regular expression APIs (`string.md`)
  { callee: "string.regex_find", argIndex: 1, kind: "regex" },
  { callee: "string.regex_match", argIndex: 1, kind: "regex" },
  { callee: "string.regex_gmatch", argIndex: 1, kind: "regex" },
  { callee: "string.regex_gsub", argIndex: 1, kind: "regex" },
  { callee: "string.regex_test", argIndex: 1, kind: "regex" },
  { callee: "string.regex_split", argIndex: 1, kind: "regex" },
]);

const PATTERN_RULES_BY_CALLEE = new Map<string, LuaPatternApiRule>();
for (const rule of LUA_PATTERN_API_RULES) {
  PATTERN_RULES_BY_CALLEE.set(rule.callee, rule);
}

interface ScanToken {
  readonly kind: "ident" | "string" | "punct" | "other";
  readonly text: string;
  readonly start: number;
  readonly end: number;
  readonly contentStart?: number;
  readonly contentEnd?: number;
  readonly quoteStyle?: "double" | "single" | "long";
  readonly unclosed?: boolean;
}

interface DecodedMappedString {
  readonly text: string;
  readonly srcStart: readonly number[];
  readonly srcEnd: readonly number[];
}

function isIdentStart(ch: number): boolean {
  return (ch >= 65 && ch <= 90) || (ch >= 97 && ch <= 122) || ch === 95;
}

function isIdentPart(ch: number): boolean {
  return isIdentStart(ch) || (ch >= 48 && ch <= 57);
}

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

function decodeLuaStringWithOffsets(
  source: string,
  contentStart: number,
  contentEnd: number,
  quoteStyle: "double" | "single" | "long"
): DecodedMappedString {
  const chars: string[] = [];
  const srcStart: number[] = [];
  const srcEnd: number[] = [];

  if (quoteStyle === "long") {
    let i = contentStart;
    if (source.startsWith("\r\n", i)) {
      i += 2;
    } else if (source.startsWith("\n", i)) {
      i += 1;
    }
    while (i < contentEnd) {
      chars.push(source[i]);
      srcStart.push(i);
      srcEnd.push(i + 1);
      i += 1;
    }
    return { text: chars.join(""), srcStart, srcEnd };
  }

  let i = contentStart;
  while (i < contentEnd) {
    const ch = source[i];
    if (ch !== "\\" || i + 1 >= contentEnd) {
      chars.push(ch);
      srcStart.push(i);
      srcEnd.push(i + 1);
      i += 1;
      continue;
    }

    const escStart = i;
    const next = source[i + 1];
    let decoded: string | undefined;
    let escEnd = i + 2;

    switch (next) {
      case "a":
        decoded = "\x07";
        break;
      case "b":
        decoded = "\b";
        break;
      case "f":
        decoded = "\f";
        break;
      case "n":
        decoded = "\n";
        break;
      case "r":
        decoded = "\r";
        break;
      case "t":
        decoded = "\t";
        break;
      case "v":
        decoded = "\v";
        break;
      case "\\":
        decoded = "\\";
        break;
      case "\"":
        decoded = "\"";
        break;
      case "'":
        decoded = "'";
        break;
      case "\n":
        decoded = "\n";
        break;
      case "\r":
        decoded = "\n";
        if (i + 2 < contentEnd && source[i + 2] === "\n") {
          escEnd = i + 3;
        }
        break;
      case "z": {
        escEnd = i + 2;
        while (escEnd < contentEnd && /\s/.test(source[escEnd])) {
          escEnd += 1;
        }
        i = escEnd;
        continue;
      }
      case "x": {
        const hex = source.slice(i + 2, i + 4);
        if (i + 4 <= contentEnd && /^[0-9a-fA-F]{2}$/.test(hex)) {
          decoded = String.fromCharCode(Number.parseInt(hex, 16));
          escEnd = i + 4;
        } else {
          decoded = next;
        }
        break;
      }
      case "u": {
        const m = /^\{([0-9a-fA-F]+)\}/.exec(source.slice(i + 2, contentEnd));
        if (m) {
          const cp = Number.parseInt(m[1], 16);
          if (cp >= 0 && cp <= 0x10ffff) {
            decoded = String.fromCodePoint(cp);
            escEnd = i + 2 + m[0].length;
            break;
          }
        }
        decoded = next;
        break;
      }
      default: {
        if (next >= "0" && next <= "9") {
          let digits = next;
          let j = i + 2;
          while (j < contentEnd && digits.length < 3 && source[j] >= "0" && source[j] <= "9") {
            digits += source[j];
            j += 1;
          }
          const code = Number.parseInt(digits, 10);
          if (code <= 255) {
            decoded = String.fromCharCode(code);
            escEnd = j;
          } else {
            decoded = next;
          }
        } else {
          decoded = next;
        }
        break;
      }
    }

    if (decoded !== undefined) {
      for (const unit of decoded) {
        chars.push(unit);
        srcStart.push(escStart);
        srcEnd.push(escEnd);
      }
    }
    i = escEnd;
  }

  return { text: chars.join(""), srcStart, srcEnd };
}

function tokenizeLuaForPatterns(source: string): ScanToken[] {
  const tokens: ScanToken[] = [];
  const len = source.length;
  let i = 0;

  while (i < len) {
    const ch = source.charCodeAt(i);
    if (ch === 32 || ch === 9 || ch === 13 || ch === 10) {
      i += 1;
      continue;
    }

    // Comments
    if (ch === 45 && i + 1 < len && source.charCodeAt(i + 1) === 45) {
      i += 2;
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        i += eqCount + 2;
        const closing = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closing, i);
        i = closeIdx >= 0 ? closeIdx + closing.length : len;
      } else {
        while (i < len && source.charCodeAt(i) !== 10) {
          i += 1;
        }
      }
      continue;
    }

    // Long strings
    if (ch === 91) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        const start = i;
        const contentStart = i + eqCount + 2;
        const closing = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closing, contentStart);
        if (closeIdx >= 0) {
          const end = closeIdx + closing.length;
          tokens.push({
            kind: "string",
            text: source.slice(start, end),
            start,
            end,
            contentStart,
            contentEnd: closeIdx,
            quoteStyle: "long",
          });
          i = end;
        } else {
          tokens.push({
            kind: "string",
            text: source.slice(start),
            start,
            end: len,
            contentStart,
            contentEnd: len,
            quoteStyle: "long",
            unclosed: true,
          });
          i = len;
        }
        continue;
      }
    }

    // Quoted strings
    if (ch === 34 || ch === 39) {
      const quote = ch;
      const start = i;
      const contentStart = i + 1;
      i += 1;
      let closed = false;
      while (i < len) {
        const cur = source.charCodeAt(i);
        if (cur === 92) {
          i += 2;
          continue;
        }
        if (cur === quote) {
          closed = true;
          break;
        }
        if (cur === 10 || cur === 13) {
          break;
        }
        i += 1;
      }
      const contentEnd = i;
      const end = closed ? i + 1 : i;
      if (closed) {
        i += 1;
      }
      tokens.push({
        kind: "string",
        text: source.slice(start, end),
        start,
        end,
        contentStart,
        contentEnd,
        quoteStyle: quote === 34 ? "double" : "single",
        unclosed: !closed,
      });
      continue;
    }

    // Identifiers
    if (isIdentStart(ch)) {
      const start = i;
      i += 1;
      while (i < len && isIdentPart(source.charCodeAt(i))) {
        i += 1;
      }
      tokens.push({ kind: "ident", text: source.slice(start, i), start, end: i });
      continue;
    }

    const two = source.slice(i, i + 2);
    if (
      two === ".." ||
      two === "==" ||
      two === "~=" ||
      two === "<=" ||
      two === ">=" ||
      two === "::" ||
      two === "//" ||
      two === "<<" ||
      two === ">>"
    ) {
      tokens.push({ kind: "other", text: two, start: i, end: i + 2 });
      i += 2;
      continue;
    }

    const one = source[i];
    if (
      one === "." ||
      one === ":" ||
      one === "(" ||
      one === ")" ||
      one === "{" ||
      one === "}" ||
      one === "[" ||
      one === "]" ||
      one === "," ||
      one === "=" ||
      one === ";"
    ) {
      tokens.push({ kind: "punct", text: one, start: i, end: i + 1 });
    } else {
      tokens.push({ kind: "other", text: one, start: i, end: i + 1 });
    }
    i += 1;
  }

  return tokens;
}

function extractDottedCalleeEndingAt(tokens: readonly ScanToken[], endIdx: number): string | undefined {
  if (endIdx < 0 || tokens[endIdx].kind !== "ident") {
    return undefined;
  }
  const parts: string[] = [tokens[endIdx].text];
  let idx = endIdx;
  while (
    idx >= 2 &&
    tokens[idx - 1].kind === "punct" &&
    tokens[idx - 1].text === "." &&
    tokens[idx - 2].kind === "ident"
  ) {
    parts.push(tokens[idx - 2].text);
    idx -= 2;
  }
  if (parts.length < 2) {
    return undefined;
  }
  const before = idx > 0 ? tokens[idx - 1] : undefined;
  if (
    before &&
    ((before.kind === "punct" && (before.text === "." || before.text === ":")) ||
      (before.kind === "ident" && (before.text === "function" || before.text === "local")))
  ) {
    return undefined;
  }
  parts.reverse();
  return parts.join(".");
}

interface ArgSlice {
  readonly startTok: number;
  readonly endTok: number;
}

function parseCallArguments(tokens: readonly ScanToken[], openParenIdx: number): ArgSlice[] {
  const args: ArgSlice[] = [];
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  let argStart = openParenIdx + 1;

  for (let i = openParenIdx + 1; i < tokens.length; i += 1) {
    const tok = tokens[i];
    if (tok.kind === "punct") {
      if (tok.text === "(") {
        parenDepth += 1;
      } else if (tok.text === ")") {
        if (parenDepth === 0 && braceDepth === 0 && bracketDepth === 0) {
          if (i > argStart || args.length > 0) {
            args.push({ startTok: argStart, endTok: i });
          }
          return args;
        }
        parenDepth = Math.max(0, parenDepth - 1);
      } else if (tok.text === "{") {
        braceDepth += 1;
      } else if (tok.text === "}") {
        braceDepth = Math.max(0, braceDepth - 1);
      } else if (tok.text === "[") {
        bracketDepth += 1;
      } else if (tok.text === "]") {
        bracketDepth = Math.max(0, bracketDepth - 1);
      } else if (tok.text === "," && parenDepth === 0 && braceDepth === 0 && bracketDepth === 0) {
        args.push({ startTok: argStart, endTok: i });
        argStart = i + 1;
      }
    }
  }
  return args;
}

function optionsTableHasPlainTrue(tokens: readonly ScanToken[], slice: ArgSlice | undefined): boolean {
  if (!slice || slice.startTok >= slice.endTok) {
    return false;
  }
  if (tokens[slice.startTok].kind !== "punct" || tokens[slice.startTok].text !== "{") {
    return false;
  }
  let braceDepth = 0;
  for (let i = slice.startTok + 1; i < slice.endTok; i += 1) {
    const tok = tokens[i];
    if (tok.kind === "punct") {
      if (tok.text === "{") braceDepth += 1;
      else if (tok.text === "}") {
        if (braceDepth === 0) break;
        braceDepth -= 1;
      }
      continue;
    }
    if (
      braceDepth === 0 &&
      tok.kind === "ident" &&
      tok.text === "plain" &&
      i + 2 < slice.endTok &&
      tokens[i + 1].kind === "punct" &&
      tokens[i + 1].text === "=" &&
      tokens[i + 2].kind === "ident" &&
      tokens[i + 2].text === "true"
    ) {
      return true;
    }
  }
  return false;
}

function pushMappedSpan(
  out: PatternHighlightSpan[],
  mapped: DecodedMappedString,
  kind: PatternStringKind,
  category: PatternHighlightCategory,
  dStart: number,
  dEnd: number
): void {
  if (dStart < 0 || dEnd <= dStart || dEnd > mapped.text.length) {
    return;
  }
  out.push({
    kind,
    category,
    start: mapped.srcStart[dStart],
    end: mapped.srcEnd[dEnd - 1],
  });
}

/** Highlight Lua 5.4 `string.format` placeholders (`%[flags][width][.prec]<spec>` and `%%`). */
function highlightFormatString(
  mapped: DecodedMappedString,
  out: PatternHighlightSpan[]
): void {
  const s = mapped.text;
  let i = 0;
  while (i < s.length) {
    if (s[i] !== "%") {
      i += 1;
      continue;
    }
    if (i + 1 < s.length && s[i + 1] === "%") {
      pushMappedSpan(out, mapped, "format", "escape", i, i + 2);
      i += 2;
      continue;
    }
    const start = i;
    i += 1;
    // Flags: `-`, `+`, ` `, `#`, `0`
    while (i < s.length && "-+ #0".includes(s[i])) {
      i += 1;
    }
    // Width digits
    while (i < s.length && s[i] >= "0" && s[i] <= "9") {
      i += 1;
    }
    // Optional `.precision`
    if (i < s.length && s[i] === ".") {
      i += 1;
      while (i < s.length && s[i] >= "0" && s[i] <= "9") {
        i += 1;
      }
    }
    const specIdx = i;
    if (specIdx < s.length && "diuoxXfFeEgGaAcsqp".includes(s[specIdx])) {
      // Color `%` + flags/width/precision as quantifier, conversion letter as specifier
      pushMappedSpan(out, mapped, "format", "quantifier", start, specIdx);
      pushMappedSpan(out, mapped, "format", "specifier", specIdx, specIdx + 1);
      i = specIdx + 1;
    } else {
      const badEnd = specIdx < s.length ? specIdx + 1 : specIdx;
      pushMappedSpan(out, mapped, "format", "invalid", start, badEnd);
      i = badEnd;
    }
  }
}

/** Highlight Lua 5.4 `string.pack` / `serialization.binary_*` format strings. */
function highlightBinaryFormatString(
  mapped: DecodedMappedString,
  out: PatternHighlightSpan[]
): void {
  const s = mapped.text;
  const fixedSpecifiers = "bBhHlLjJTfdnz";
  const sizedSpecifiers = "iIcs";
  let i = 0;

  while (i < s.length) {
    const ch = s[i];
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\n") {
      i += 1;
      continue;
    }
    // Endianness & native alignment markers
    if (ch === "<" || ch === ">" || ch === "=") {
      pushMappedSpan(out, mapped, "binary", "anchor", i, i + 1);
      i += 1;
      continue;
    }
    if (ch === "!") {
      pushMappedSpan(out, mapped, "binary", "anchor", i, i + 1);
      i += 1;
      const numStart = i;
      while (i < s.length && s[i] >= "0" && s[i] <= "9") {
        i += 1;
      }
      if (i > numStart) {
        pushMappedSpan(out, mapped, "binary", "quantifier", numStart, i);
      }
      continue;
    }
    // Single-byte padding `x` or alignment padding `Xop`
    if (ch === "x") {
      pushMappedSpan(out, mapped, "binary", "escape", i, i + 1);
      i += 1;
      continue;
    }
    if (ch === "X") {
      pushMappedSpan(out, mapped, "binary", "escape", i, i + 1);
      i += 1;
      if (i < s.length) {
        const nextCh = s[i];
        if (fixedSpecifiers.includes(nextCh)) {
          pushMappedSpan(out, mapped, "binary", "specifier", i, i + 1);
          i += 1;
        } else if (nextCh === "i" || nextCh === "I" || nextCh === "s") {
          pushMappedSpan(out, mapped, "binary", "specifier", i, i + 1);
          i += 1;
          const numStart = i;
          while (i < s.length && s[i] >= "0" && s[i] <= "9") {
            i += 1;
          }
          if (i > numStart) {
            pushMappedSpan(out, mapped, "binary", "quantifier", numStart, i);
          }
        } else {
          pushMappedSpan(out, mapped, "binary", "invalid", i, i + 1);
          i += 1;
        }
      } else {
        pushMappedSpan(out, mapped, "binary", "invalid", i - 1, i);
      }
      continue;
    }
    // Fixed-size type specifiers
    if (fixedSpecifiers.includes(ch)) {
      pushMappedSpan(out, mapped, "binary", "specifier", i, i + 1);
      i += 1;
      continue;
    }
    // Sized specifiers: `i[n]`, `I[n]`, `s[n]`, `cn` (`c` requires a size)
    if (sizedSpecifiers.includes(ch)) {
      const specIdx = i;
      i += 1;
      const numStart = i;
      while (i < s.length && s[i] >= "0" && s[i] <= "9") {
        i += 1;
      }
      if (ch === "c" && i === numStart) {
        pushMappedSpan(out, mapped, "binary", "invalid", specIdx, specIdx + 1);
      } else {
        pushMappedSpan(out, mapped, "binary", "specifier", specIdx, specIdx + 1);
        if (i > numStart) {
          pushMappedSpan(out, mapped, "binary", "quantifier", numStart, i);
        }
      }
      continue;
    }
    // Unrecognized character in binary format string
    pushMappedSpan(out, mapped, "binary", "invalid", i, i + 1);
    i += 1;
  }
}

/** Highlight Lua 5.4 pattern syntax (`%a`, `%d`, `%bxy`, `%f[...]`, `[...]`, `(`, `)`, `*+-?`, `^$`). */
function highlightLuaPatternString(
  mapped: DecodedMappedString,
  out: PatternHighlightSpan[]
): void {
  const s = mapped.text;
  let i = 0;

  while (i < s.length) {
    const ch = s[i];
    // Escape / character class `%...`
    if (ch === "%") {
      if (i + 1 >= s.length) {
        pushMappedSpan(out, mapped, "lua-pattern", "invalid", i, i + 1);
        i += 1;
        continue;
      }
      const next = s[i + 1];
      if (next === "b" && i + 3 < s.length) {
        pushMappedSpan(out, mapped, "lua-pattern", "escape", i, i + 4);
        i += 4;
        continue;
      }
      if (next === "f" && i + 2 < s.length && s[i + 2] === "[") {
        pushMappedSpan(out, mapped, "lua-pattern", "escape", i, i + 2);
        i += 2;
        continue;
      }
      pushMappedSpan(out, mapped, "lua-pattern", "escape", i, i + 2);
      i += 2;
      continue;
    }
    // Character set `[...]` or `[^...]`
    if (ch === "[") {
      const start = i;
      i += 1;
      if (i < s.length && s[i] === "^") {
        i += 1;
      }
      if (i < s.length && s[i] === "]") {
        i += 1;
      }
      while (i < s.length && s[i] !== "]") {
        if (s[i] === "%" && i + 1 < s.length) {
          i += 2;
        } else {
          i += 1;
        }
      }
      if (i < s.length && s[i] === "]") {
        i += 1;
        pushMappedSpan(out, mapped, "lua-pattern", "charClass", start, i);
      } else {
        pushMappedSpan(out, mapped, "lua-pattern", "invalid", start, i);
      }
      continue;
    }
    // Capture groups
    if (ch === "(" || ch === ")") {
      pushMappedSpan(out, mapped, "lua-pattern", "group", i, i + 1);
      i += 1;
      continue;
    }
    // Anchors & wildcard
    if ((ch === "^" && i === 0) || (ch === "$" && i === s.length - 1) || ch === ".") {
      pushMappedSpan(out, mapped, "lua-pattern", "anchor", i, i + 1);
      i += 1;
      continue;
    }
    // Quantifiers
    if (ch === "*" || ch === "+" || ch === "-" || ch === "?") {
      pushMappedSpan(out, mapped, "lua-pattern", "quantifier", i, i + 1);
      i += 1;
      continue;
    }
    i += 1;
  }
}

/** Highlight standard Rust/PCRE regular expressions used by `string.regex_*`. */
function highlightRegexString(
  mapped: DecodedMappedString,
  out: PatternHighlightSpan[]
): void {
  const s = mapped.text;
  let i = 0;

  while (i < s.length) {
    const ch = s[i];
    // Escape / character class `\...`
    if (ch === "\\") {
      if (i + 1 >= s.length) {
        pushMappedSpan(out, mapped, "regex", "invalid", i, i + 1);
        i += 1;
        continue;
      }
      const next = s[i + 1];
      let end = i + 2;
      if ((next === "p" || next === "P") && i + 2 < s.length && s[i + 2] === "{") {
        const close = s.indexOf("}", i + 3);
        if (close >= 0) {
          end = close + 1;
        }
      } else if (next === "x") {
        if (i + 2 < s.length && s[i + 2] === "{") {
          const close = s.indexOf("}", i + 3);
          if (close >= 0) end = close + 1;
        } else if (i + 4 <= s.length && /^[0-9a-fA-F]{2}$/.test(s.slice(i + 2, i + 4))) {
          end = i + 4;
        }
      } else if (next === "u" && i + 2 < s.length && s[i + 2] === "{") {
        const close = s.indexOf("}", i + 3);
        if (close >= 0) end = close + 1;
      }
      pushMappedSpan(out, mapped, "regex", "escape", i, end);
      i = end;
      continue;
    }
    // Character class `[...]`
    if (ch === "[") {
      const start = i;
      i += 1;
      if (i < s.length && s[i] === "^") {
        i += 1;
      }
      if (i < s.length && s[i] === "]") {
        i += 1;
      }
      while (i < s.length && s[i] !== "]") {
        if (s[i] === "\\" && i + 1 < s.length) {
          i += 2;
        } else if (s[i] === "[" && i + 1 < s.length && s[i + 1] === ":") {
          // POSIX character class inside `[...]`, e.g. `[[:alpha:]]`
          const posixEnd = s.indexOf(":]", i + 2);
          i = posixEnd >= 0 ? posixEnd + 2 : i + 1;
        } else {
          i += 1;
        }
      }
      if (i < s.length && s[i] === "]") {
        i += 1;
        pushMappedSpan(out, mapped, "regex", "charClass", start, i);
      } else {
        pushMappedSpan(out, mapped, "regex", "invalid", start, i);
      }
      continue;
    }
    // Groups `(...)`, `(?:...)`, `(?P<name>...)`, `(?<name>...)`, `(?imsxU)`
    if (ch === "(") {
      let end = i + 1;
      if (i + 1 < s.length && s[i + 1] === "?") {
        const namedMatch = /^\(\?P?<[^>]+>/.exec(s.slice(i));
        if (namedMatch) {
          end = i + namedMatch[0].length;
        } else {
          const flagGroup = /^\(\?[imsxU-]+:/.exec(s.slice(i));
          const inlineFlag = /^\(\?[imsxU-]+\)/.exec(s.slice(i));
          if (flagGroup) {
            end = i + flagGroup[0].length;
          } else if (inlineFlag) {
            end = i + inlineFlag[0].length;
          } else if (i + 2 < s.length && ":!=<".includes(s[i + 2])) {
            end = i + 3;
          } else {
            end = i + 2;
          }
        }
      }
      pushMappedSpan(out, mapped, "regex", "group", i, end);
      i = end;
      continue;
    }
    if (ch === ")") {
      pushMappedSpan(out, mapped, "regex", "group", i, i + 1);
      i += 1;
      continue;
    }
    // Anchors, alternation, wildcard
    if (ch === "^" || ch === "$" || ch === "|" || ch === ".") {
      pushMappedSpan(out, mapped, "regex", "anchor", i, i + 1);
      i += 1;
      continue;
    }
    // Quantifiers: `*`, `+`, `?` (with optional lazy `?`) and `{m}`, `{m,}`, `{m,n}`
    if (ch === "*" || ch === "+" || ch === "?") {
      const end = i + 1 < s.length && s[i + 1] === "?" ? i + 2 : i + 1;
      pushMappedSpan(out, mapped, "regex", "quantifier", i, end);
      i = end;
      continue;
    }
    if (ch === "{") {
      const qMatch = /^\{\d+(?:,\d*)?\}\??/.exec(s.slice(i));
      if (qMatch) {
        pushMappedSpan(out, mapped, "regex", "quantifier", i, i + qMatch[0].length);
        i += qMatch[0].length;
        continue;
      }
    }
    i += 1;
  }
}

/**
 * Scan a Lua source file for static string literals passed to binary pack, regex,
 * Lua pattern, and format string APIs and return syntax highlight spans.
 */
export function scanLuaPatternHighlights(source: string): PatternHighlightSpan[] {
  const tokens = tokenizeLuaForPatterns(source);
  const spans: PatternHighlightSpan[] = [];

  const highlightToken = (tok: ScanToken, kind: PatternStringKind): void => {
    if (tok.unclosed || tok.contentStart === undefined || tok.contentEnd === undefined) {
      return;
    }
    const mapped = decodeLuaStringWithOffsets(
      source,
      tok.contentStart,
      tok.contentEnd,
      tok.quoteStyle ?? "double"
    );
    if (mapped.text.length === 0) {
      return;
    }
    switch (kind) {
      case "binary":
        highlightBinaryFormatString(mapped, spans);
        break;
      case "format":
        highlightFormatString(mapped, spans);
        break;
      case "lua-pattern":
        highlightLuaPatternString(mapped, spans);
        break;
      case "regex":
        highlightRegexString(mapped, spans);
        break;
    }
  };

  for (let i = 0; i < tokens.length; i += 1) {
    const tok = tokens[i];

    if (tok.kind === "punct" && tok.text === "(" && i > 0) {
      const callee = extractDottedCalleeEndingAt(tokens, i - 1);
      if (!callee) continue;
      const rule = PATTERN_RULES_BY_CALLEE.get(callee);
      if (!rule) continue;
      const args = parseCallArguments(tokens, i);
      if (
        rule.skipIfPlainOption &&
        rule.optionTableArgIndex !== undefined &&
        optionsTableHasPlainTrue(tokens, args[rule.optionTableArgIndex])
      ) {
        continue;
      }
      const targetArg = args[rule.argIndex];
      if (targetArg && targetArg.endTok - targetArg.startTok === 1) {
        const argTok = tokens[targetArg.startTok];
        if (argTok.kind === "string") {
          highlightToken(argTok, rule.kind);
        }
      }
      continue;
    }

    // Single-string call shorthand (e.g. `serialization.binary_packsize "<I4 I4"`)
    if (tok.kind === "string" && i > 0) {
      const callee = extractDottedCalleeEndingAt(tokens, i - 1);
      if (!callee) continue;
      const rule = PATTERN_RULES_BY_CALLEE.get(callee);
      if (rule && rule.argIndex === 0) {
        highlightToken(tok, rule.kind);
      }
    }
  }

  return spans;
}
