import { TuiGamePackageType } from "../core/projectDetector";
import { SupportedLocale, formatMessage } from "../i18n";
import { getPhysicalKeyCodeInfo } from "../manifest/keyCodes";
import { ActionSummary } from "../manifest/manifestIntellisense";
import { decodeLuaShortString } from "../paths/luaPathScanner";
import {
  EventDataFieldSpec,
  EVENT_TYPE_SCHEMAS,
  getEventTypeSchema,
  isEventSupportedInScreensaver,
} from "./luaEventDataSpec";

export interface EventTypeDiagnostic {
  readonly code: string;
  readonly eventType: string;
  readonly message: string;
  readonly start: number;
  readonly end: number;
}

export type EventDataCompletionContext =
  | {
      readonly kind: "field";
      readonly eventTypes: readonly string[];
      readonly replaceStart: number;
      readonly replaceEnd: number;
    }
  | {
      readonly kind: "fieldValue";
      readonly eventTypes: readonly string[];
      readonly fieldName: string;
      readonly inString: boolean;
      readonly replaceStart: number;
      readonly replaceEnd: number;
    };

export interface EventDataHoverResult {
  readonly markdown: string;
  readonly start: number;
  readonly end: number;
}

interface EvToken {
  readonly kind: "ident" | "string" | "op" | "punct" | "other";
  readonly text: string;
  readonly value?: string;
  readonly start: number;
  readonly end: number;
  readonly contentStart?: number;
  readonly contentEnd?: number;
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
  let eq = 0;
  while (pos < source.length && source.charCodeAt(pos) === 61 /* = */) {
    eq += 1;
    pos += 1;
  }
  return pos < source.length && source.charCodeAt(pos) === 91 /* [ */ ? eq : -1;
}

function tokenizeLua(source: string): EvToken[] {
  const tokens: EvToken[] = [];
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

    // Short string
    if (ch === 34 || ch === 39) {
      const quote = ch;
      const start = i;
      i += 1;
      const contentStart = i;
      let closed = false;
      while (i < len) {
        const c = source.charCodeAt(i);
        if (c === 92 /* \ */) {
          i += i + 1 < len ? 2 : 1;
          continue;
        }
        if (c === quote) {
          closed = true;
          const contentEnd = i;
          i += 1;
          tokens.push({
            kind: "string",
            text: source.slice(start, i),
            value: decodeLuaShortString(source.slice(contentStart, contentEnd)),
            start,
            end: i,
            contentStart,
            contentEnd,
          });
          break;
        }
        if (c === 10 || c === 13) {
          break;
        }
        i += 1;
      }
      if (!closed) {
        tokens.push({
          kind: "string",
          text: source.slice(start, i),
          value: decodeLuaShortString(source.slice(contentStart, i)),
          start,
          end: i,
          contentStart,
          contentEnd: i,
          unclosed: true,
        });
      }
      continue;
    }

    // Long string
    if (ch === 91) {
      const eq = matchLongBracketOpen(source, i);
      if (eq >= 0) {
        const start = i;
        const contentStart = start + eq + 2;
        const closeSeq = `]${"=".repeat(eq)}]`;
        const closeIdx = source.indexOf(closeSeq, contentStart);
        if (closeIdx >= 0) {
          i = closeIdx + closeSeq.length;
          tokens.push({
            kind: "string",
            text: source.slice(start, i),
            value: source.slice(contentStart, closeIdx),
            start,
            end: i,
            contentStart,
            contentEnd: closeIdx,
          });
        } else {
          i = len;
          tokens.push({
            kind: "string",
            text: source.slice(start, len),
            value: source.slice(contentStart, len),
            start,
            end: len,
            contentStart,
            contentEnd: len,
            unclosed: true,
          });
        }
        continue;
      }
    }

    // Identifiers / keywords
    if (isIdentStart(ch)) {
      const start = i;
      i += 1;
      while (i < len && isIdentPart(source.charCodeAt(i))) {
        i += 1;
      }
      tokens.push({ kind: "ident", text: source.slice(start, i), start, end: i });
      continue;
    }

    // Two-character comparison operators `==`, `~=`
    if ((ch === 61 /* = */ || ch === 126 /* ~ */) && i + 1 < len && source.charCodeAt(i + 1) === 61) {
      tokens.push({ kind: "op", text: source.slice(i, i + 2), start: i, end: i + 2 });
      i += 2;
      continue;
    }

    if (ch === 61 /* = */) {
      tokens.push({ kind: "op", text: "=", start: i, end: i + 1 });
      i += 1;
      continue;
    }

    if (ch === 46 /* . */ || ch === 40 || ch === 41 || ch === 44 || ch === 58) {
      tokens.push({ kind: "punct", text: source[i], start: i, end: i + 1 });
      i += 1;
      continue;
    }

    tokens.push({ kind: "other", text: source[i], start: i, end: i + 1 });
    i += 1;
  }

  return tokens;
}

interface NarrowingMap {
  /** Maps event variable name -> list of narrowed event type names. */
  eventVars: Map<string, string[]>;
  /** Maps local alias variable name -> source event variable name (from `local d = ev.data`). */
  dataAliases: Map<string, string>;
}

interface ScopeFrame {
  kind: "if" | "function" | "loop" | "do" | "repeat";
  /** For `if` frames: current branch narrowing (`if`/`elseif`), cleared on `else`. */
  branchNarrow: Map<string, string[]>;
  /** For `if` frames: `var.type ~= "X"` condition (promoted to parent scope if body immediately returns). */
  negatedGuard?: { varName: string; eventTypes: string[] };
  /** True if the `if` branch body starts with `return` (single-statement early-return guard). */
  branchStartsWithReturn?: boolean;
  /** Persistent narrowings active for the remainder of this block (from early-return guards). */
  persistentNarrow: Map<string, string[]>;
  /** `local alias = ev.data` bindings in this block. */
  dataAliases: Map<string, string>;
}

function createFrame(kind: ScopeFrame["kind"]): ScopeFrame {
  return {
    kind,
    branchNarrow: new Map<string, string[]>(),
    persistentNarrow: new Map<string, string[]>(),
    dataAliases: new Map<string, string>(),
  };
}

interface ConditionAnalysis {
  readonly eqChecks: Map<string, string[]>;
  readonly neqChecks: Map<string, string[]>;
}

/**
 * Extract `<var>.type == "<eventType>"` (and `~=`) comparisons from a condition token slice.
 */
function analyzeConditionTokens(condTokens: readonly EvToken[]): ConditionAnalysis {
  const eqChecks = new Map<string, string[]>();
  const neqChecks = new Map<string, string[]>();

  const record = (map: Map<string, string[]>, varName: string, evType: string): void => {
    if (!EVENT_TYPE_SCHEMAS[evType]) {
      return;
    }
    const existing = map.get(varName) ?? [];
    if (!existing.includes(evType)) {
      existing.push(evType);
      map.set(varName, existing);
    }
  };

  for (let i = 0; i < condTokens.length; i += 1) {
    const tok = condTokens[i];
    if (tok.kind !== "op" || (tok.text !== "==" && tok.text !== "~=")) {
      continue;
    }
    const target = tok.text === "==" ? eqChecks : neqChecks;

    // Pattern A: `<var>.type == "<eventType>"`
    const rhsVal = i + 1 < condTokens.length ? condTokens[i + 1].value : undefined;
    if (
      i >= 3 &&
      i + 1 < condTokens.length &&
      condTokens[i - 3].kind === "ident" &&
      condTokens[i - 2].kind === "punct" &&
      condTokens[i - 2].text === "." &&
      condTokens[i - 1].kind === "ident" &&
      condTokens[i - 1].text === "type" &&
      condTokens[i + 1].kind === "string" &&
      !condTokens[i + 1].unclosed &&
      rhsVal !== undefined
    ) {
      record(target, condTokens[i - 3].text, rhsVal);
      continue;
    }

    // Pattern B: `"<eventType>" == <var>.type`
    const lhsVal = i >= 1 ? condTokens[i - 1].value : undefined;
    if (
      i >= 1 &&
      i + 3 < condTokens.length &&
      condTokens[i - 1].kind === "string" &&
      !condTokens[i - 1].unclosed &&
      lhsVal !== undefined &&
      condTokens[i + 1].kind === "ident" &&
      condTokens[i + 2].kind === "punct" &&
      condTokens[i + 2].text === "." &&
      condTokens[i + 3].kind === "ident" &&
      condTokens[i + 3].text === "type"
    ) {
      record(target, condTokens[i + 1].text, lhsVal);
    }
  }

  return { eqChecks, neqChecks };
}

/**
 * Compute active event-type narrowings and `data` aliases at `offset` in a Lua document.
 */
export function computeActiveEventNarrowing(source: string, offset: number): NarrowingMap {
  const tokens = tokenizeLua(source);
  const stack: ScopeFrame[] = [createFrame("do")];

  let i = 0;
  while (i < tokens.length && tokens[i].start < offset) {
    const tok = tokens[i];

    if (tok.kind === "ident") {
      if (tok.text === "function") {
        stack.push(createFrame("function"));
        i += 1;
        continue;
      }

      if (tok.text === "for" || tok.text === "while") {
        stack.push(createFrame("loop"));
        // Skip header up to `do` so `do` does not push a second frame
        let j = i + 1;
        while (j < tokens.length && tokens[j].start < offset) {
          if (tokens[j].kind === "ident" && tokens[j].text === "do") {
            j += 1;
            break;
          }
          j += 1;
        }
        i = j;
        continue;
      }

      if (tok.text === "do") {
        stack.push(createFrame("do"));
        i += 1;
        continue;
      }

      if (tok.text === "repeat") {
        stack.push(createFrame("repeat"));
        i += 1;
        continue;
      }

      if (tok.text === "until") {
        for (let k = stack.length - 1; k >= 1; k -= 1) {
          if (stack[k].kind === "repeat") {
            stack.splice(k);
            break;
          }
        }
        i += 1;
        continue;
      }

      if (tok.text === "if" || tok.text === "elseif") {
        // Collect condition tokens up to `then` or `offset`
        const condTokens: EvToken[] = [];
        let j = i + 1;
        let hitThen = false;
        while (j < tokens.length && tokens[j].start < offset) {
          if (tokens[j].kind === "ident" && tokens[j].text === "then") {
            hitThen = true;
            break;
          }
          condTokens.push(tokens[j]);
          j += 1;
        }

        const analysis = analyzeConditionTokens(condTokens);
        let frame: ScopeFrame;
        if (tok.text === "if") {
          frame = createFrame("if");
          stack.push(frame);
        } else {
          // Reuse top `if` frame
          const top = stack[stack.length - 1];
          frame = top && top.kind === "if" ? top : createFrame("if");
          if (frame !== top) {
            stack.push(frame);
          }
          frame.branchNarrow.clear();
          frame.dataAliases.clear();
          frame.negatedGuard = undefined;
          frame.branchStartsWithReturn = false;
        }

        for (const [varName, types] of analysis.eqChecks.entries()) {
          frame.branchNarrow.set(varName, types);
        }

        // Record single-var negated guard (`if ev.type ~= "action" then return end`)
        if (analysis.neqChecks.size === 1 && analysis.eqChecks.size === 0) {
          const [[varName, types]] = [...analysis.neqChecks.entries()];
          frame.negatedGuard = { varName, eventTypes: types };
        }

        if (hitThen) {
          // Check if the statement right after `then` is `return`
          if (j + 1 < tokens.length && tokens[j + 1].kind === "ident" && tokens[j + 1].text === "return") {
            frame.branchStartsWithReturn = true;
          }
          i = j + 1;
        } else {
          // Cursor is inside the condition itself — `branchNarrow` already captures preceding `ev.type == "X" and ...`!
          i = j;
        }
        continue;
      }

      if (tok.text === "else") {
        const top = stack[stack.length - 1];
        if (top && top.kind === "if") {
          top.branchNarrow.clear();
          top.dataAliases.clear();
          // In `if ev.type ~= "X" then ... else ... end`, the `else` branch narrows to `"X"`!
          if (top.negatedGuard) {
            top.branchNarrow.set(top.negatedGuard.varName, top.negatedGuard.eventTypes);
          }
          top.negatedGuard = undefined;
          top.branchStartsWithReturn = false;
        }
        i += 1;
        continue;
      }

      if (tok.text === "end") {
        if (stack.length > 1) {
          const popped = stack.pop()!;
          // Promote early-return guard `if ev.type ~= "X" then return end` to parent block!
          if (popped.kind === "if" && popped.negatedGuard && popped.branchStartsWithReturn) {
            const parent = stack[stack.length - 1];
            parent.persistentNarrow.set(popped.negatedGuard.varName, popped.negatedGuard.eventTypes);
          }
        }
        i += 1;
        continue;
      }

      // Detect `local <alias> = <var>.data`
      if (
        tok.text === "local" &&
        i + 5 < tokens.length &&
        tokens[i + 1].kind === "ident" &&
        tokens[i + 2].kind === "op" &&
        tokens[i + 2].text === "=" &&
        tokens[i + 3].kind === "ident" &&
        tokens[i + 4].kind === "punct" &&
        tokens[i + 4].text === "." &&
        tokens[i + 5].kind === "ident" &&
        tokens[i + 5].text === "data" &&
        tokens[i + 5].end <= offset
      ) {
        const aliasName = tokens[i + 1].text;
        const evVarName = tokens[i + 3].text;
        stack[stack.length - 1].dataAliases.set(aliasName, evVarName);
        i += 6;
        continue;
      }
    }

    i += 1;
  }

  const eventVars = new Map<string, string[]>();
  const dataAliases = new Map<string, string>();
  for (const frame of stack) {
    for (const [k, v] of frame.persistentNarrow.entries()) {
      eventVars.set(k, v);
    }
    for (const [k, v] of frame.branchNarrow.entries()) {
      eventVars.set(k, v);
    }
    for (const [alias, evVar] of frame.dataAliases.entries()) {
      dataAliases.set(alias, evVar);
    }
  }

  return { eventVars, dataAliases };
}

function resolveEventTypesForTarget(
  narrowing: NarrowingMap,
  targetChain: readonly string[]
): readonly string[] | undefined {
  // Pattern 1: `<evVar>.data`
  if (targetChain.length === 2 && targetChain[1] === "data") {
    return narrowing.eventVars.get(targetChain[0]);
  }
  // Pattern 2: `<dataAlias>` (where `local <dataAlias> = <evVar>.data`)
  if (targetChain.length === 1) {
    const evVar = narrowing.dataAliases.get(targetChain[0]);
    if (evVar) {
      return narrowing.eventVars.get(evVar);
    }
  }
  return undefined;
}

/**
 * Detect whether the cursor at `offset` is completing an `event.data.<field>` name
 * or a compared value `event.data.<field> == "..."`.
 *
 * When `packageType === "screensaver"`, game-only event types are filtered out.
 */
export function findEventDataCompletionContext(
  source: string,
  offset: number,
  packageType?: TuiGamePackageType
): EventDataCompletionContext | undefined {
  const narrowing = computeActiveEventNarrowing(source, offset);
  if (narrowing.eventVars.size === 0) {
    return undefined;
  }

  const filterForPackage = (types: readonly string[] | undefined): readonly string[] | undefined => {
    if (!types) return undefined;
    if (packageType !== "screensaver") return types;
    const allowed = types.filter((t) => isEventSupportedInScreensaver(t));
    return allowed.length > 0 ? allowed : undefined;
  };

  const lineStart = source.lastIndexOf("\n", Math.max(0, offset - 1)) + 1;
  const lineEndIdx = source.indexOf("\n", offset);
  const lineEnd = lineEndIdx >= 0 ? lineEndIdx : source.length;
  const beforeCursor = source.slice(lineStart, offset);
  const afterCursor = source.slice(offset, lineEnd);

  // Case 1: Value completion for `<ev>.data.<field> == "<prefix>` or `<alias>.<field> == "<prefix>`
  const valueStrMatch =
    /(?:([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*data|([A-Za-z_][A-Za-z0-9_]*))\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*(?:==|~=)\s*(["'])([^"']*)$/.exec(
      beforeCursor
    );
  if (valueStrMatch) {
    const evVar = valueStrMatch[1];
    const aliasVar = valueStrMatch[2];
    const fieldName = valueStrMatch[3];
    const quote = valueStrMatch[4];
    const prefix = valueStrMatch[5];
    const eventTypes = filterForPackage(
      evVar
        ? resolveEventTypesForTarget(narrowing, [evVar, "data"])
        : resolveEventTypesForTarget(narrowing, [aliasVar])
    );
    if (eventTypes && eventTypes.length > 0) {
      const replaceStart = offset - prefix.length;
      const closeInAfter = afterCursor.indexOf(quote);
      const replaceEnd = closeInAfter >= 0 ? offset + closeInAfter : offset;
      return {
        kind: "fieldValue",
        eventTypes,
        fieldName,
        inString: true,
        replaceStart,
        replaceEnd,
      };
    }
  }

  // Case 1b: Unquoted value completion (e.g. `event.data.code == |` or `event.data.kind == |`)
  const valueBareMatch =
    /(?:([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*data|([A-Za-z_][A-Za-z0-9_]*))\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*(?:==|~=)\s*([0-9A-Za-z_]*)$/.exec(
      beforeCursor
    );
  if (valueBareMatch) {
    const evVar = valueBareMatch[1];
    const aliasVar = valueBareMatch[2];
    const fieldName = valueBareMatch[3];
    const prefix = valueBareMatch[4];
    const eventTypes = filterForPackage(
      evVar
        ? resolveEventTypesForTarget(narrowing, [evVar, "data"])
        : resolveEventTypesForTarget(narrowing, [aliasVar])
    );
    if (eventTypes && eventTypes.length > 0) {
      return {
        kind: "fieldValue",
        eventTypes,
        fieldName,
        inString: false,
        replaceStart: offset - prefix.length,
        replaceEnd: offset,
      };
    }
  }

  // Case 2: Field name completion for `<ev>.data.<prefix>` or `<alias>.<prefix>`
  const fieldMatch =
    /(?:([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*data|([A-Za-z_][A-Za-z0-9_]*))\s*\.\s*([A-Za-z0-9_]*)$/.exec(
      beforeCursor
    );
  if (fieldMatch) {
    const evVar = fieldMatch[1];
    const aliasVar = fieldMatch[2];
    const prefix = fieldMatch[3];
    const eventTypes = filterForPackage(
      evVar
        ? resolveEventTypesForTarget(narrowing, [evVar, "data"])
        : resolveEventTypesForTarget(narrowing, [aliasVar])
    );
    if (eventTypes && eventTypes.length > 0) {
      const identTail = /^[A-Za-z0-9_]*/.exec(afterCursor)?.[0] ?? "";
      return {
        kind: "field",
        eventTypes,
        replaceStart: offset - prefix.length,
        replaceEnd: offset + identTail.length,
      };
    }
  }

  return undefined;
}

/** Collect merged field definitions for one or more narrowed event types. */
export function collectFieldsForEventTypes(
  eventTypes: readonly string[]
): { field: EventDataFieldSpec; eventTypes: string[] }[] {
  const byName = new Map<string, { field: EventDataFieldSpec; eventTypes: string[] }>();
  for (const evType of eventTypes) {
    const schema = getEventTypeSchema(evType);
    if (!schema) continue;
    for (const field of schema.fields) {
      const existing = byName.get(field.name);
      if (existing) {
        if (!existing.eventTypes.includes(evType)) {
          existing.eventTypes.push(evType);
        }
      } else {
        byName.set(field.name, { field, eventTypes: [evType] });
      }
    }
  }
  return [...byName.values()];
}

export function formatEventFieldMarkdown(
  field: EventDataFieldSpec,
  eventTypes: readonly string[]
): string {
  const scopeTag = eventTypes.map((t) => `\`"${t}"\``).join(" / ");
  const lines: string[] = [
    `**\`event.data.${field.name}\`** (\`${field.type}\`)`,
    "",
    `所属事件类型：${scopeTag}`,
    "",
    field.description,
  ];
  if (field.enumValues && field.enumValues.length > 0) {
    lines.push("", "**可选值：**");
    for (const item of field.enumValues) {
      lines.push(`- \`${JSON.stringify(item.value)}\` — ${item.description}`);
    }
  }
  return lines.join("\n");
}

/**
 * Scan `<var>.type == "<eventType>"` (and `~=`) comparisons in a `screensaver` script
 * and report warnings for game-only event types that will never be dispatched.
 */
export function findEventTypeComparisonIssues(
  source: string,
  packageType: TuiGamePackageType | undefined,
  locale: SupportedLocale
): EventTypeDiagnostic[] {
  if (packageType !== "screensaver") {
    return [];
  }

  const tokens = tokenizeLua(source);
  const issues: EventTypeDiagnostic[] = [];

  for (let i = 0; i < tokens.length; i += 1) {
    const tok = tokens[i];
    if (tok.kind !== "op" || (tok.text !== "==" && tok.text !== "~=")) {
      continue;
    }

    // Pattern A: `<var>.type == "<eventType>"`
    const rhsTok = i + 1 < tokens.length ? tokens[i + 1] : undefined;
    if (
      i >= 3 &&
      rhsTok &&
      tokens[i - 3].kind === "ident" &&
      tokens[i - 2].kind === "punct" &&
      tokens[i - 2].text === "." &&
      tokens[i - 1].kind === "ident" &&
      tokens[i - 1].text === "type" &&
      rhsTok.kind === "string" &&
      !rhsTok.unclosed &&
      rhsTok.value !== undefined
    ) {
      const schema = getEventTypeSchema(rhsTok.value);
      if (schema && !schema.screensaverSupported) {
        issues.push({
          code: "event-game-only-in-screensaver",
          eventType: rhsTok.value,
          message: formatMessage(locale, "eventGameOnlyInScreensaver", {
            eventType: rhsTok.value,
          }),
          start: rhsTok.start,
          end: rhsTok.end,
        });
      }
      continue;
    }

    // Pattern B: `"<eventType>" == <var>.type`
    const lhsTok = i >= 1 ? tokens[i - 1] : undefined;
    if (
      lhsTok &&
      i + 3 < tokens.length &&
      lhsTok.kind === "string" &&
      !lhsTok.unclosed &&
      lhsTok.value !== undefined &&
      tokens[i + 1].kind === "ident" &&
      tokens[i + 2].kind === "punct" &&
      tokens[i + 2].text === "." &&
      tokens[i + 3].kind === "ident" &&
      tokens[i + 3].text === "type"
    ) {
      const schema = getEventTypeSchema(lhsTok.value);
      if (schema && !schema.screensaverSupported) {
        issues.push({
          code: "event-game-only-in-screensaver",
          eventType: lhsTok.value,
          message: formatMessage(locale, "eventGameOnlyInScreensaver", {
            eventType: lhsTok.value,
          }),
          start: lhsTok.start,
          end: lhsTok.end,
        });
      }
    }
  }

  return issues;
}

/**
 * Resolve hover documentation for `event.type == "<type>"`, `event.data.<field>`,
 * or compared enum / action / key string inside a narrowed `event.type` branch.
 */
export function resolveEventDataHover(
  source: string,
  offset: number,
  actionSummaries?: readonly ActionSummary[],
  packageType?: TuiGamePackageType
): EventDataHoverResult | undefined {
  const tokens = tokenizeLua(source);
  const idx = tokens.findIndex((t) => offset >= t.start && offset <= t.end);
  if (idx < 0) {
    return undefined;
  }
  const tok = tokens[idx];

  // Case 0: Hovering `"<eventType>"` in `<ev>.type == "<eventType>"` or `"<eventType>" == <ev>.type`
  if (tok.kind === "string" && !tok.unclosed && tok.value !== undefined) {
    const isRhsOfTypeCmp =
      idx >= 4 &&
      tokens[idx - 1].kind === "op" &&
      (tokens[idx - 1].text === "==" || tokens[idx - 1].text === "~=") &&
      tokens[idx - 2].kind === "ident" &&
      tokens[idx - 2].text === "type" &&
      tokens[idx - 3].kind === "punct" &&
      tokens[idx - 3].text === "." &&
      tokens[idx - 4].kind === "ident";
    const isLhsOfTypeCmp =
      idx + 4 < tokens.length &&
      tokens[idx + 1].kind === "op" &&
      (tokens[idx + 1].text === "==" || tokens[idx + 1].text === "~=") &&
      tokens[idx + 2].kind === "ident" &&
      tokens[idx + 3].kind === "punct" &&
      tokens[idx + 3].text === "." &&
      tokens[idx + 4].kind === "ident" &&
      tokens[idx + 4].text === "type";

    if (isRhsOfTypeCmp || isLhsOfTypeCmp) {
      const schema = getEventTypeSchema(tok.value);
      if (schema) {
        const sessionLabel = schema.screensaverSupported
          ? "游戏会话 / 屏保会话"
          : "仅游戏会话";
        const lines: string[] = [
          `**事件 \`"${schema.type}"\`**（接收会话：${sessionLabel}）`,
          "",
          schema.summary,
        ];
        if (packageType === "screensaver" && !schema.screensaverSupported) {
          lines.push("", `> **注意**：当前为屏保包，运行时不会收到 \`"${schema.type}"\` 事件。`);
        }
        return { markdown: lines.join("\n"), start: tok.start, end: tok.end };
      }
    }
  }

  const narrowing = computeActiveEventNarrowing(source, offset);
  if (narrowing.eventVars.size === 0) {
    return undefined;
  }

  // Case 1: Hovering `<field>` in `<ev>.data.<field>` or `<alias>.<field>`
  if (tok.kind === "ident" && idx >= 2 && tokens[idx - 1].kind === "punct" && tokens[idx - 1].text === ".") {
    let eventTypes: readonly string[] | undefined;
    if (
      idx >= 4 &&
      tokens[idx - 2].kind === "ident" &&
      tokens[idx - 2].text === "data" &&
      tokens[idx - 3].kind === "punct" &&
      tokens[idx - 3].text === "." &&
      tokens[idx - 4].kind === "ident"
    ) {
      eventTypes = resolveEventTypesForTarget(narrowing, [tokens[idx - 4].text, "data"]);
    } else if (tokens[idx - 2].kind === "ident") {
      eventTypes = resolveEventTypesForTarget(narrowing, [tokens[idx - 2].text]);
    }

    if (eventTypes && eventTypes.length > 0) {
      const fields = collectFieldsForEventTypes(eventTypes);
      const matched = fields.find((entry) => entry.field.name === tok.text);
      if (matched) {
        return {
          markdown: formatEventFieldMarkdown(matched.field, matched.eventTypes),
          start: tok.start,
          end: tok.end,
        };
      }
    }
  }

  // Case 2: Hovering a string literal in `<ev>.data.<field> == "<value>"`
  if (
    tok.kind === "string" &&
    !tok.unclosed &&
    tok.value !== undefined &&
    idx >= 4 &&
    tokens[idx - 1].kind === "op" &&
    (tokens[idx - 1].text === "==" || tokens[idx - 1].text === "~=") &&
    tokens[idx - 2].kind === "ident" &&
    tokens[idx - 3].kind === "punct" &&
    tokens[idx - 3].text === "."
  ) {
    const fieldName = tokens[idx - 2].text;
    let eventTypes: readonly string[] | undefined;
    if (
      idx >= 6 &&
      tokens[idx - 4].kind === "ident" &&
      tokens[idx - 4].text === "data" &&
      tokens[idx - 5].kind === "punct" &&
      tokens[idx - 5].text === "." &&
      tokens[idx - 6].kind === "ident"
    ) {
      eventTypes = resolveEventTypesForTarget(narrowing, [tokens[idx - 6].text, "data"]);
    } else if (tokens[idx - 4].kind === "ident") {
      eventTypes = resolveEventTypesForTarget(narrowing, [tokens[idx - 4].text]);
    }

    if (eventTypes && eventTypes.length > 0) {
      const fields = collectFieldsForEventTypes(eventTypes);
      const matched = fields.find((entry) => entry.field.name === fieldName);
      if (matched) {
        if (matched.field.dynamicKind === "actionId" && actionSummaries) {
          const act = actionSummaries.find((a) => a.id === tok.value);
          if (act) {
            const keysLine = act.keysPreview ? `\n\n默认按键：\`${act.keysPreview}\`` : "";
            return {
              markdown: `**游戏动作 \`${act.id}\`**（\`actions.json\`）\n\n${act.description || "已定义的动作"}${keysLine}`,
              start: tok.start,
              end: tok.end,
            };
          }
        }
        if (matched.field.dynamicKind === "keyCode") {
          const keyInfo = getPhysicalKeyCodeInfo(tok.value);
          if (keyInfo) {
            return {
              markdown: `**物理键码 \`${keyInfo.code}\`**（${keyInfo.group}）\n\n${keyInfo.description}`,
              start: tok.start,
              end: tok.end,
            };
          }
        }
        const enumOpt = matched.field.enumValues?.find((e) => e.value === tok.value);
        if (enumOpt) {
          return {
            markdown: `**\`event.data.${fieldName} == ${JSON.stringify(enumOpt.value)}\`**\n\n${enumOpt.description}`,
            start: tok.start,
            end: tok.end,
          };
        }
      }
    }
  }

  return undefined;
}
