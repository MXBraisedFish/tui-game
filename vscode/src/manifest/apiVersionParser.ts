import { MessageKey } from "../i18n/locales/zh_cn";

export type ApiVersionValidationResult =
  | { ok: true }
  | { ok: false; reasonKey: MessageKey };

const MAX_U32 = 0xffffffff;
const MAX_NESTING = 64;

function isAsciiWhitespace(ch: string): boolean {
  return ch === " " || ch === "\t" || ch === "\n" || ch === "\r" || ch === "\f";
}

function trimAsciiStart(s: string): string {
  let i = 0;
  while (i < s.length && isAsciiWhitespace(s[i])) {
    i += 1;
  }
  return s.slice(i);
}

function trimAscii(s: string): string {
  let start = 0;
  let end = s.length;
  while (start < end && isAsciiWhitespace(s[start])) {
    start += 1;
  }
  while (end > start && isAsciiWhitespace(s[end - 1])) {
    end -= 1;
  }
  return s.slice(start, end);
}

class ApiVersionSyntaxParser {
  public rest: string;

  constructor(input: string) {
    this.rest = trimAscii(input);
  }

  public parseAnd(depth: number): ApiVersionValidationResult {
    const first = this.parseOr(depth);
    if (!first.ok) {
      return first;
    }
    while (true) {
      const trimmed = trimAsciiStart(this.rest);
      if (trimmed.length === this.rest.length || trimmed.length === 0 || trimmed.startsWith(")")) {
        this.rest = trimmed;
        return { ok: true };
      }
      this.rest = trimmed;
      const next = this.parseOr(depth);
      if (!next.ok) {
        return next;
      }
    }
  }

  private parseOr(depth: number): ApiVersionValidationResult {
    const first = this.parseAtom(depth);
    if (!first.ok) {
      return first;
    }
    while (true) {
      const trimmed = trimAsciiStart(this.rest);
      if (!trimmed.startsWith("||")) {
        break;
      }
      this.rest = trimAsciiStart(trimmed.slice(2));
      const rhs = this.parseAtom(depth);
      if (!rhs.ok) {
        return rhs;
      }
    }
    return { ok: true };
  }

  private parseAtom(depth: number): ApiVersionValidationResult {
    if (this.rest.startsWith("(")) {
      if (depth >= MAX_NESTING) {
        return { ok: false, reasonKey: "apiVersionMaxDepth" };
      }
      this.rest = trimAsciiStart(this.rest.slice(1));
      const inner = this.parseAnd(depth + 1);
      if (!inner.ok) {
        return inner;
      }
      if (!this.rest.startsWith(")")) {
        return { ok: false, reasonKey: "apiVersionMissingCloseParen" };
      }
      this.rest = this.rest.slice(1);
      return { ok: true };
    }

    let end = this.rest.length;
    for (let i = 0; i < this.rest.length; i += 1) {
      const ch = this.rest[i];
      if (isAsciiWhitespace(ch) || ch === "(" || ch === ")" || ch === "|") {
        end = i;
        break;
      }
    }
    const token = this.rest.slice(0, end);
    this.rest = this.rest.slice(end);
    return this.validateToken(token);
  }

  private validateToken(token: string): ApiVersionValidationResult {
    let opEnd = -1;
    for (let i = 0; i < token.length; i += 1) {
      const ch = token[i];
      if ((ch >= "0" && ch <= "9") || ch === "*") {
        opEnd = i;
        break;
      }
    }
    if (opEnd === -1) {
      return { ok: false, reasonKey: "apiVersionExpectedVersion" };
    }

    const operator = token.slice(0, opEnd);
    const literal = token.slice(opEnd);

    let hasWildcard = false;
    if (literal === "*") {
      hasWildcard = true;
    } else {
      const dotIdx = literal.indexOf(".");
      if (dotIdx === -1) {
        return { ok: false, reasonKey: "apiVersionExpectedMajorMinor" };
      }
      const majorStr = literal.slice(0, dotIdx);
      const minorStr = literal.slice(dotIdx + 1);
      const majorRes = parseComponent(majorStr);
      if (!majorRes.ok) {
        return majorRes;
      }
      const minorRes = parseComponent(minorStr);
      if (!minorRes.ok) {
        return minorRes;
      }
      hasWildcard = majorRes.wildcard || minorRes.wildcard;
    }

    if (operator === "" || operator === "=" || operator === "!=") {
      return { ok: true };
    }
    if (
      operator === ">" ||
      operator === ">=" ||
      operator === "<" ||
      operator === "<=" ||
      operator === "^" ||
      operator === "~"
    ) {
      if (hasWildcard) {
        return { ok: false, reasonKey: "apiVersionWildcardOperator" };
      }
      return { ok: true };
    }
    return { ok: false, reasonKey: "apiVersionInvalidOperator" };
  }
}

function parseComponent(
  component: string
): { ok: true; wildcard: boolean } | { ok: false; reasonKey: MessageKey } {
  if (component === "*") {
    return { ok: true, wildcard: true };
  }
  if (component.length === 0 || !/^\d+$/.test(component)) {
    return { ok: false, reasonKey: "apiVersionInvalidComponent" };
  }
  const value = Number(component);
  if (!Number.isSafeInteger(value) || value < 0 || value > MAX_U32) {
    return { ok: false, reasonKey: "apiVersionOutOfRange" };
  }
  return { ok: true, wildcard: false };
}

/**
 * Validate `package.json`'s `api_version` range expression against the exact engine grammar
 * (`crates/core/version/src/api.rs` & `format/PACKAGE_*.md`).
 */
export function validateApiVersionExpression(input: string): ApiVersionValidationResult {
  if (trimAscii(input).length === 0) {
    return { ok: false, reasonKey: "apiVersionEmpty" };
  }
  const parser = new ApiVersionSyntaxParser(input);
  const res = parser.parseAnd(0);
  if (!res.ok) {
    return res;
  }
  if (parser.rest.length > 0) {
    return { ok: false, reasonKey: "apiVersionUnexpectedToken" };
  }
  return { ok: true };
}
