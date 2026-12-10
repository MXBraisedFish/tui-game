import { LuaPathApiRule, getLuaPathApiRule } from "./luaPathSpec";

export type LuaStringQuoteStyle = "double" | "single" | "long";

/** A static string literal passed to a path-taking TUI GAME Lua API call. */
export interface LuaPathReference {
  readonly rule: LuaPathApiRule;
  /** Decoded string value (with Lua escapes resolved for quoted strings). */
  readonly value: string;
  /** Start offset of the whole string literal token (including quotes / brackets). */
  readonly literalStart: number;
  /** Exclusive end offset of the whole string literal token. */
  readonly literalEnd: number;
  /** Start offset of the string inner content (excluding opening quote / bracket). */
  readonly contentStart: number;
  /** Exclusive end offset of the string inner content (excluding closing quote / bracket). */
  readonly contentEnd: number;
  readonly quoteStyle: LuaStringQuoteStyle;
}

/** Cursor context when editing inside a path string literal of a TUI GAME API call. */
export interface LuaPathCompletionContext {
  readonly rule: LuaPathApiRule;
  /** Text between the opening quote/bracket and the cursor. */
  readonly prefix: string;
  /** Start offset of the string inner content (replacement start). */
  readonly contentStart: number;
  /** Exclusive end offset of the string inner content (replacement end). */
  readonly contentEnd: number;
  readonly quoteStyle: LuaStringQuoteStyle;
}

interface LuaScanToken {
  readonly kind: "ident" | "string" | "punct" | "other";
  readonly text: string;
  readonly value?: string;
  readonly start: number;
  readonly end: number;
  readonly contentStart?: number;
  readonly contentEnd?: number;
  readonly quoteStyle?: LuaStringQuoteStyle;
  readonly unclosed?: boolean;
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

/** Decode a Lua short string body (`"..."` or `'...'`) following Lua 5.4 escape rules. */
export function decodeLuaShortString(rawBody: string): string {
  let out = "";
  let i = 0;
  while (i < rawBody.length) {
    const ch = rawBody[i];
    if (ch !== "\\" || i + 1 >= rawBody.length) {
      out += ch;
      i += 1;
      continue;
    }
    const next = rawBody[i + 1];
    switch (next) {
      case "a":
        out += "\x07";
        i += 2;
        break;
      case "b":
        out += "\b";
        i += 2;
        break;
      case "f":
        out += "\f";
        i += 2;
        break;
      case "n":
        out += "\n";
        i += 2;
        break;
      case "r":
        out += "\r";
        i += 2;
        break;
      case "t":
        out += "\t";
        i += 2;
        break;
      case "v":
        out += "\v";
        i += 2;
        break;
      case "\\":
        out += "\\";
        i += 2;
        break;
      case "\"":
        out += "\"";
        i += 2;
        break;
      case "'":
        out += "'";
        i += 2;
        break;
      case "\n":
        out += "\n";
        i += 2;
        break;
      case "\r":
        if (rawBody[i + 2] === "\n") {
          out += "\n";
          i += 3;
        } else {
          out += "\n";
          i += 2;
        }
        break;
      case "z": {
        i += 2;
        while (i < rawBody.length && /\s/.test(rawBody[i])) {
          i += 1;
        }
        break;
      }
      case "x": {
        const hex = rawBody.slice(i + 2, i + 4);
        if (/^[0-9a-fA-F]{2}$/.test(hex)) {
          out += String.fromCharCode(Number.parseInt(hex, 16));
          i += 4;
        } else {
          out += rawBody.slice(i, i + 2);
          i += 2;
        }
        break;
      }
      case "u": {
        const match = /^\{([0-9a-fA-F]+)\}/.exec(rawBody.slice(i + 2));
        if (match) {
          const cp = Number.parseInt(match[1], 16);
          if (cp >= 0 && cp <= 0x10ffff) {
            out += String.fromCodePoint(cp);
            i += 2 + match[0].length;
            break;
          }
        }
        out += rawBody.slice(i, i + 2);
        i += 2;
        break;
      }
      default: {
        if (next >= "0" && next <= "9") {
          let digits = next;
          let j = i + 2;
          while (j < rawBody.length && digits.length < 3 && rawBody[j] >= "0" && rawBody[j] <= "9") {
            digits += rawBody[j];
            j += 1;
          }
          const code = Number.parseInt(digits, 10);
          if (code <= 255) {
            out += String.fromCharCode(code);
          } else {
            out += rawBody.slice(i, j);
          }
          i = j;
        } else {
          out += next;
          i += 2;
        }
        break;
      }
    }
  }
  return out;
}

function tokenizeLuaForPaths(source: string): LuaScanToken[] {
  const tokens: LuaScanToken[] = [];
  const len = source.length;
  let i = 0;

  while (i < len) {
    const ch = source.charCodeAt(i);

    // Whitespace
    if (ch === 32 || ch === 9 || ch === 13 || ch === 10) {
      i += 1;
      continue;
    }

    // Comments: `--` or `--[=[...]=]`
    if (ch === 45 /* - */ && i + 1 < len && source.charCodeAt(i + 1) === 45) {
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

    // Long string: `[[...]]` / `[=[...]=]`
    if (ch === 91 /* [ */) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        const start = i;
        const contentStart = i + eqCount + 2;
        const closing = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closing, contentStart);
        if (closeIdx >= 0) {
          let rawBody = source.slice(contentStart, closeIdx);
          if (rawBody.startsWith("\r\n")) {
            rawBody = rawBody.slice(2);
          } else if (rawBody.startsWith("\n")) {
            rawBody = rawBody.slice(1);
          }
          const end = closeIdx + closing.length;
          tokens.push({
            kind: "string",
            text: source.slice(start, end),
            value: rawBody,
            start,
            end,
            contentStart,
            contentEnd: closeIdx,
            quoteStyle: "long",
          });
          i = end;
        } else {
          const rawBody = source.slice(contentStart);
          tokens.push({
            kind: "string",
            text: source.slice(start),
            value: rawBody,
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

    // Quoted string: `"..."` or `'...'`
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      const quote = ch;
      const start = i;
      const contentStart = i + 1;
      i += 1;
      let closed = false;
      while (i < len) {
        const cur = source.charCodeAt(i);
        if (cur === 92 /* \ */) {
          i += 2;
          continue;
        }
        if (cur === quote) {
          closed = true;
          break;
        }
        if (cur === 10 /* \n */ || cur === 13 /* \r */) {
          break;
        }
        i += 1;
      }
      const contentEnd = i;
      const end = closed ? i + 1 : i;
      if (closed) {
        i += 1;
      }
      const rawBody = source.slice(contentStart, contentEnd);
      tokens.push({
        kind: "string",
        text: source.slice(start, end),
        value: decodeLuaShortString(rawBody),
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
      tokens.push({
        kind: "ident",
        text: source.slice(start, i),
        start,
        end: i,
      });
      continue;
    }

    // Two-char punctuation (`..`, `==`, `~=`, `<=`, `>=`, `::`, `//`, `<<`, `>>`)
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

/**
 * Resolve a dotted callee chain ending at `endIdx` (e.g. `loader.require` or `widget.link.create`),
 * returning the callee string only when not preceded by `.` / `:` / `function` / `local`.
 */
function extractDottedCalleeEndingAt(tokens: readonly LuaScanToken[], endIdx: number): string | undefined {
  if (endIdx < 0 || tokens[endIdx].kind !== "ident") {
    return undefined;
  }
  const parts: string[] = [tokens[endIdx].text];
  let idx = endIdx;
  while (idx >= 2 && tokens[idx - 1].kind === "punct" && tokens[idx - 1].text === "." && tokens[idx - 2].kind === "ident") {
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

interface ParsedArgSlice {
  readonly startTok: number;
  /** Exclusive end token index. */
  readonly endTok: number;
}

/** Split the argument list inside `(...)` starting at `openParenIdx` into top-level argument slices. */
function parseCallArguments(
  tokens: readonly LuaScanToken[],
  openParenIdx: number
): { args: ParsedArgSlice[]; closeParenIdx: number } {
  const args: ParsedArgSlice[] = [];
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  let argStart = openParenIdx + 1;
  let closeParenIdx = tokens.length;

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
          closeParenIdx = i;
          return { args, closeParenIdx };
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

  // Unclosed call (e.g. while user is typing): still capture the active trailing argument.
  if (argStart < tokens.length) {
    args.push({ startTok: argStart, endTok: tokens.length });
  }
  return { args, closeParenIdx };
}

/**
 * Locate a static string literal assigned to `targetKey` at top-level inside a table literal
 * `{ ... }` spanning `[slice.startTok, slice.endTok)`.
 */
function findStaticStringOptionInTable(
  tokens: readonly LuaScanToken[],
  slice: ParsedArgSlice,
  targetKey: string,
  allowUnclosed: boolean
): LuaScanToken | undefined {
  if (slice.startTok >= slice.endTok) {
    return undefined;
  }
  const openBrace = tokens[slice.startTok];
  if (openBrace.kind !== "punct" || openBrace.text !== "{") {
    return undefined;
  }
  // Collect top-level entries inside `{ ... }`
  const entries: ParsedArgSlice[] = [];
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  let entryStart = slice.startTok + 1;

  for (let i = slice.startTok + 1; i < slice.endTok; i += 1) {
    const tok = tokens[i];
    if (tok.kind === "punct") {
      if (tok.text === "{") {
        braceDepth += 1;
      } else if (tok.text === "}") {
        if (braceDepth === 0 && parenDepth === 0 && bracketDepth === 0) {
          if (i > entryStart) {
            entries.push({ startTok: entryStart, endTok: i });
          }
          break;
        }
        braceDepth = Math.max(0, braceDepth - 1);
      } else if (tok.text === "(") {
        parenDepth += 1;
      } else if (tok.text === ")") {
        parenDepth = Math.max(0, parenDepth - 1);
      } else if (tok.text === "[") {
        bracketDepth += 1;
      } else if (tok.text === "]") {
        bracketDepth = Math.max(0, bracketDepth - 1);
      } else if (
        (tok.text === "," || tok.text === ";") &&
        braceDepth === 0 &&
        parenDepth === 0 &&
        bracketDepth === 0
      ) {
        if (i > entryStart) {
          entries.push({ startTok: entryStart, endTok: i });
        }
        entryStart = i + 1;
      }
    }
  }
  if (entryStart < slice.endTok && braceDepth === 0) {
    const lastEntryEnd =
      tokens[slice.endTok - 1].kind === "punct" && tokens[slice.endTok - 1].text === "}"
        ? slice.endTok - 1
        : slice.endTok;
    if (lastEntryEnd > entryStart) {
      entries.push({ startTok: entryStart, endTok: lastEntryEnd });
    }
  }

  for (const entry of entries) {
    const count = entry.endTok - entry.startTok;
    // Form 1: `link = "..."`
    if (
      count === 3 &&
      tokens[entry.startTok].kind === "ident" &&
      tokens[entry.startTok].text === targetKey &&
      tokens[entry.startTok + 1].kind === "punct" &&
      tokens[entry.startTok + 1].text === "=" &&
      tokens[entry.startTok + 2].kind === "string"
    ) {
      const strTok = tokens[entry.startTok + 2];
      if (allowUnclosed || !strTok.unclosed) {
        return strTok;
      }
    }
    // Form 2: `["link"] = "..."`
    if (
      count === 5 &&
      tokens[entry.startTok].kind === "punct" &&
      tokens[entry.startTok].text === "[" &&
      tokens[entry.startTok + 1].kind === "string" &&
      tokens[entry.startTok + 1].value === targetKey &&
      tokens[entry.startTok + 2].kind === "punct" &&
      tokens[entry.startTok + 2].text === "]" &&
      tokens[entry.startTok + 3].kind === "punct" &&
      tokens[entry.startTok + 3].text === "=" &&
      tokens[entry.startTok + 4].kind === "string"
    ) {
      const strTok = tokens[entry.startTok + 4];
      if (allowUnclosed || !strTok.unclosed) {
        return strTok;
      }
    }
  }
  return undefined;
}

function tokenToPathReference(rule: LuaPathApiRule, tok: LuaScanToken): LuaPathReference {
  return {
    rule,
    value: tok.value ?? "",
    literalStart: tok.start,
    literalEnd: tok.end,
    contentStart: tok.contentStart ?? tok.start,
    contentEnd: tok.contentEnd ?? tok.end,
    quoteStyle: tok.quoteStyle ?? "double",
  };
}

function scanPathTokens(source: string, allowUnclosed: boolean): LuaPathReference[] {
  const tokens = tokenizeLuaForPaths(source);
  const refs: LuaPathReference[] = [];

  for (let i = 0; i < tokens.length; i += 1) {
    const tok = tokens[i];

    // Standard parenthesized call: `callee(...)`
    if (tok.kind === "punct" && tok.text === "(" && i > 0) {
      const callee = extractDottedCalleeEndingAt(tokens, i - 1);
      if (!callee) {
        continue;
      }
      const rule = getLuaPathApiRule(callee);
      if (!rule) {
        continue;
      }
      const { args } = parseCallArguments(tokens, i);
      if (rule.argIndex !== undefined) {
        const slice = args[rule.argIndex];
        if (slice && slice.endTok - slice.startTok === 1) {
          const argTok = tokens[slice.startTok];
          if (argTok.kind === "string" && (allowUnclosed || !argTok.unclosed)) {
            refs.push(tokenToPathReference(rule, argTok));
          }
        }
      } else if (rule.optionTableArgIndex !== undefined && rule.optionKey !== undefined) {
        const slice = args[rule.optionTableArgIndex];
        if (slice) {
          const strTok = findStaticStringOptionInTable(tokens, slice, rule.optionKey, allowUnclosed);
          if (strTok) {
            refs.push(tokenToPathReference(rule, strTok));
          }
        }
      }
      continue;
    }

    // Lua single-string-literal call syntax: `loader.require "helper"` or `loader.require [[helper]]`
    if (tok.kind === "string" && i > 0 && (allowUnclosed || !tok.unclosed)) {
      const callee = extractDottedCalleeEndingAt(tokens, i - 1);
      if (!callee) {
        continue;
      }
      const rule = getLuaPathApiRule(callee);
      if (rule && rule.argIndex === 0) {
        refs.push(tokenToPathReference(rule, tok));
      }
    }
  }

  return refs;
}

/**
 * Scan Lua source code for all closed static string literals passed to path-taking TUI GAME APIs.
 */
export function scanLuaPathReferences(source: string): LuaPathReference[] {
  return scanPathTokens(source, false);
}

/**
 * Detect whether the cursor at `offset` is currently inside a path string literal of a
 * path-taking TUI GAME API call (for path auto-completion).
 */
export function findPathCompletionContextAtOffset(
  source: string,
  offset: number
): LuaPathCompletionContext | undefined {
  const refs = scanPathTokens(source, true);
  for (const ref of refs) {
    if (offset >= ref.contentStart && offset <= ref.contentEnd) {
      const rawPrefix = source.slice(ref.contentStart, offset);
      const prefix = ref.quoteStyle === "long" ? rawPrefix : decodeLuaShortString(rawPrefix);
      return {
        rule: ref.rule,
        prefix,
        contentStart: ref.contentStart,
        contentEnd: ref.contentEnd,
        quoteStyle: ref.quoteStyle,
      };
    }
  }
  return undefined;
}
