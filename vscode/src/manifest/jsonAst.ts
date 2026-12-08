export interface JsonSpan {
  start: number;
  end: number;
}

export interface JsonProperty {
  key: string;
  keySpan: JsonSpan;
  value: JsonNode;
}

export type JsonNode =
  | { kind: "object"; properties: JsonProperty[]; start: number; end: number }
  | { kind: "array"; elements: JsonNode[]; start: number; end: number }
  | { kind: "string"; value: string; start: number; end: number }
  | { kind: "number"; value: number; isInteger: boolean; start: number; end: number }
  | { kind: "boolean"; value: boolean; start: number; end: number }
  | { kind: "null"; value: null; start: number; end: number };

export interface JsonParseError {
  message: string;
  start: number;
  end: number;
}

export interface JsonParseResult {
  root?: JsonNode;
  error?: JsonParseError;
}

class JsonParser {
  private pos: number;
  private readonly len: number;

  constructor(private readonly text: string) {
    this.len = text.length;
    this.pos = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  }

  public parse(): JsonParseResult {
    try {
      this.skipWs();
      if (this.pos >= this.len) {
        return { error: { message: "文档内容为空", start: 0, end: 0 } };
      }
      const root = this.parseValue();
      this.skipWs();
      if (this.pos < this.len) {
        return {
          error: {
            message: `意外字符 "${this.text[this.pos]}"`,
            start: this.pos,
            end: Math.min(this.pos + 1, this.len),
          },
        };
      }
      return { root };
    } catch (err) {
      if (err instanceof SyntaxIssue) {
        return { error: { message: err.message, start: err.start, end: err.end } };
      }
      return { error: { message: String(err), start: this.pos, end: Math.min(this.pos + 1, this.len) } };
    }
  }

  private skipWs(): void {
    while (this.pos < this.len) {
      const ch = this.text.charCodeAt(this.pos);
      if (ch === 32 || ch === 9 || ch === 10 || ch === 13) {
        this.pos += 1;
      } else {
        break;
      }
    }
  }

  private parseValue(): JsonNode {
    this.skipWs();
    if (this.pos >= this.len) {
      throw new SyntaxIssue("预期 JSON 值", this.pos, this.pos);
    }
    const ch = this.text[this.pos];
    if (ch === "{") {
      return this.parseObject();
    }
    if (ch === "[") {
      return this.parseArray();
    }
    if (ch === '"') {
      return this.parseString();
    }
    if (ch === "-" || (ch >= "0" && ch <= "9")) {
      return this.parseNumber();
    }
    if (this.text.startsWith("true", this.pos)) {
      const start = this.pos;
      this.pos += 4;
      return { kind: "boolean", value: true, start, end: this.pos };
    }
    if (this.text.startsWith("false", this.pos)) {
      const start = this.pos;
      this.pos += 5;
      return { kind: "boolean", value: false, start, end: this.pos };
    }
    if (this.text.startsWith("null", this.pos)) {
      const start = this.pos;
      this.pos += 4;
      return { kind: "null", value: null, start, end: this.pos };
    }
    throw new SyntaxIssue(`无法解析的字符 "${ch}"`, this.pos, Math.min(this.pos + 1, this.len));
  }

  private parseObject(): JsonNode {
    const start = this.pos;
    this.pos += 1; // '{'
    const properties: JsonProperty[] = [];
    this.skipWs();
    if (this.pos < this.len && this.text[this.pos] === "}") {
      this.pos += 1;
      return { kind: "object", properties, start, end: this.pos };
    }
    while (true) {
      this.skipWs();
      if (this.pos >= this.len || this.text[this.pos] !== '"') {
        throw new SyntaxIssue("预期对象属性名字符串", this.pos, Math.min(this.pos + 1, this.len));
      }
      const keyNode = this.parseString();
      this.skipWs();
      if (this.pos >= this.len || this.text[this.pos] !== ":") {
        throw new SyntaxIssue("属性名后缺少 \":\"", this.pos, Math.min(this.pos + 1, this.len));
      }
      this.pos += 1;
      const value = this.parseValue();
      properties.push({
        key: keyNode.value,
        keySpan: { start: keyNode.start, end: keyNode.end },
        value,
      });
      this.skipWs();
      if (this.pos >= this.len) {
        throw new SyntaxIssue("对象缺少闭合 \"}\"", start, start + 1);
      }
      const sep = this.text[this.pos];
      if (sep === ",") {
        this.pos += 1;
        continue;
      }
      if (sep === "}") {
        this.pos += 1;
        return { kind: "object", properties, start, end: this.pos };
      }
      throw new SyntaxIssue(`预期 "," 或 "}"，实际为 "${sep}"`, this.pos, this.pos + 1);
    }
  }

  private parseArray(): JsonNode {
    const start = this.pos;
    this.pos += 1; // '['
    const elements: JsonNode[] = [];
    this.skipWs();
    if (this.pos < this.len && this.text[this.pos] === "]") {
      this.pos += 1;
      return { kind: "array", elements, start, end: this.pos };
    }
    while (true) {
      elements.push(this.parseValue());
      this.skipWs();
      if (this.pos >= this.len) {
        throw new SyntaxIssue("数组缺少闭合 \"]\"", start, start + 1);
      }
      const sep = this.text[this.pos];
      if (sep === ",") {
        this.pos += 1;
        continue;
      }
      if (sep === "]") {
        this.pos += 1;
        return { kind: "array", elements, start, end: this.pos };
      }
      throw new SyntaxIssue(`预期 "," 或 "]"，实际为 "${sep}"`, this.pos, this.pos + 1);
    }
  }

  private parseString(): Extract<JsonNode, { kind: "string" }> {
    const start = this.pos;
    this.pos += 1; // opening '"'
    while (this.pos < this.len) {
      const ch = this.text.charCodeAt(this.pos);
      if (ch === 34 /* " */) {
        this.pos += 1;
        const raw = this.text.slice(start, this.pos);
        try {
          const value = JSON.parse(raw) as string;
          return { kind: "string", value, start, end: this.pos };
        } catch {
          throw new SyntaxIssue("字符串转义序列无效", start, this.pos);
        }
      }
      if (ch === 92 /* \ */) {
        this.pos += 2;
        continue;
      }
      if (ch < 0x20) {
        throw new SyntaxIssue("字符串中包含未转义的控制字符", this.pos, this.pos + 1);
      }
      this.pos += 1;
    }
    throw new SyntaxIssue("字符串缺少闭合引号", start, this.len);
  }

  private parseNumber(): Extract<JsonNode, { kind: "number" }> {
    const start = this.pos;
    const slice = this.text.slice(start);
    const match = /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/.exec(slice);
    if (!match) {
      throw new SyntaxIssue("数值格式无效", start, Math.min(start + 1, this.len));
    }
    const raw = match[0];
    this.pos = start + raw.length;
    const value = Number(raw);
    if (!Number.isFinite(value)) {
      throw new SyntaxIssue("数值超出有限范围", start, this.pos);
    }
    const isInteger = !raw.includes(".") && !raw.includes("e") && !raw.includes("E") && Number.isSafeInteger(value);
    return { kind: "number", value, isInteger, start, end: this.pos };
  }
}

class SyntaxIssue extends Error {
  constructor(
    message: string,
    public readonly start: number,
    public readonly end: number
  ) {
    super(message);
  }
}

/** Parse JSON text into a position-tracked AST. */
export function parseJsonAst(text: string): JsonParseResult {
  return new JsonParser(text).parse();
}
