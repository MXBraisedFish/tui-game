/** Parsed context of the innermost Lua function call surrounding the cursor. */
export interface LuaCallContext {
  /** Dotted callee expression before `(`, e.g. `"widget.hitbox.create"` or `"tonumber"`. */
  callee: string;
  /** 0-based positional argument index at the cursor. */
  argIndex: number;
  /** True when the cursor is directly inside the `{ ... }` table literal of the current argument. */
  insideOptionsTable: boolean;
  /** When `insideOptionsTable` is true: whether the cursor is entering a key or a value after `=`. */
  tablePhase: "key" | "value" | undefined;
  /** When `tablePhase === "value"`: the option key name preceding `=`. */
  currentKey: string | undefined;
  /** Option keys already present in the current options table literal. */
  usedKeys: Set<string>;
}

const LUA_KEYWORDS = new Set([
  "and",
  "break",
  "do",
  "else",
  "elseif",
  "end",
  "false",
  "for",
  "function",
  "goto",
  "if",
  "in",
  "local",
  "nil",
  "not",
  "or",
  "repeat",
  "return",
  "then",
  "true",
  "until",
  "while",
]);

export function formatLuaTableKey(key: string): string {
  if (LUA_KEYWORDS.has(key) || !/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) {
    return `["${key}"]`;
  }
  return key;
}

interface ScanToken {
  kind: "ident" | "string" | "punct" | "other";
  text: string;
  start: number;
  end: number;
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

function tokenizePrefix(source: string): { tokens: ScanToken[]; insideStringOrComment: boolean } {
  const tokens: ScanToken[] = [];
  let i = 0;
  const len = source.length;

  const skipLongBracket = (eqCount: number): boolean => {
    i += eqCount + 2;
    const closing = `]${"=".repeat(eqCount)}]`;
    const closeIdx = source.indexOf(closing, i);
    if (closeIdx === -1) {
      i = len;
      return false;
    }
    i = closeIdx + closing.length;
    return true;
  };

  while (i < len) {
    const ch = source.charCodeAt(i);
    if (ch === 32 || ch === 9 || ch === 10 || ch === 13) {
      i += 1;
      continue;
    }

    // Comments
    if (ch === 45 /* - */ && i + 1 < len && source.charCodeAt(i + 1) === 45) {
      i += 2;
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        if (!skipLongBracket(eqCount)) {
          return { tokens, insideStringOrComment: true };
        }
      } else {
        const nl = source.indexOf("\n", i);
        if (nl === -1) {
          return { tokens, insideStringOrComment: true };
        }
        i = nl + 1;
      }
      continue;
    }

    // Long string
    if (ch === 91 /* [ */) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        const start = i;
        if (!skipLongBracket(eqCount)) {
          return { tokens, insideStringOrComment: true };
        }
        tokens.push({ kind: "string", text: source.slice(start, i), start, end: i });
        continue;
      }
    }

    // Quoted string
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      const start = i;
      const quote = ch;
      i += 1;
      let closed = false;
      while (i < len) {
        const cur = source.charCodeAt(i);
        if (cur === 92 /* \ */) {
          i += 2;
          continue;
        }
        if (cur === quote) {
          i += 1;
          closed = true;
          break;
        }
        if (cur === 10) {
          break;
        }
        i += 1;
      }
      if (!closed) {
        return { tokens, insideStringOrComment: true };
      }
      tokens.push({ kind: "string", text: source.slice(start, i), start, end: i });
      continue;
    }

    // Identifier
    if (isIdentStart(ch)) {
      const start = i;
      i += 1;
      while (i < len && isIdentPart(source.charCodeAt(i))) {
        i += 1;
      }
      tokens.push({ kind: "ident", text: source.slice(start, i), start, end: i });
      continue;
    }

    // Punctuation
    const c = source[i];
    if ("()[]{}.,;=:".includes(c)) {
      tokens.push({ kind: "punct", text: c, start: i, end: i + 1 });
      i += 1;
      continue;
    }

    // Other token (numbers/operators)
    const start = i;
    i += 1;
    tokens.push({ kind: "other", text: c, start, end: i });
  }

  return { tokens, insideStringOrComment: false };
}

function unquoteLuaString(raw: string): string | undefined {
  if (raw.length < 2) {
    return undefined;
  }
  const first = raw[0];
  const last = raw[raw.length - 1];
  if ((first === '"' && last === '"') || (first === "'" && last === "'")) {
    return raw.slice(1, -1);
  }
  return undefined;
}

/** Extract dotted callee name immediately before token index `openParenIdx`. */
function extractCallee(tokens: readonly ScanToken[], openParenIdx: number): string | undefined {
  let idx = openParenIdx - 1;
  if (idx < 0 || tokens[idx].kind !== "ident") {
    return undefined;
  }
  // Reject `function foo(` declarations
  if (idx - 1 >= 0 && tokens[idx - 1].kind === "ident" && tokens[idx - 1].text === "function") {
    return undefined;
  }

  const parts: string[] = [tokens[idx].text];
  idx -= 1;
  while (idx >= 1 && tokens[idx].kind === "punct" && tokens[idx].text === ".") {
    const prev = tokens[idx - 1];
    if (prev.kind !== "ident") {
      break;
    }
    parts.unshift(prev.text);
    idx -= 2;
  }
  // Reject `function lib.foo(` declarations
  if (idx >= 0 && tokens[idx].kind === "ident" && tokens[idx].text === "function") {
    return undefined;
  }
  return parts.join(".");
}

interface BraceFrame {
  kind: "(" | "{" | "[";
  tokenIndex: number;
  commaCount: number;
}

/**
 * Inspect the tokens inside an open `{ ... }` table literal starting after `openBraceIdx`
 * to find already-used top-level keys and whether the cursor is in key or value position.
 */
function analyzeOptionsTable(
  tokens: readonly ScanToken[],
  openBraceIdx: number
): { tablePhase: "key" | "value"; currentKey: string | undefined; usedKeys: Set<string> } {
  const usedKeys = new Set<string>();

  // Split tokens after `{` into top-level entry slices separated by `,` or `;`
  const entries: ScanToken[][] = [[]];
  let depth = 0;
  for (let i = openBraceIdx + 1; i < tokens.length; i += 1) {
    const t = tokens[i];
    if (t.kind === "punct" && (t.text === "(" || t.text === "{" || t.text === "[")) {
      depth += 1;
      entries[entries.length - 1].push(t);
    } else if (t.kind === "punct" && (t.text === ")" || t.text === "}" || t.text === "]")) {
      depth = Math.max(0, depth - 1);
      entries[entries.length - 1].push(t);
    } else if (depth === 0 && t.kind === "punct" && (t.text === "," || t.text === ";")) {
      entries.push([]);
    } else {
      entries[entries.length - 1].push(t);
    }
  }

  const parseEntryKey = (entry: readonly ScanToken[]): { key: string; eqIdx: number } | undefined => {
    // Pattern 1: `ident = ...`
    if (
      entry.length >= 2 &&
      entry[0].kind === "ident" &&
      entry[1].kind === "punct" &&
      entry[1].text === "="
    ) {
      return { key: entry[0].text, eqIdx: 1 };
    }
    // Pattern 2: `["key"] = ...`
    if (
      entry.length >= 4 &&
      entry[0].kind === "punct" &&
      entry[0].text === "[" &&
      entry[1].kind === "string" &&
      entry[2].kind === "punct" &&
      entry[2].text === "]" &&
      entry[3].kind === "punct" &&
      entry[3].text === "="
    ) {
      const unquoted = unquoteLuaString(entry[1].text);
      if (unquoted) {
        return { key: unquoted, eqIdx: 3 };
      }
    }
    return undefined;
  };

  for (let idx = 0; idx < entries.length - 1; idx += 1) {
    const parsed = parseEntryKey(entries[idx]);
    if (parsed) {
      usedKeys.add(parsed.key);
    }
  }

  const currentEntry = entries[entries.length - 1];
  const currentParsed = parseEntryKey(currentEntry);
  if (currentParsed) {
    return {
      tablePhase: "value",
      currentKey: currentParsed.key,
      usedKeys,
    };
  }

  return {
    tablePhase: "key",
    currentKey: undefined,
    usedKeys,
  };
}

/**
 * Analyze Lua source text preceding the cursor to determine the active function call
 * and options-table editing context.
 */
export function analyzeLuaCallContext(prefixText: string): LuaCallContext | undefined {
  const { tokens, insideStringOrComment } = tokenizePrefix(prefixText);
  if (insideStringOrComment) {
    return undefined;
  }

  const stack: BraceFrame[] = [];
  for (let i = 0; i < tokens.length; i += 1) {
    const t = tokens[i];
    if (t.kind !== "punct") {
      continue;
    }
    if (t.text === "(" || t.text === "{" || t.text === "[") {
      stack.push({ kind: t.text, tokenIndex: i, commaCount: 0 });
    } else if (t.text === ")" || t.text === "}" || t.text === "]") {
      const expected = t.text === ")" ? "(" : t.text === "}" ? "{" : "[";
      while (stack.length > 0) {
        const popped = stack.pop()!;
        if (popped.kind === expected) {
          break;
        }
      }
    } else if (t.text === "," && stack.length > 0) {
      stack[stack.length - 1].commaCount += 1;
    }
  }

  if (stack.length === 0) {
    return undefined;
  }

  // Case 1: Cursor is directly inside `{ ... }` whose immediate parent frame is `callee(...)`
  const top = stack[stack.length - 1];
  if (top.kind === "{" && stack.length >= 2 && stack[stack.length - 2].kind === "(") {
    const callFrame = stack[stack.length - 2];
    const callee = extractCallee(tokens, callFrame.tokenIndex);
    if (!callee) {
      return undefined;
    }
    const tableInfo = analyzeOptionsTable(tokens, top.tokenIndex);
    return {
      callee,
      argIndex: callFrame.commaCount,
      insideOptionsTable: true,
      tablePhase: tableInfo.tablePhase,
      currentKey: tableInfo.currentKey,
      usedKeys: tableInfo.usedKeys,
    };
  }

  // Case 2: Cursor is directly inside `callee(...)` (not inside a nested table/brackets)
  if (top.kind === "(") {
    const callee = extractCallee(tokens, top.tokenIndex);
    if (!callee) {
      return undefined;
    }
    return {
      callee,
      argIndex: top.commaCount,
      insideOptionsTable: false,
      tablePhase: undefined,
      currentKey: undefined,
      usedKeys: new Set<string>(),
    };
  }

  return undefined;
}
