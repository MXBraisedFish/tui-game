/** Token type indices matching `SEMANTIC_TOKEN_TYPES`. */
export const SEMANTIC_TOKEN_TYPES = [
  "namespace",
  "function",
  "enumMember",
  "variable",
] as const;

/** Token modifier bits matching `SEMANTIC_TOKEN_MODIFIERS`. */
export const SEMANTIC_TOKEN_MODIFIERS = [
  "defaultLibrary",
  "declaration",
  "readonly",
  "deprecated",
] as const;

export const TOKEN_TYPE_NAMESPACE = 0;
export const TOKEN_TYPE_FUNCTION = 1;
export const TOKEN_TYPE_ENUM_MEMBER = 2;
export const TOKEN_TYPE_VARIABLE = 3;

export const MOD_DEFAULT_LIBRARY = 1 << 0;
export const MOD_DECLARATION = 1 << 1;
export const MOD_READONLY = 1 << 2;
export const MOD_DEPRECATED = 1 << 3;

export interface SemanticTokenItem {
  line: number;
  startChar: number;
  length: number;
  tokenType: number;
  tokenModifiers: number;
}

/** TUI GAME registered top-level Lua libraries. */
export const TUI_GAME_LIBRARIES = new Set<string>([
  "align",
  "animation",
  "base",
  "char",
  "color",
  "date",
  "debug",
  "draw",
  "effect",
  "encoding",
  "events",
  "file",
  "frame",
  "game",
  "i18n",
  "image",
  "ime",
  "keyboard",
  "loader",
  "math",
  "measurement",
  "mouse",
  "random",
  "serialization",
  "slice",
  "string",
  "table",
  "timer",
  "utf8",
  "widget",
]);

/** TUI GAME registered `widget.*` sub-libraries. */
export const TUI_GAME_WIDGET_SUBLIBS = new Set<string>([
  "hitbox",
  "input",
  "link",
  "markdown",
  "progressbar",
  "scrollbox",
  "table",
]);

/** TUI GAME lifecycle callback names. */
export const TUI_GAME_LIFECYCLE_CALLBACKS = new Set<string>([
  "Init",
  "HandleEvent",
  "Update",
  "UpdateFrame",
  "Render",
  "SaveGame",
  "SaveBest",
]);

/**
 * Native Lua globals removed or redirected in TUI GAME.
 *
 * Emitting a semantic token overrides VS Code's built-in Lua TextMate grammar
 * (`support.function.lua` / `constant.language.lua`) inside TUI GAME projects.
 */
export const REMOVED_NATIVE_GLOBALS = new Set<string>([
  "assert",
  "bit32",
  "collectgarbage",
  "coroutine",
  "dofile",
  "error",
  "getfenv",
  "io",
  "load",
  "loadfile",
  "loadstring",
  "module",
  "os",
  "package",
  "pcall",
  "print",
  "require",
  "setfenv",
  "unpack",
  "xpcall",
  "_ENV",
  "_G",
  "_VERSION",
]);

/**
 * Native Lua library members removed or renamed in TUI GAME's redirected stdlibs.
 */
export const REMOVED_NATIVE_MEMBERS: Readonly<Record<string, ReadonlySet<string>>> = {
  math: new Set([
    "pi",
    "huge",
    "maxinteger",
    "mininteger",
    "random",
    "randomseed",
    "cosh",
    "sinh",
    "tanh",
    "log10",
  ]),
  string: new Set([
    "byte",
    "char",
    "dump",
    "len",
    "pack",
    "packsize",
    "unpack",
  ]),
  table: new Set(["maxn"]),
  debug: new Set([
    "debug",
    "getfenv",
    "setfenv",
    "gethook",
    "sethook",
    "getinfo",
    "getlocal",
    "setlocal",
    "getmetatable",
    "setmetatable",
    "getregistry",
    "getupvalue",
    "setupvalue",
    "getuservalue",
    "setuservalue",
    "setcstacklimit",
    "traceback",
    "upvalueid",
    "upvaluejoin",
  ]),
  utf8: new Set(["char", "charpattern", "codes", "codepoint", "offset"]),
};

interface RawToken {
  kind: "ident" | "punct";
  text: string;
  line: number;
  startChar: number;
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

function scanLuaTokens(source: string): RawToken[] {
  const tokens: RawToken[] = [];
  let i = 0;
  let line = 0;
  let col = 0;
  const len = source.length;

  const advance = () => {
    const ch = source.charCodeAt(i);
    i += 1;
    if (ch === 10 /* \n */) {
      line += 1;
      col = 0;
    } else {
      col += 1;
    }
  };

  const skipLongBracket = (eqCount: number) => {
    // Skip opening `[==[`
    for (let k = 0; k < eqCount + 2 && i < len; k += 1) {
      advance();
    }
    const closing = `]${"=".repeat(eqCount)}]`;
    while (i < len) {
      if (source.startsWith(closing, i)) {
        for (let k = 0; k < closing.length; k += 1) {
          advance();
        }
        return;
      }
      advance();
    }
  };

  while (i < len) {
    const ch = source.charCodeAt(i);

    // Whitespace
    if (ch === 32 || ch === 9 || ch === 13 || ch === 10) {
      advance();
      continue;
    }

    // Comments: `--` or `--[=[...]=]`
    if (ch === 45 /* - */ && i + 1 < len && source.charCodeAt(i + 1) === 45) {
      advance();
      advance();
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        skipLongBracket(eqCount);
      } else {
        while (i < len && source.charCodeAt(i) !== 10) {
          advance();
        }
      }
      continue;
    }

    // Long strings: `[[...]]` / `[=[...]=]`
    if (ch === 91 /* [ */) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        skipLongBracket(eqCount);
        continue;
      }
    }

    // Quoted strings: `'...'` or `"..."`
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      const quote = ch;
      advance();
      while (i < len) {
        const cur = source.charCodeAt(i);
        if (cur === 92 /* \ */) {
          advance();
          if (i < len) {
            advance();
          }
          continue;
        }
        if (cur === quote || cur === 10) {
          advance();
          break;
        }
        advance();
      }
      continue;
    }

    // Identifiers
    if (isIdentStart(ch)) {
      const startLine = line;
      const startCol = col;
      const startIdx = i;
      advance();
      while (i < len && isIdentPart(source.charCodeAt(i))) {
        advance();
      }
      tokens.push({
        kind: "ident",
        text: source.slice(startIdx, i),
        line: startLine,
        startChar: startCol,
      });
      continue;
    }

    // Punctuation relevant to member chains and syntax context
    const charStr = source[i];
    if (
      charStr === "." ||
      charStr === ":" ||
      charStr === "(" ||
      charStr === ")" ||
      charStr === "=" ||
      charStr === "," ||
      charStr === "{" ||
      charStr === "}"
    ) {
      tokens.push({
        kind: "punct",
        text: charStr,
        line,
        startChar: col,
      });
    }
    advance();
  }

  return tokens;
}

function isConstantName(name: string): boolean {
  return /^[A-Z][A-Z0-9_]+$/.test(name) || name === "E";
}

/**
 * Produce semantic tokens for TUI GAME Lua code so redirected native APIs,
 * TUI GAME libraries, constants, and lifecycle callbacks highlight accurately.
 */
export function tokenizeTuiGameLua(source: string): SemanticTokenItem[] {
  const raw = scanLuaTokens(source);
  const items: SemanticTokenItem[] = [];

  for (let idx = 0; idx < raw.length; idx += 1) {
    const tok = raw[idx];
    if (tok.kind !== "ident") {
      continue;
    }

    const prev = idx > 0 ? raw[idx - 1] : undefined;
    const prev2 = idx > 1 ? raw[idx - 2] : undefined;
    const prev3 = idx > 2 ? raw[idx - 3] : undefined;
    const prev4 = idx > 3 ? raw[idx - 4] : undefined;
    const next = idx + 1 < raw.length ? raw[idx + 1] : undefined;

    // 1. Lifecycle callback declaration: `function Init(...)` (not `local function` or `a.Init`)
    if (
      prev?.kind === "ident" &&
      prev.text === "function" &&
      prev2?.text !== "local" &&
      TUI_GAME_LIFECYCLE_CALLBACKS.has(tok.text)
    ) {
      items.push({
        line: tok.line,
        startChar: tok.startChar,
        length: tok.text.length,
        tokenType: TOKEN_TYPE_FUNCTION,
        tokenModifiers: MOD_DECLARATION | MOD_DEFAULT_LIBRARY,
      });
      continue;
    }

    // 2. Member access after `.`: e.g. `color.RED`, `widget.table.create`, `math.pi`
    if (prev?.kind === "punct" && prev.text === "." && prev2?.kind === "ident") {
      // Three-segment chain: `widget.<sublib>.<member>`
      if (
        prev3?.kind === "punct" &&
        prev3.text === "." &&
        prev4?.kind === "ident" &&
        prev4.text === "widget" &&
        TUI_GAME_WIDGET_SUBLIBS.has(prev2.text)
      ) {
        if (isConstantName(tok.text)) {
          items.push({
            line: tok.line,
            startChar: tok.startChar,
            length: tok.text.length,
            tokenType: TOKEN_TYPE_ENUM_MEMBER,
            tokenModifiers: MOD_READONLY | MOD_DEFAULT_LIBRARY,
          });
        }
        continue;
      }

      // Two-segment chain: `widget.<sublib>`
      if (prev2.text === "widget" && TUI_GAME_WIDGET_SUBLIBS.has(tok.text)) {
        items.push({
          line: tok.line,
          startChar: tok.startChar,
          length: tok.text.length,
          tokenType: TOKEN_TYPE_NAMESPACE,
          tokenModifiers: MOD_DEFAULT_LIBRARY,
        });
        continue;
      }

      // Removed native stdlib member: e.g. `math.pi`, `math.random`, `string.len`, `debug.traceback`
      const removedMembers = REMOVED_NATIVE_MEMBERS[prev2.text];
      if (removedMembers?.has(tok.text)) {
        items.push({
          line: tok.line,
          startChar: tok.startChar,
          length: tok.text.length,
          tokenType: TOKEN_TYPE_VARIABLE,
          tokenModifiers: MOD_DEPRECATED,
        });
        continue;
      }

      // Uppercase constant on a TUI GAME library: e.g. `color.WHITE`, `math.PI`, `align.CENTER`
      if (TUI_GAME_LIBRARIES.has(prev2.text) && isConstantName(tok.text)) {
        items.push({
          line: tok.line,
          startChar: tok.startChar,
          length: tok.text.length,
          tokenType: TOKEN_TYPE_ENUM_MEMBER,
          tokenModifiers: MOD_READONLY | MOD_DEFAULT_LIBRARY,
        });
        continue;
      }

      continue;
    }

    // Skip method names after `:` and local/table-key declarations
    if (prev?.kind === "punct" && prev.text === ":") {
      continue;
    }
    if (prev?.kind === "ident" && (prev.text === "local" || prev.text === "function")) {
      continue;
    }
    // Skip table field keys like `{ print = 1 }` or `{ color = "red" }`
    if (
      next?.kind === "punct" &&
      next.text === "=" &&
      (prev?.kind === "punct" && (prev.text === "{" || prev.text === ","))
    ) {
      continue;
    }

    // 3. Removed/redirected native Lua globals (`print`, `require`, `io`, `os`, etc.)
    if (REMOVED_NATIVE_GLOBALS.has(tok.text)) {
      items.push({
        line: tok.line,
        startChar: tok.startChar,
        length: tok.text.length,
        tokenType: TOKEN_TYPE_VARIABLE,
        tokenModifiers: MOD_DEPRECATED,
      });
      continue;
    }

    // 4. TUI GAME top-level libraries when used as namespace (`draw.text`, `color.RED`, `widget.table`)
    if (
      TUI_GAME_LIBRARIES.has(tok.text) &&
      next?.kind === "punct" &&
      next.text === "."
    ) {
      items.push({
        line: tok.line,
        startChar: tok.startChar,
        length: tok.text.length,
        tokenType: TOKEN_TYPE_NAMESPACE,
        tokenModifiers: MOD_DEFAULT_LIBRARY,
      });
    }
  }

  return items;
}
