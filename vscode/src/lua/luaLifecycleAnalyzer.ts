import { TuiGamePackageType } from "../core/projectDetector";
import { SupportedLocale, formatMessage } from "../i18n";
import { decodeLuaShortString } from "../paths/luaPathScanner";
import {
  ACTIVE_CALLBACK_REQUIRED_APIS,
  DRAW_SUBMISSION_APIS,
  EFFECT_SHADER_FORBIDDEN_APIS,
  GAME_ONLY_LIFECYCLE_APIS,
  LIFECYCLE_CALLBACK_SPECS,
  LifecycleCallbackName,
  PHASE_FORBIDDEN_APIS,
  PHASE_TRACKED_APIS,
  isLifecycleCallbackName,
} from "./luaLifecycleSpec";

export type LuaLifecycleIssueSeverity = "error" | "warning";

export interface LuaLifecycleQuickFix {
  readonly kind: "replace-params";
  readonly callbackName: LifecycleCallbackName;
  /** Exact replacement text for the parenthesized parameter list, e.g. `(dt, alpha)`. */
  readonly replacement: string;
  readonly rangeStart: number;
  readonly rangeEnd: number;
}

export interface LuaLifecycleIssue {
  readonly severity: LuaLifecycleIssueSeverity;
  readonly code: string;
  readonly message: string;
  readonly start: number;
  readonly end: number;
  readonly quickFix?: LuaLifecycleQuickFix;
}

export interface AnalyzeLuaLifecycleOptions {
  /** Whether this file is the configured package entry script (enables signature & return checks). */
  readonly isEntryScript: boolean;
  /** Package type from `package.json` (`"game"`, `"screensaver"`, or `undefined`). */
  readonly packageType: TuiGamePackageType | undefined;
  readonly locale: SupportedLocale;
}

interface LuaToken {
  readonly kind: "ident" | "string" | "number" | "punct";
  readonly text: string;
  readonly stringValue?: string;
  readonly start: number;
  readonly end: number;
}

interface TokenSlice {
  readonly startIdx: number;
  /** Exclusive end token index. */
  readonly endIdx: number;
}

interface ReturnStatementInfo {
  readonly start: number;
  readonly end: number;
  readonly exprs: readonly TokenSlice[];
}

interface ApiCallRecord {
  readonly api: string;
  readonly start: number;
  readonly end: number;
}

interface FunctionFrame {
  readonly kind: "lifecycle" | "helper" | "anonymous";
  readonly lifecycleName?: LifecycleCallbackName;
  readonly helperName?: string;
  readonly isEffectProcess?: boolean;
  readonly headerStart: number;
  readonly headerEnd: number;
  readonly paramsStart: number;
  readonly paramsEnd: number;
  readonly params: readonly string[];
  readonly hasVararg: boolean;
  readonly returns: ReturnStatementInfo[];
  readonly drawCalls: ApiCallRecord[];
  readonly forbiddenCalls: Map<string, ApiCallRecord[]>;
  readonly calledHelpers: Set<string>;
}

interface BlockFrame {
  readonly kind: "chunk" | "function" | "if" | "do" | "repeat";
  readonly locals: Set<string>;
  readonly fn?: FunctionFrame;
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

function tokenizeLua(source: string): LuaToken[] {
  const tokens: LuaToken[] = [];
  let i = source.charCodeAt(0) === 0xfeff ? 1 : 0;
  const len = source.length;

  while (i < len) {
    const ch = source.charCodeAt(i);
    if (ch === 32 || ch === 9 || ch === 10 || ch === 13) {
      i += 1;
      continue;
    }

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

    // Long strings: `[[...]]` / `[=[...]=]`
    if (ch === 91 /* [ */) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        const start = i;
        const contentStart = i + eqCount + 2;
        const closeToken = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closeToken, contentStart);
        const end = closeIdx === -1 ? len : closeIdx + closeToken.length;
        let body = closeIdx === -1 ? source.slice(contentStart) : source.slice(contentStart, closeIdx);
        if (body.startsWith("\r\n")) {
          body = body.slice(2);
        } else if (body.startsWith("\n")) {
          body = body.slice(1);
        }
        tokens.push({
          kind: "string",
          text: source.slice(start, end),
          stringValue: body,
          start,
          end,
        });
        i = end;
        continue;
      }
    }

    // Quoted strings: `"..."` / `'...'`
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
        stringValue: decodeLuaShortString(source.slice(contentStart, contentEnd)),
        start,
        end,
      });
      continue;
    }

    // Identifiers & keywords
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

    // Numbers
    if (ch >= 48 && ch <= 57) {
      const start = i;
      i += 1;
      while (i < len && (isIdentPart(source.charCodeAt(i)) || source.charCodeAt(i) === 46)) {
        i += 1;
      }
      tokens.push({
        kind: "number",
        text: source.slice(start, i),
        start,
        end: i,
      });
      continue;
    }

    // Vararg `...` MUST be checked before `..`
    if (source.startsWith("...", i)) {
      tokens.push({ kind: "punct", text: "...", start: i, end: i + 3 });
      i += 3;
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
      tokens.push({ kind: "punct", text: two, start: i, end: i + 2 });
      i += 2;
      continue;
    }

    tokens.push({ kind: "punct", text: source[i], start: i, end: i + 1 });
    i += 1;
  }

  return tokens;
}

function isCallStartToken(tok: LuaToken | undefined): boolean {
  if (!tok) {
    return false;
  }
  if (tok.kind === "string") {
    return true;
  }
  return tok.kind === "punct" && (tok.text === "(" || tok.text === "{");
}

function isLocalShadowed(stack: readonly BlockFrame[], name: string): boolean {
  for (let i = stack.length - 1; i >= 0; i -= 1) {
    if (stack[i].locals.has(name)) {
      return true;
    }
  }
  return false;
}

function currentFunctionFrame(stack: readonly BlockFrame[]): FunctionFrame | undefined {
  for (let i = stack.length - 1; i >= 0; i -= 1) {
    if (stack[i].kind === "function" && stack[i].fn) {
      return stack[i].fn;
    }
  }
  return undefined;
}

function isAtChunkLevel(stack: readonly BlockFrame[]): boolean {
  return currentFunctionFrame(stack) === undefined;
}

function parseParamList(
  tokens: readonly LuaToken[],
  openParenIdx: number
): { params: string[]; hasVararg: boolean; closeParenIdx: number } {
  const params: string[] = [];
  let hasVararg = false;
  let i = openParenIdx + 1;
  while (i < tokens.length) {
    const tok = tokens[i];
    if (tok.kind === "punct" && tok.text === ")") {
      return { params, hasVararg, closeParenIdx: i };
    }
    if (tok.kind === "ident") {
      params.push(tok.text);
    } else if (tok.kind === "punct" && tok.text === "...") {
      hasVararg = true;
    }
    i += 1;
  }
  return { params, hasVararg, closeParenIdx: Math.min(openParenIdx, tokens.length - 1) };
}

/**
 * Parse a `return` statement starting at `returnIdx`, extracting its comma-separated
 * top-level expression slices while skipping nested blocks/functions/tables/parens.
 */
function parseReturnStatement(
  tokens: readonly LuaToken[],
  returnIdx: number
): ReturnStatementInfo {
  const retTok = tokens[returnIdx];
  const exprs: TokenSlice[] = [];
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  let nestedBlockDepth = 0;
  let exprStart = returnIdx + 1;
  let endTokIdx = returnIdx;

  const isBlockTerminator = (tok: LuaToken): boolean =>
    tok.kind === "ident" &&
    (tok.text === "end" || tok.text === "else" || tok.text === "elseif" || tok.text === "until");

  for (let i = returnIdx + 1; i < tokens.length; i += 1) {
    const tok = tokens[i];
    const atDepthZero =
      parenDepth === 0 && braceDepth === 0 && bracketDepth === 0 && nestedBlockDepth === 0;

    if (atDepthZero) {
      if ((tok.kind === "punct" && tok.text === ";") || isBlockTerminator(tok)) {
        if (i > exprStart) {
          exprs.push({ startIdx: exprStart, endIdx: i });
          endTokIdx = i - 1;
        }
        return {
          start: retTok.start,
          end: tokens[endTokIdx].end,
          exprs,
        };
      }
      if (tok.kind === "punct" && tok.text === ",") {
        if (i > exprStart) {
          exprs.push({ startIdx: exprStart, endIdx: i });
        }
        exprStart = i + 1;
        endTokIdx = i;
        continue;
      }
    }

    if (tok.kind === "punct") {
      if (tok.text === "(") parenDepth += 1;
      else if (tok.text === ")") parenDepth = Math.max(0, parenDepth - 1);
      else if (tok.text === "{") braceDepth += 1;
      else if (tok.text === "}") braceDepth = Math.max(0, braceDepth - 1);
      else if (tok.text === "[") bracketDepth += 1;
      else if (tok.text === "]") bracketDepth = Math.max(0, bracketDepth - 1);
    } else if (tok.kind === "ident") {
      if (
        tok.text === "function" ||
        tok.text === "if" ||
        tok.text === "do" ||
        tok.text === "repeat"
      ) {
        nestedBlockDepth += 1;
      } else if (tok.text === "end" || tok.text === "until") {
        nestedBlockDepth = Math.max(0, nestedBlockDepth - 1);
      }
    }

    endTokIdx = i;
  }

  if (tokens.length > exprStart) {
    exprs.push({ startIdx: exprStart, endIdx: tokens.length });
    endTokIdx = tokens.length - 1;
  }

  return {
    start: retTok.start,
    end: tokens[endTokIdx].end,
    exprs,
  };
}

/** Strip outer matching parentheses around a token slice: `(expr)` -> `expr`. */
function unwrapParens(tokens: readonly LuaToken[], slice: TokenSlice): TokenSlice {
  let { startIdx, endIdx } = slice;
  while (
    endIdx - startIdx >= 2 &&
    tokens[startIdx].kind === "punct" &&
    tokens[startIdx].text === "(" &&
    tokens[endIdx - 1].kind === "punct" &&
    tokens[endIdx - 1].text === ")"
  ) {
    let depth = 0;
    let wrapsAll = true;
    for (let i = startIdx; i < endIdx; i += 1) {
      const t = tokens[i];
      if (t.kind === "punct" && t.text === "(") depth += 1;
      else if (t.kind === "punct" && t.text === ")") depth -= 1;
      if (depth === 0 && i < endIdx - 1) {
        wrapsAll = false;
        break;
      }
    }
    if (!wrapsAll) {
      break;
    }
    startIdx += 1;
    endIdx -= 1;
  }
  return { startIdx, endIdx };
}

type LiteralKind =
  | "nil"
  | "boolean"
  | "number"
  | "string"
  | "function"
  | "table"
  | "dynamic";

function classifyExpressionSlice(tokens: readonly LuaToken[], rawSlice: TokenSlice): LiteralKind {
  const slice = unwrapParens(tokens, rawSlice);
  const count = slice.endIdx - slice.startIdx;
  if (count <= 0) {
    return "nil";
  }
  const first = tokens[slice.startIdx];
  if (count === 1) {
    if (first.kind === "ident" && first.text === "nil") return "nil";
    if (first.kind === "ident" && (first.text === "true" || first.text === "false")) {
      return "boolean";
    }
    if (first.kind === "number") return "number";
    if (first.kind === "string") return "string";
    return "dynamic";
  }
  if (count === 2 && first.kind === "punct" && first.text === "-" && tokens[slice.startIdx + 1].kind === "number") {
    return "number";
  }
  if (first.kind === "ident" && first.text === "function") {
    // Ensure the function literal is not immediately invoked (`(function() ... end)()`).
    const last = tokens[slice.endIdx - 1];
    if (last.kind === "ident" && last.text === "end") {
      return "function";
    }
    return "dynamic";
  }
  if (
    first.kind === "punct" &&
    first.text === "{" &&
    tokens[slice.endIdx - 1].kind === "punct" &&
    tokens[slice.endIdx - 1].text === "}"
  ) {
    let depth = 0;
    for (let i = slice.startIdx; i < slice.endIdx; i += 1) {
      const t = tokens[i];
      if (t.kind === "punct" && t.text === "{") depth += 1;
      else if (t.kind === "punct" && t.text === "}") depth -= 1;
      if (depth === 0 && i < slice.endIdx - 1) {
        return "dynamic";
      }
    }
    return "table";
  }
  return "dynamic";
}

interface ParsedLuaTableLiteral {
  readonly fields: Map<string, TokenSlice>;
  readonly positionalCount: number;
  readonly hasDynamicKey: boolean;
}

function parseLuaTableLiteral(tokens: readonly LuaToken[], rawSlice: TokenSlice): ParsedLuaTableLiteral {
  const slice = unwrapParens(tokens, rawSlice);
  const fields = new Map<string, TokenSlice>();
  let positionalCount = 0;
  let hasDynamicKey = false;

  const entrySlices: TokenSlice[] = [];
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  let nestedBlockDepth = 0;
  let entryStart = slice.startIdx + 1;
  const innerEnd = slice.endIdx - 1;

  for (let i = slice.startIdx + 1; i < innerEnd; i += 1) {
    const tok = tokens[i];
    const atZero =
      parenDepth === 0 && braceDepth === 0 && bracketDepth === 0 && nestedBlockDepth === 0;
    if (atZero && tok.kind === "punct" && (tok.text === "," || tok.text === ";")) {
      if (i > entryStart) {
        entrySlices.push({ startIdx: entryStart, endIdx: i });
      }
      entryStart = i + 1;
      continue;
    }
    if (tok.kind === "punct") {
      if (tok.text === "(") parenDepth += 1;
      else if (tok.text === ")") parenDepth = Math.max(0, parenDepth - 1);
      else if (tok.text === "{") braceDepth += 1;
      else if (tok.text === "}") braceDepth = Math.max(0, braceDepth - 1);
      else if (tok.text === "[") bracketDepth += 1;
      else if (tok.text === "]") bracketDepth = Math.max(0, bracketDepth - 1);
    } else if (tok.kind === "ident") {
      if (
        tok.text === "function" ||
        tok.text === "if" ||
        tok.text === "do" ||
        tok.text === "repeat"
      ) {
        nestedBlockDepth += 1;
      } else if (tok.text === "end" || tok.text === "until") {
        nestedBlockDepth = Math.max(0, nestedBlockDepth - 1);
      }
    }
  }
  if (innerEnd > entryStart) {
    entrySlices.push({ startIdx: entryStart, endIdx: innerEnd });
  }

  for (const entry of entrySlices) {
    const count = entry.endIdx - entry.startIdx;
    if (count >= 3 && tokens[entry.startIdx].kind === "ident" && tokens[entry.startIdx + 1].kind === "punct" && tokens[entry.startIdx + 1].text === "=") {
      fields.set(tokens[entry.startIdx].text, { startIdx: entry.startIdx + 2, endIdx: entry.endIdx });
      continue;
    }
    if (count >= 5 && tokens[entry.startIdx].kind === "punct" && tokens[entry.startIdx].text === "[") {
      if (
        tokens[entry.startIdx + 1].kind === "string" &&
        tokens[entry.startIdx + 2].kind === "punct" &&
        tokens[entry.startIdx + 2].text === "]" &&
        tokens[entry.startIdx + 3].kind === "punct" &&
        tokens[entry.startIdx + 3].text === "="
      ) {
        fields.set(tokens[entry.startIdx + 1].stringValue ?? "", {
          startIdx: entry.startIdx + 4,
          endIdx: entry.endIdx,
        });
      } else {
        hasDynamicKey = true;
      }
      continue;
    }
    positionalCount += 1;
  }

  return { fields, positionalCount, hasDynamicKey };
}

/** Validate a static Lua language config table `{ type = "text"|"i18n", ... }`. */
function isValidStaticLanguageTable(tokens: readonly LuaToken[], slice: TokenSlice): boolean {
  const kind = classifyExpressionSlice(tokens, slice);
  if (kind === "string" || kind === "dynamic") {
    return true;
  }
  if (kind !== "table") {
    return false;
  }
  const tbl = parseLuaTableLiteral(tokens, slice);
  if (tbl.positionalCount > 0) {
    return false;
  }
  const typeSlice = tbl.fields.get("type");
  if (!typeSlice) {
    return false;
  }
  const typeKind = classifyExpressionSlice(tokens, typeSlice);
  if (typeKind === "dynamic") {
    return true;
  }
  if (typeKind !== "string") {
    return false;
  }
  const typeVal = tokens[unwrapParens(tokens, typeSlice).startIdx].stringValue;
  if (typeVal === "text") {
    const textSlice = tbl.fields.get("text");
    if (!textSlice) return false;
    const textKind = classifyExpressionSlice(tokens, textSlice);
    return textKind === "string" || textKind === "dynamic";
  }
  if (typeVal === "i18n") {
    const keySlice = tbl.fields.get("key");
    const cbSlice = tbl.fields.get("callback");
    if (!keySlice || !cbSlice) return false;
    const keyKind = classifyExpressionSlice(tokens, keySlice);
    const cbKind = classifyExpressionSlice(tokens, cbSlice);
    return (
      (keyKind === "string" || keyKind === "dynamic") &&
      (cbKind === "string" || cbKind === "dynamic")
    );
  }
  return false;
}

function formatExpectedSignature(name: LifecycleCallbackName): string {
  const spec = LIFECYCLE_CALLBACK_SPECS[name];
  return `${name}(${spec.params.join(", ")})`;
}

/**
 * Analyze a Lua file for TUI GAME lifecycle rules:
 * 1. Entry script callback parameter & return-value validation (`format/LIFECYCLE.md`).
 * 2. Warnings on manual calls to official lifecycle callbacks (`Init()`, `Render()`, etc.).
 * 3. Warnings on draw-submission API calls outside `Render()`.
 * 4. Errors on phase-forbidden `game.*` calls (`Init` -> `game.exit_game`, `SaveGame`/`SaveBest`,
 *    and screensaver packages calling `game.*`).
 */
export function analyzeLuaLifecycle(
  luaSource: string,
  options: AnalyzeLuaLifecycleOptions
): LuaLifecycleIssue[] {
  const tokens = tokenizeLua(luaSource);
  const issues: LuaLifecycleIssue[] = [];

  const stack: BlockFrame[] = [{ kind: "chunk", locals: new Set() }];
  const lifecycleFrames: FunctionFrame[] = [];
  const helperFramesByName = new Map<string, FunctionFrame[]>();
  const effectProcessFrames: FunctionFrame[] = [];
  const topLevelDrawCalls: ApiCallRecord[] = [];
  const topLevelCallbackRequiredCalls: ApiCallRecord[] = [];
  const screensaverGameCalls: ApiCallRecord[] = [];
  const manualCallbackCalls: Array<{ name: LifecycleCallbackName; start: number; end: number }> = [];

  let parenDepth = 0;
  let braceDepth = 0;

  for (let i = 0; i < tokens.length; i += 1) {
    const tok = tokens[i];
    const prev = i > 0 ? tokens[i - 1] : undefined;
    const prev2 = i > 1 ? tokens[i - 2] : undefined;
    const next = i + 1 < tokens.length ? tokens[i + 1] : undefined;

    if (tok.kind === "punct") {
      if (tok.text === "(") parenDepth += 1;
      else if (tok.text === ")") parenDepth = Math.max(0, parenDepth - 1);
      else if (tok.text === "{") braceDepth += 1;
      else if (tok.text === "}") braceDepth = Math.max(0, braceDepth - 1);
      continue;
    }

    if (tok.kind !== "ident") {
      continue;
    }

    // Track `local` variable declarations (excluding `local function`, handled below).
    if (tok.text === "local" && next?.kind === "ident" && next.text !== "function") {
      const currentBlock = stack[stack.length - 1];
      let j = i + 1;
      while (j < tokens.length && tokens[j].kind === "ident") {
        currentBlock.locals.add(tokens[j].text);
        j += 1;
        // Skip optional Lua 5.4 attribute `<const>` / `<close>`
        if (
          j + 2 < tokens.length &&
          tokens[j].kind === "punct" &&
          tokens[j].text === "<" &&
          tokens[j + 1].kind === "ident" &&
          tokens[j + 2].kind === "punct" &&
          tokens[j + 2].text === ">"
        ) {
          j += 3;
        }
        if (j < tokens.length && tokens[j].kind === "punct" && tokens[j].text === ",") {
          j += 1;
          continue;
        }
        break;
      }
      continue;
    }

    // Block openers & closers
    if (tok.text === "if") {
      stack.push({ kind: "if", locals: new Set() });
      continue;
    }
    if (tok.text === "do") {
      stack.push({ kind: "do", locals: new Set() });
      continue;
    }
    if (tok.text === "repeat") {
      stack.push({ kind: "repeat", locals: new Set() });
      continue;
    }
    if (tok.text === "until") {
      for (let k = stack.length - 1; k >= 1; k -= 1) {
        if (stack[k].kind === "repeat") {
          stack.splice(k, 1);
          break;
        }
      }
      continue;
    }
    if (tok.text === "end") {
      if (stack.length > 1) {
        stack.pop();
      }
      continue;
    }

    // Function definitions: `function ...(...)` / `local function ...(...)` / `Name = function(...)`
    if (tok.text === "function") {
      const isLocalFunc = prev?.kind === "ident" && prev.text === "local";
      const atChunk = isAtChunkLevel(stack);

      // Form A: `[local] function <chain>(...)`
      if (next?.kind === "ident") {
        // Walk name chain (`foo`, `a.b`, `a:b`)
        let nameEnd = i + 1;
        let hasDotOrColon = false;
        while (
          nameEnd + 2 < tokens.length &&
          tokens[nameEnd + 1].kind === "punct" &&
          (tokens[nameEnd + 1].text === "." || tokens[nameEnd + 1].text === ":") &&
          tokens[nameEnd + 2].kind === "ident"
        ) {
          hasDotOrColon = true;
          nameEnd += 2;
        }
        const openParenIdx = nameEnd + 1;
        if (
          openParenIdx < tokens.length &&
          tokens[openParenIdx].kind === "punct" &&
          tokens[openParenIdx].text === "("
        ) {
          const { params, hasVararg, closeParenIdx } = parseParamList(tokens, openParenIdx);
          const simpleName = !hasDotOrColon ? next.text : undefined;

          if (isLocalFunc && simpleName) {
            stack[stack.length - 1].locals.add(simpleName);
          }

          let fnFrame: FunctionFrame;
          if (!isLocalFunc && !hasDotOrColon && atChunk && simpleName && isLifecycleCallbackName(simpleName)) {
            fnFrame = {
              kind: "lifecycle",
              lifecycleName: simpleName,
              headerStart: tok.start,
              headerEnd: tokens[closeParenIdx].end,
              paramsStart: tokens[openParenIdx].start,
              paramsEnd: tokens[closeParenIdx].end,
              params,
              hasVararg,
              returns: [],
              drawCalls: [],
              forbiddenCalls: new Map(),
              calledHelpers: new Set(),
            };
            lifecycleFrames.push(fnFrame);
          } else if (simpleName) {
            fnFrame = {
              kind: "helper",
              helperName: simpleName,
              headerStart: tok.start,
              headerEnd: tokens[closeParenIdx].end,
              paramsStart: tokens[openParenIdx].start,
              paramsEnd: tokens[closeParenIdx].end,
              params,
              hasVararg,
              returns: [],
              drawCalls: [],
              forbiddenCalls: new Map(),
              calledHelpers: new Set(),
            };
            const list = helperFramesByName.get(simpleName) ?? [];
            list.push(fnFrame);
            helperFramesByName.set(simpleName, list);
          } else {
            fnFrame = {
              kind: "anonymous",
              headerStart: tok.start,
              headerEnd: tokens[closeParenIdx].end,
              paramsStart: tokens[openParenIdx].start,
              paramsEnd: tokens[closeParenIdx].end,
              params,
              hasVararg,
              returns: [],
              drawCalls: [],
              forbiddenCalls: new Map(),
              calledHelpers: new Set(),
            };
          }

          stack.push({ kind: "function", locals: new Set(params), fn: fnFrame });
          i = closeParenIdx;
          continue;
        }
      }

      // Form B: anonymous `function(...)`, including `<CallbackName> = function(...)`
      if (next?.kind === "punct" && next.text === "(") {
        const { params, hasVararg, closeParenIdx } = parseParamList(tokens, i + 1);
        const assignedIdent =
          prev?.kind === "punct" &&
          prev.text === "=" &&
          prev2?.kind === "ident" &&
          braceDepth === 0 &&
          parenDepth === 0 &&
          !(i >= 3 && tokens[i - 3].kind === "punct" && (tokens[i - 3].text === "." || tokens[i - 3].text === ":"))
            ? prev2
            : undefined;
        const assignedIsLocal =
          assignedIdent !== undefined &&
          i >= 3 &&
          tokens[i - 3].kind === "ident" &&
          tokens[i - 3].text === "local";

        let fnFrame: FunctionFrame;
        if (
          assignedIdent &&
          !assignedIsLocal &&
          atChunk &&
          !isLocalShadowed(stack, assignedIdent.text) &&
          isLifecycleCallbackName(assignedIdent.text)
        ) {
          fnFrame = {
            kind: "lifecycle",
            lifecycleName: assignedIdent.text,
            headerStart: assignedIdent.start,
            headerEnd: tokens[closeParenIdx].end,
            paramsStart: next.start,
            paramsEnd: tokens[closeParenIdx].end,
            params,
            hasVararg,
            returns: [],
            drawCalls: [],
            forbiddenCalls: new Map(),
            calledHelpers: new Set(),
          };
          lifecycleFrames.push(fnFrame);
        } else if (assignedIdent && !isLifecycleCallbackName(assignedIdent.text)) {
          fnFrame = {
            kind: "helper",
            helperName: assignedIdent.text,
            headerStart: tok.start,
            headerEnd: tokens[closeParenIdx].end,
            paramsStart: next.start,
            paramsEnd: tokens[closeParenIdx].end,
            params,
            hasVararg,
            returns: [],
            drawCalls: [],
            forbiddenCalls: new Map(),
            calledHelpers: new Set(),
          };
          const list = helperFramesByName.get(assignedIdent.text) ?? [];
          list.push(fnFrame);
          helperFramesByName.set(assignedIdent.text, list);
        } else {
          // Detect `process = function(...)` or `["process"] = function(...)` inside an options table
          const isProcessOption =
            braceDepth > 0 &&
            prev?.kind === "punct" &&
            prev.text === "=" &&
            ((prev2?.kind === "ident" && prev2.text === "process") ||
              (prev2?.kind === "punct" &&
                prev2.text === "]" &&
                i >= 3 &&
                tokens[i - 3].kind === "string" &&
                tokens[i - 3].stringValue === "process"));

          fnFrame = {
            kind: "anonymous",
            isEffectProcess: isProcessOption,
            headerStart: tok.start,
            headerEnd: tokens[closeParenIdx].end,
            paramsStart: next.start,
            paramsEnd: tokens[closeParenIdx].end,
            params,
            hasVararg,
            returns: [],
            drawCalls: [],
            forbiddenCalls: new Map(),
            calledHelpers: new Set(),
          };
          if (isProcessOption) {
            effectProcessFrames.push(fnFrame);
          }
        }

        stack.push({ kind: "function", locals: new Set(params), fn: fnFrame });
        i = closeParenIdx;
        continue;
      }

      // Malformed `function` fallback so block balance stays sane.
      stack.push({ kind: "function", locals: new Set() });
      continue;
    }

    // Track `return` statements directly owned by an enclosing lifecycle callback.
    if (tok.text === "return") {
      const fn = currentFunctionFrame(stack);
      if (fn?.kind === "lifecycle") {
        fn.returns.push(parseReturnStatement(tokens, i));
      }
      continue;
    }

    // Skip member names after `.` or `:` (chains are matched starting at their root identifier).
    if (prev?.kind === "punct" && (prev.text === "." || prev.text === ":")) {
      continue;
    }

    // Check dotted API call chains (`draw.text(...)`, `widget.hitbox.draw(...)`, `game.exit_game()`).
    if (next?.kind === "punct" && next.text === ".") {
      const parts = [tok.text];
      let endIdx = i;
      while (
        endIdx + 2 < tokens.length &&
        tokens[endIdx + 1].kind === "punct" &&
        tokens[endIdx + 1].text === "." &&
        tokens[endIdx + 2].kind === "ident"
      ) {
        parts.push(tokens[endIdx + 2].text);
        endIdx += 2;
      }
      const afterChain = endIdx + 1 < tokens.length ? tokens[endIdx + 1] : undefined;
      if (isCallStartToken(afterChain)) {
        const apiName = parts.join(".");
        const callRecord: ApiCallRecord = {
          api: apiName,
          start: tok.start,
          end: tokens[endIdx].end,
        };
        const fn = currentFunctionFrame(stack);

        if (DRAW_SUBMISSION_APIS.has(apiName)) {
          if (!fn) {
            topLevelDrawCalls.push(callRecord);
          } else {
            fn.drawCalls.push(callRecord);
          }
        }

        if (PHASE_TRACKED_APIS.has(apiName)) {
          if (GAME_ONLY_LIFECYCLE_APIS.has(apiName) && options.packageType === "screensaver") {
            screensaverGameCalls.push(callRecord);
          }
          if (!fn) {
            if (ACTIVE_CALLBACK_REQUIRED_APIS.has(apiName)) {
              topLevelCallbackRequiredCalls.push(callRecord);
            }
          } else {
            const list = fn.forbiddenCalls.get(apiName) ?? [];
            list.push(callRecord);
            fn.forbiddenCalls.set(apiName, list);
          }
        }
      }
      continue;
    }

    // Check direct global calls: manual lifecycle calls (`Init()`) and intra-file helper calls.
    if (isCallStartToken(next)) {
      if (isLifecycleCallbackName(tok.text) && !isLocalShadowed(stack, tok.text)) {
        manualCallbackCalls.push({
          name: tok.text,
          start: tok.start,
          end: tok.end,
        });
      } else {
        const fn = currentFunctionFrame(stack);
        if (fn) {
          fn.calledHelpers.add(tok.text);
        }
      }
    }
  }

  // --- Rule 1: Entry script lifecycle callback params & returns ---
  if (options.isEntryScript) {
    for (const fn of lifecycleFrames) {
      const cbName = fn.lifecycleName!;
      const spec = LIFECYCLE_CALLBACK_SPECS[cbName];
      const signature = formatExpectedSignature(cbName);
      const expectedCount = spec.params.length;
      const replacement = `(${spec.params.join(", ")})`;
      const quickFix: LuaLifecycleQuickFix = {
        kind: "replace-params",
        callbackName: cbName,
        replacement,
        rangeStart: fn.paramsStart,
        rangeEnd: fn.paramsEnd,
      };

      // 1a. Parameter checks (both missing and extra params trigger Warning + QuickFix)
      if (fn.hasVararg) {
        issues.push({
          severity: "warning",
          code: "lifecycle-param-vararg",
          message: formatMessage(options.locale, "lifecycleParamVararg", {
            name: cbName,
            signature,
          }),
          start: fn.paramsStart,
          end: fn.paramsEnd,
          quickFix,
        });
      } else if (fn.params.length < expectedCount) {
        issues.push({
          severity: "warning",
          code: "lifecycle-param-missing",
          message: formatMessage(options.locale, "lifecycleParamMissing", {
            name: cbName,
            actual: fn.params.length,
            expected: expectedCount,
            signature,
          }),
          start: fn.paramsStart,
          end: fn.paramsEnd,
          quickFix,
        });
      } else if (fn.params.length > expectedCount) {
        issues.push({
          severity: "warning",
          code: "lifecycle-param-extra",
          message:
            expectedCount === 0
              ? formatMessage(options.locale, "lifecycleParamExtraZero", {
                  name: cbName,
                  actual: fn.params.length,
                })
              : formatMessage(options.locale, "lifecycleParamExtra", {
                  name: cbName,
                  actual: fn.params.length,
                  expected: expectedCount,
                  signature,
                }),
          start: fn.paramsStart,
          end: fn.paramsEnd,
          quickFix,
        });
      }

      // 1b. Return-value checks
      if (spec.returnMode === "ignored") {
        for (const ret of fn.returns) {
          if (ret.exprs.length > 0) {
            issues.push({
              severity: "warning",
              code: "lifecycle-return-ignored",
              message: formatMessage(options.locale, "lifecycleReturnIgnored", { name: cbName }),
              start: ret.start,
              end: ret.end,
            });
          }
        }
      } else if (spec.returnMode === "save-game") {
        if (fn.returns.length === 0) {
          issues.push({
            severity: "error",
            code: "lifecycle-savegame-missing-return",
            message: formatMessage(options.locale, "lifecycleSaveGameMissingReturn"),
            start: fn.headerStart,
            end: fn.headerEnd,
          });
        } else {
          for (const ret of fn.returns) {
            if (ret.exprs.length === 0) {
              issues.push({
                severity: "error",
                code: "lifecycle-savegame-invalid-return",
                message: formatMessage(options.locale, "lifecycleSaveGameInvalidReturn"),
                start: ret.start,
                end: ret.end,
              });
              continue;
            }
            const firstKind = classifyExpressionSlice(tokens, ret.exprs[0]);
            if (firstKind === "nil" || firstKind === "function") {
              issues.push({
                severity: "error",
                code: "lifecycle-savegame-invalid-return",
                message: formatMessage(options.locale, "lifecycleSaveGameInvalidReturn"),
                start: ret.start,
                end: ret.end,
              });
            }
            if (ret.exprs.length > 1) {
              issues.push({
                severity: "warning",
                code: "lifecycle-return-extra-values",
                message: formatMessage(options.locale, "lifecycleReturnExtraValues", {
                  name: cbName,
                }),
                start: ret.start,
                end: ret.end,
              });
            }
          }
        }
      } else if (spec.returnMode === "save-best") {
        if (fn.returns.length === 0) {
          issues.push({
            severity: "error",
            code: "lifecycle-savebest-missing-return",
            message: formatMessage(options.locale, "lifecycleSaveBestMissingReturn"),
            start: fn.headerStart,
            end: fn.headerEnd,
          });
        } else {
          for (const ret of fn.returns) {
            if (ret.exprs.length === 0) {
              issues.push({
                severity: "error",
                code: "lifecycle-savebest-must-return-table",
                message: formatMessage(options.locale, "lifecycleSaveBestMustReturnTable"),
                start: ret.start,
                end: ret.end,
              });
              continue;
            }
            const firstKind = classifyExpressionSlice(tokens, ret.exprs[0]);
            if (
              firstKind === "nil" ||
              firstKind === "boolean" ||
              firstKind === "number" ||
              firstKind === "string" ||
              firstKind === "function"
            ) {
              issues.push({
                severity: "error",
                code: "lifecycle-savebest-must-return-table",
                message: formatMessage(options.locale, "lifecycleSaveBestMustReturnTable"),
                start: ret.start,
                end: ret.end,
              });
            } else if (firstKind === "table") {
              const tbl = parseLuaTableLiteral(tokens, ret.exprs[0]);
              const bestStringSlice = tbl.fields.get("best_string");
              if (!bestStringSlice && !tbl.hasDynamicKey) {
                issues.push({
                  severity: "error",
                  code: "lifecycle-savebest-missing-best-string",
                  message: formatMessage(options.locale, "lifecycleSaveBestMissingBestString"),
                  start: ret.start,
                  end: ret.end,
                });
              } else if (bestStringSlice && !isValidStaticLanguageTable(tokens, bestStringSlice)) {
                issues.push({
                  severity: "error",
                  code: "lifecycle-savebest-invalid-best-string",
                  message: formatMessage(options.locale, "lifecycleSaveBestInvalidBestString"),
                  start: tokens[bestStringSlice.startIdx].start,
                  end: tokens[bestStringSlice.endIdx - 1].end,
                });
              }

              const valueSlice = tbl.fields.get("value");
              if (valueSlice) {
                const valueKind = classifyExpressionSlice(tokens, valueSlice);
                let valueValid = true;
                if (valueKind === "nil" || valueKind === "dynamic") {
                  valueValid = true;
                } else if (valueKind !== "table") {
                  valueValid = false;
                } else {
                  const valTbl = parseLuaTableLiteral(tokens, valueSlice);
                  if (valTbl.positionalCount > 0) {
                    valueValid = false;
                  } else {
                    for (const entryVal of valTbl.fields.values()) {
                      if (!isValidStaticLanguageTable(tokens, entryVal)) {
                        valueValid = false;
                        break;
                      }
                    }
                  }
                }
                if (!valueValid) {
                  issues.push({
                    severity: "error",
                    code: "lifecycle-savebest-invalid-value",
                    message: formatMessage(options.locale, "lifecycleSaveBestInvalidValue"),
                    start: tokens[valueSlice.startIdx].start,
                    end: tokens[valueSlice.endIdx - 1].end,
                  });
                }
              }
            }

            if (ret.exprs.length > 1) {
              issues.push({
                severity: "warning",
                code: "lifecycle-return-extra-values",
                message: formatMessage(options.locale, "lifecycleReturnExtraValues", {
                  name: cbName,
                }),
                start: ret.start,
                end: ret.end,
              });
            }
          }
        }
      }
    }
  }

  // --- Rule 2: Manual calls to official lifecycle callbacks ---
  for (const call of manualCallbackCalls) {
    issues.push({
      severity: "warning",
      code: "lifecycle-manual-call",
      message: formatMessage(options.locale, "lifecycleManualCallbackCall", { name: call.name }),
      start: call.start,
      end: call.end,
    });
  }

  // --- Rule 3: Drawing APIs called outside `Render()` ---
  for (const drawCall of topLevelDrawCalls) {
    issues.push({
      severity: "warning",
      code: "lifecycle-draw-top-level",
      message: formatMessage(options.locale, "lifecycleDrawTopLevel", { api: drawCall.api }),
      start: drawCall.start,
      end: drawCall.end,
    });
  }

  // Direct draw calls inside non-Render lifecycle callbacks
  for (const fn of lifecycleFrames) {
    if (fn.lifecycleName === "Render") {
      continue;
    }
    for (const drawCall of fn.drawCalls) {
      issues.push({
        severity: "warning",
        code: "lifecycle-draw-outside-render",
        message: formatMessage(options.locale, "lifecycleDrawOutsideRender", {
          phase: fn.lifecycleName!,
          api: drawCall.api,
        }),
        start: drawCall.start,
        end: drawCall.end,
      });
    }
  }

  // Intra-file helper reachability: warn only on helpers called by non-Render callbacks and NEVER by Render
  const collectReachableHelpers = (seeds: Iterable<string>): Set<string> => {
    const visited = new Set<string>();
    const queue = [...seeds];
    while (queue.length > 0) {
      const name = queue.shift()!;
      if (visited.has(name)) continue;
      visited.add(name);
      const defs = helperFramesByName.get(name);
      if (!defs) continue;
      for (const def of defs) {
        for (const callee of def.calledHelpers) {
          if (!visited.has(callee)) {
            queue.push(callee);
          }
        }
      }
    }
    return visited;
  };

  const renderSeeds = new Set<string>();
  const nonRenderHelperPhase = new Map<string, LifecycleCallbackName>();
  for (const fn of lifecycleFrames) {
    if (fn.lifecycleName === "Render") {
      for (const h of fn.calledHelpers) renderSeeds.add(h);
    }
  }
  const renderReachable = collectReachableHelpers(renderSeeds);

  for (const fn of lifecycleFrames) {
    if (fn.lifecycleName === "Render") continue;
    const reachable = collectReachableHelpers(fn.calledHelpers);
    for (const helperName of reachable) {
      if (!renderReachable.has(helperName) && !nonRenderHelperPhase.has(helperName)) {
        nonRenderHelperPhase.set(helperName, fn.lifecycleName!);
      }
    }
  }

  for (const [helperName, phase] of nonRenderHelperPhase.entries()) {
    const defs = helperFramesByName.get(helperName);
    if (!defs) continue;
    for (const def of defs) {
      for (const drawCall of def.drawCalls) {
        issues.push({
          severity: "warning",
          code: "lifecycle-draw-outside-render",
          message: formatMessage(options.locale, "lifecycleDrawOutsideRender", {
            phase,
            api: drawCall.api,
          }),
          start: drawCall.start,
          end: drawCall.end,
        });
      }
    }
  }

  // --- Rule 4: Phase-forbidden calls (`game.*`, `frame.*`, `debug.get_callback_*`) ---
  const reportedForbiddenSpans = new Set<string>();

  for (const call of topLevelCallbackRequiredCalls) {
    const key = `${call.start}:${call.end}`;
    reportedForbiddenSpans.add(key);
    issues.push({
      severity: "error",
      code: "lifecycle-requires-active-callback",
      message: formatMessage(options.locale, "lifecycleRequiresActiveCallback", {
        api: call.api,
      }),
      start: call.start,
      end: call.end,
    });
  }

  for (const fn of lifecycleFrames) {
    const cbName = fn.lifecycleName!;
    const forbiddenSet = PHASE_FORBIDDEN_APIS[cbName];
    if (!forbiddenSet) continue;
    for (const [api, calls] of fn.forbiddenCalls.entries()) {
      if (!forbiddenSet.has(api)) continue;
      for (const call of calls) {
        const key = `${call.start}:${call.end}`;
        reportedForbiddenSpans.add(key);
        issues.push({
          severity: "error",
          code: "lifecycle-forbidden-call-in-phase",
          message: formatMessage(options.locale, "lifecycleForbiddenCallInPhase", {
            phase: cbName,
            api,
          }),
          start: call.start,
          end: call.end,
        });
      }
    }
  }

  for (const fn of effectProcessFrames) {
    for (const [api, calls] of fn.forbiddenCalls.entries()) {
      if (!EFFECT_SHADER_FORBIDDEN_APIS.has(api)) continue;
      for (const call of calls) {
        const key = `${call.start}:${call.end}`;
        if (reportedForbiddenSpans.has(key)) continue;
        reportedForbiddenSpans.add(key);
        issues.push({
          severity: "error",
          code: "lifecycle-forbidden-call-in-effect",
          message: formatMessage(options.locale, "lifecycleForbiddenCallInEffect", {
            api,
          }),
          start: call.start,
          end: call.end,
        });
      }
    }
  }

  if (options.packageType === "screensaver") {
    for (const call of screensaverGameCalls) {
      const key = `${call.start}:${call.end}`;
      if (reportedForbiddenSpans.has(key)) {
        continue;
      }
      issues.push({
        severity: "error",
        code: "lifecycle-game-api-in-screensaver",
        message: formatMessage(options.locale, "lifecycleGameApiInScreensaver", {
          api: call.api,
        }),
        start: call.start,
        end: call.end,
      });
    }
  }

  return issues;
}
