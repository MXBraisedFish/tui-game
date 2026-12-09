import { TuiGamePackageType } from "../core/projectDetector";
import { SupportedLocale, formatMessage } from "../i18n";
import { JsonSpan } from "./jsonAst";
import { ManifestIssue } from "./validator";

/** Required lifecycle callbacks for both game and screensaver entry scripts. */
export const REQUIRED_LIFECYCLE_CALLBACKS = [
  "Init",
  "HandleEvent",
  "Update",
  "UpdateFrame",
  "Render",
] as const;

/** Conditional game-only save callbacks. */
export const GAME_SAVE_CALLBACKS = ["SaveGame", "SaveBest"] as const;

const TRACKED_CALLBACKS = new Set<string>([
  ...REQUIRED_LIFECYCLE_CALLBACKS,
  ...GAME_SAVE_CALLBACKS,
]);

export interface EntryCallbackInspection {
  /** Callbacks validly defined as global functions (or assigned a callable expression). */
  globalFunctions: Set<string>;
  /** Callbacks assigned a literal non-function value (number, string, boolean, nil, table). */
  nonFunctionGlobals: Set<string>;
  /** Callbacks defined only with `local` (invisible to the TUI GAME host VM). */
  localOnlyCallbacks: Set<string>;
}

interface LuaToken {
  kind: "ident" | "string" | "number" | "punct";
  text: string;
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

function tokenizeLuaForCallbacks(source: string): LuaToken[] {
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

    // Long string: `[[...]]` / `[=[...]=]`
    if (ch === 91 /* [ */) {
      const eqCount = matchLongBracketOpen(source, i);
      if (eqCount >= 0) {
        i += eqCount + 2;
        const closeToken = `]${"=".repeat(eqCount)}]`;
        const closeIdx = source.indexOf(closeToken, i);
        i = closeIdx === -1 ? len : closeIdx + closeToken.length;
        tokens.push({ kind: "string", text: "" });
        continue;
      }
    }

    // Quoted strings
    if (ch === 34 /* " */ || ch === 39 /* ' */) {
      const quote = ch;
      i += 1;
      while (i < len) {
        const cur = source.charCodeAt(i);
        if (cur === 92 /* \ */) {
          i += 2;
          continue;
        }
        if (cur === quote || cur === 10) {
          i += 1;
          break;
        }
        i += 1;
      }
      tokens.push({ kind: "string", text: "" });
      continue;
    }

    // Identifiers & keywords
    if (isIdentStart(ch)) {
      const start = i;
      i += 1;
      while (i < len && isIdentPart(source.charCodeAt(i))) {
        i += 1;
      }
      tokens.push({ kind: "ident", text: source.slice(start, i) });
      continue;
    }

    // Numbers
    if (ch >= 48 && ch <= 57) {
      const start = i;
      i += 1;
      while (i < len && (isIdentPart(source.charCodeAt(i)) || source.charCodeAt(i) === 46)) {
        i += 1;
      }
      tokens.push({ kind: "number", text: source.slice(start, i) });
      continue;
    }

    // Multi-char operators (`==`, `~=`, `<=`, `>=`, `..`)
    const two = source.slice(i, i + 2);
    if (two === "==" || two === "~=" || two === "<=" || two === ">=" || two === "..") {
      tokens.push({ kind: "punct", text: two });
      i += 2;
      continue;
    }

    tokens.push({ kind: "punct", text: source[i] });
    i += 1;
  }

  return tokens;
}

function isNonFunctionLiteralStart(tok: LuaToken | undefined): boolean {
  if (!tok) {
    return true;
  }
  if (tok.kind === "number" || tok.kind === "string") {
    return true;
  }
  if (tok.kind === "punct" && (tok.text === "{" || tok.text === "-")) {
    return true;
  }
  if (
    tok.kind === "ident" &&
    (tok.text === "nil" || tok.text === "true" || tok.text === "false")
  ) {
    return true;
  }
  return false;
}

/**
 * Inspect a Lua entry script to detect global lifecycle callback definitions.
 *
 * Recognizes:
 * - `function Init(...) ... end`
 * - `Init = function(...) ... end`
 * - `Init = some_callable` / `Init = mod.init`
 *
 * Distinguishes `local function Init` and non-function literal assignments (`Init = nil`, `Init = 123`, etc.).
 */
export function inspectEntryScriptCallbacks(luaSource: string): EntryCallbackInspection {
  const tokens = tokenizeLuaForCallbacks(luaSource);
  const globalFunctions = new Set<string>();
  const nonFunctionGlobals = new Set<string>();
  const localCallbacks = new Set<string>();

  let braceDepth = 0;
  let parenDepth = 0;

  for (let i = 0; i < tokens.length; i += 1) {
    const tok = tokens[i];
    if (tok.kind === "punct") {
      if (tok.text === "{") braceDepth += 1;
      else if (tok.text === "}") braceDepth = Math.max(0, braceDepth - 1);
      else if (tok.text === "(") parenDepth += 1;
      else if (tok.text === ")") parenDepth = Math.max(0, parenDepth - 1);
      continue;
    }

    // Ignore anything inside table literals `{ ... }` or parenthesized expressions
    if (braceDepth > 0 || parenDepth > 0) {
      continue;
    }

    const prev = i > 0 ? tokens[i - 1] : undefined;
    const prev2 = i > 1 ? tokens[i - 2] : undefined;
    const next = i + 1 < tokens.length ? tokens[i + 1] : undefined;
    const next2 = i + 2 < tokens.length ? tokens[i + 2] : undefined;

    // Pattern 1: `[local] function <Name>(` (ensure not `function a.<Name>` or `function a:<Name>`)
    if (
      tok.kind === "ident" &&
      TRACKED_CALLBACKS.has(tok.text) &&
      prev?.kind === "ident" &&
      prev.text === "function" &&
      next?.kind === "punct" &&
      next.text === "("
    ) {
      if (prev2?.kind === "ident" && prev2.text === "local") {
        localCallbacks.add(tok.text);
      } else {
        globalFunctions.add(tok.text);
        nonFunctionGlobals.delete(tok.text);
      }
      continue;
    }

    // Pattern 2: `local <Name> = ...`
    if (
      tok.kind === "ident" &&
      TRACKED_CALLBACKS.has(tok.text) &&
      prev?.kind === "ident" &&
      prev.text === "local" &&
      next?.kind === "punct" &&
      next.text === "="
    ) {
      localCallbacks.add(tok.text);
      continue;
    }

    // Pattern 3: `<Name> = <expr>` at statement level (not preceded by `.`, `:`, `local`, `=`, `,`)
    if (
      tok.kind === "ident" &&
      TRACKED_CALLBACKS.has(tok.text) &&
      next?.kind === "punct" &&
      next.text === "=" &&
      !(prev?.kind === "punct" && (prev.text === "." || prev.text === ":" || prev.text === ",")) &&
      !(prev?.kind === "ident" && prev.text === "local")
    ) {
      if (isNonFunctionLiteralStart(next2)) {
        globalFunctions.delete(tok.text);
        nonFunctionGlobals.add(tok.text);
      } else {
        globalFunctions.add(tok.text);
        nonFunctionGlobals.delete(tok.text);
      }
    }
  }

  // Only report `localOnlyCallbacks` for callbacks that have NO valid global definition
  const localOnlyCallbacks = new Set<string>();
  for (const name of localCallbacks) {
    if (!globalFunctions.has(name)) {
      localOnlyCallbacks.add(name);
    }
  }

  return { globalFunctions, nonFunctionGlobals, localOnlyCallbacks };
}

export interface EntryCallbackValidationOptions {
  packageType: TuiGamePackageType;
  saveGame: boolean;
  bestScoreEnable: boolean;
  entryDisplayPath: string;
  entrySpan: JsonSpan;
  locale: SupportedLocale;
}

/**
 * Validate required & conditional lifecycle callbacks in an entry Lua script
 * and emit diagnostics anchored at `entry` in `game.json` / `screensaver.json`.
 */
export function validateEntryScriptCallbacks(
  luaSource: string,
  options: EntryCallbackValidationOptions
): ManifestIssue[] {
  const { packageType, saveGame, bestScoreEnable, entryDisplayPath, entrySpan, locale } = options;
  const inspected = inspectEntryScriptCallbacks(luaSource);
  const issues: ManifestIssue[] = [];

  // 1. Check all 5 required lifecycle callbacks: Init, HandleEvent, Update, UpdateFrame, Render
  const missingRequired: string[] = [];
  const localOnlyRequired: string[] = [];
  const nonFuncRequired: string[] = [];

  for (const name of REQUIRED_LIFECYCLE_CALLBACKS) {
    if (inspected.globalFunctions.has(name)) {
      continue;
    }
    if (inspected.localOnlyCallbacks.has(name)) {
      localOnlyRequired.push(name);
    } else if (inspected.nonFunctionGlobals.has(name)) {
      nonFuncRequired.push(name);
    } else {
      missingRequired.push(name);
    }
  }

  if (missingRequired.length > 0) {
    issues.push({
      severity: "error",
      code: "entry-missing-callbacks",
      message: formatMessage(locale, "entryMissingCallbacks", {
        entry: entryDisplayPath,
        callbacks: missingRequired.join("、"),
      }),
      start: entrySpan.start,
      end: entrySpan.end,
    });
  }

  if (localOnlyRequired.length > 0) {
    issues.push({
      severity: "error",
      code: "entry-local-callbacks",
      message: formatMessage(locale, "entryLocalOnlyCallbacks", {
        entry: entryDisplayPath,
        callbacks: localOnlyRequired.join("、"),
      }),
      start: entrySpan.start,
      end: entrySpan.end,
    });
  }

  if (nonFuncRequired.length > 0) {
    issues.push({
      severity: "error",
      code: "entry-non-function-callbacks",
      message: formatMessage(locale, "entryNonFunctionCallbacks", {
        entry: entryDisplayPath,
        callbacks: nonFuncRequired.join("、"),
      }),
      start: entrySpan.start,
      end: entrySpan.end,
    });
  }

  // 2. Conditional save callbacks
  if (packageType === "game") {
    const hasSaveGame = inspected.globalFunctions.has("SaveGame");
    const hasSaveBest = inspected.globalFunctions.has("SaveBest");

    if (saveGame && !hasSaveGame) {
      if (inspected.localOnlyCallbacks.has("SaveGame")) {
        issues.push({
          severity: "error",
          code: "entry-local-callbacks",
          message: formatMessage(locale, "entryLocalOnlyCallbacks", {
            entry: entryDisplayPath,
            callbacks: "SaveGame",
          }),
          start: entrySpan.start,
          end: entrySpan.end,
        });
      } else if (inspected.nonFunctionGlobals.has("SaveGame")) {
        issues.push({
          severity: "error",
          code: "entry-non-function-callbacks",
          message: formatMessage(locale, "entryNonFunctionCallbacks", {
            entry: entryDisplayPath,
            callbacks: "SaveGame",
          }),
          start: entrySpan.start,
          end: entrySpan.end,
        });
      } else {
        issues.push({
          severity: "error",
          code: "entry-missing-save-game",
          message: formatMessage(locale, "entryMissingSaveGame", { entry: entryDisplayPath }),
          start: entrySpan.start,
          end: entrySpan.end,
        });
      }
    } else if (!saveGame && hasSaveGame) {
      issues.push({
        severity: "warning",
        code: "entry-unused-save-game",
        message: formatMessage(locale, "entryUnusedSaveGame", { entry: entryDisplayPath }),
        start: entrySpan.start,
        end: entrySpan.end,
      });
    }

    if (bestScoreEnable && !hasSaveBest) {
      if (inspected.localOnlyCallbacks.has("SaveBest")) {
        issues.push({
          severity: "error",
          code: "entry-local-callbacks",
          message: formatMessage(locale, "entryLocalOnlyCallbacks", {
            entry: entryDisplayPath,
            callbacks: "SaveBest",
          }),
          start: entrySpan.start,
          end: entrySpan.end,
        });
      } else if (inspected.nonFunctionGlobals.has("SaveBest")) {
        issues.push({
          severity: "error",
          code: "entry-non-function-callbacks",
          message: formatMessage(locale, "entryNonFunctionCallbacks", {
            entry: entryDisplayPath,
            callbacks: "SaveBest",
          }),
          start: entrySpan.start,
          end: entrySpan.end,
        });
      } else {
        issues.push({
          severity: "error",
          code: "entry-missing-save-best",
          message: formatMessage(locale, "entryMissingSaveBest", { entry: entryDisplayPath }),
          start: entrySpan.start,
          end: entrySpan.end,
        });
      }
    } else if (!bestScoreEnable && hasSaveBest) {
      issues.push({
        severity: "warning",
        code: "entry-unused-save-best",
        message: formatMessage(locale, "entryUnusedSaveBest", { entry: entryDisplayPath }),
        start: entrySpan.start,
        end: entrySpan.end,
      });
    }
  } else {
    // Screensaver does not support SaveGame / SaveBest
    const disallowed = GAME_SAVE_CALLBACKS.filter((name) => inspected.globalFunctions.has(name));
    if (disallowed.length > 0) {
      issues.push({
        severity: "warning",
        code: "entry-screensaver-disallowed-save",
        message: formatMessage(locale, "entryScreensaverDisallowedSave", {
          entry: entryDisplayPath,
          callbacks: disallowed.join("、"),
        }),
        start: entrySpan.start,
        end: entrySpan.end,
      });
    }
  }

  return issues;
}
