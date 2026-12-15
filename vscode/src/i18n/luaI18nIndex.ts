import * as fs from "node:fs";
import * as path from "node:path";
import { TuiGamePackageType } from "../core/projectDetector";
import { parseJsonAst } from "../manifest/jsonAst";
import { decodeLuaShortString } from "../paths/luaPathScanner";
import { SupportedLocale, formatMessage } from "./index";

export interface I18nKeyLocation {
  readonly value: string;
  readonly filePath: string;
  /** 0-based line number of the key in the JSON file. */
  readonly line: number;
  /** 0-based column number of the key in the JSON file. */
  readonly character: number;
}

export interface I18nNamespaceLangFile {
  readonly language: string;
  readonly filePath: string;
  readonly keys: ReadonlyMap<string, I18nKeyLocation>;
}

export interface LuaI18nIndex {
  readonly languages: readonly string[];
  /** `namespace -> (lang -> I18nNamespaceLangFile)` */
  readonly namespaces: ReadonlyMap<string, ReadonlyMap<string, I18nNamespaceLangFile>>;
}

export interface LuaStringArg {
  readonly value: string;
  readonly literalStart: number;
  readonly literalEnd: number;
  readonly contentStart: number;
  readonly contentEnd: number;
}

export interface LuaI18nCall {
  readonly namespaceArg?: LuaStringArg;
  readonly keyArg?: LuaStringArg;
}

export interface LuaI18nCompletionContext {
  readonly argIndex: 0 | 1;
  readonly namespaceValue?: string;
  readonly replaceStart: number;
  readonly replaceEnd: number;
}

export interface LuaI18nIssue {
  readonly code: string;
  readonly message: string;
  readonly start: number;
  readonly end: number;
}

export interface LuaI18nHoverResult {
  readonly markdown: string;
  readonly start: number;
  readonly end: number;
}

export interface LuaI18nLink {
  readonly start: number;
  readonly end: number;
  readonly filePath: string;
  readonly line: number;
  readonly character: number;
  readonly tooltip: string;
}

function offsetToLineChar(text: string, offset: number): { line: number; character: number } {
  const clamped = Math.max(0, Math.min(offset, text.length));
  let line = 0;
  let lastLineStart = 0;
  for (let i = 0; i < clamped; i += 1) {
    if (text.charCodeAt(i) === 10 /* \n */) {
      line += 1;
      lastLineStart = i + 1;
    }
  }
  return { line, character: clamped - lastLineStart };
}

function discoverLanguages(packageRoot: string, packageType?: TuiGamePackageType): string[] {
  const langs = new Set<string>();
  const langRoot = path.join(packageRoot, "assets", "language");
  try {
    for (const entry of fs.readdirSync(langRoot, { withFileTypes: true })) {
      if (entry.isDirectory() && !entry.name.startsWith(".") && entry.name.trim().length > 0) {
        langs.add(entry.name);
      }
    }
  } catch {
    // assets/language may not exist yet
  }

  if (packageType !== "screensaver") {
    const gameJsonPath = path.join(packageRoot, "game.json");
    try {
      const parsed = JSON.parse(fs.readFileSync(gameJsonPath, "utf8")) as Record<string, unknown>;
      if (Array.isArray(parsed?.language)) {
        for (const item of parsed.language) {
          if (typeof item === "string" && item.trim().length > 0) {
            langs.add(item.trim());
          }
        }
      }
    } catch {
      // ignore missing/invalid game.json
    }
  }

  return [...langs].sort();
}

/**
 * Index all script i18n JSON files under `assets/language/<lang>/<namespace>.json`.
 * Subdirectories such as `package/` are excluded because they store manifest translations.
 */
export function loadLuaI18nIndex(
  packageRoot: string,
  packageType?: TuiGamePackageType
): LuaI18nIndex {
  const languages = discoverLanguages(packageRoot, packageType);
  const namespaces = new Map<string, Map<string, I18nNamespaceLangFile>>();

  for (const lang of languages) {
    const langDir = path.join(packageRoot, "assets", "language", lang);
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(langDir, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (!entry.isFile() || !entry.name.toLowerCase().endsWith(".json")) {
        continue;
      }
      const nsName = entry.name.slice(0, -".json".length);
      if (nsName.trim().length === 0) {
        continue;
      }
      const filePath = path.join(langDir, entry.name);
      let raw: string;
      try {
        raw = fs.readFileSync(filePath, "utf8");
      } catch {
        continue;
      }
      const hasBom = raw.charCodeAt(0) === 0xfeff;
      const body = hasBom ? raw.slice(1) : raw;
      const parsed = parseJsonAst(body);
      if (!parsed.root || parsed.root.kind !== "object") {
        continue;
      }
      const keys = new Map<string, I18nKeyLocation>();
      for (const prop of parsed.root.properties) {
        if (prop.value.kind !== "string") {
          continue;
        }
        const pos = offsetToLineChar(body, prop.keySpan.start);
        keys.set(prop.key, {
          value: prop.value.value,
          filePath,
          line: pos.line,
          character: pos.character,
        });
      }

      let langMap = namespaces.get(nsName);
      if (!langMap) {
        langMap = new Map<string, I18nNamespaceLangFile>();
        namespaces.set(nsName, langMap);
      }
      langMap.set(lang, { language: lang, filePath, keys });
    }
  }

  return { languages, namespaces };
}

interface SimpleToken {
  readonly kind: "ident" | "string" | "punct" | "other";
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

function tokenizeLuaForI18n(source: string): SimpleToken[] {
  const tokens: SimpleToken[] = [];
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

    // Short strings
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

    // Long strings
    if (ch === 91 /* [ */) {
      const eq = matchLongBracketOpen(source, i);
      if (eq >= 0) {
        const start = i;
        const openLen = eq + 2;
        const contentStart = start + openLen;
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

    // Single punctuation
    if (
      ch === 46 /* . */ ||
      ch === 40 /* ( */ ||
      ch === 41 /* ) */ ||
      ch === 44 /* , */ ||
      ch === 123 /* { */ ||
      ch === 125 /* } */ ||
      ch === 91 /* [ */ ||
      ch === 93 /* ] */ ||
      ch === 58 /* : */
    ) {
      tokens.push({ kind: "punct", text: source[i], start: i, end: i + 1 });
      i += 1;
      continue;
    }

    tokens.push({ kind: "other", text: source[i], start: i, end: i + 1 });
    i += 1;
  }

  return tokens;
}

function collectCallArgGroups(
  tokens: readonly SimpleToken[],
  openParenIndex: number
): SimpleToken[][] {
  const groups: SimpleToken[][] = [];
  let current: SimpleToken[] = [];
  let parenDepth = 0;
  let braceDepth = 0;
  let bracketDepth = 0;

  for (let i = openParenIndex + 1; i < tokens.length; i += 1) {
    const tok = tokens[i];
    if (tok.kind === "punct") {
      if (tok.text === "(") {
        parenDepth += 1;
      } else if (tok.text === ")") {
        if (parenDepth === 0 && braceDepth === 0 && bracketDepth === 0) {
          if (current.length > 0 || groups.length > 0) {
            groups.push(current);
          }
          return groups;
        }
        if (parenDepth > 0) parenDepth -= 1;
      } else if (tok.text === "{") {
        braceDepth += 1;
      } else if (tok.text === "}") {
        if (braceDepth > 0) braceDepth -= 1;
      } else if (tok.text === "[") {
        bracketDepth += 1;
      } else if (tok.text === "]") {
        if (bracketDepth > 0) bracketDepth -= 1;
      } else if (tok.text === "," && parenDepth === 0 && braceDepth === 0 && bracketDepth === 0) {
        groups.push(current);
        current = [];
        continue;
      }
    }
    current.push(tok);
  }
  if (current.length > 0 || groups.length > 0) {
    groups.push(current);
  }
  return groups;
}

function asSingleStringArg(group: readonly SimpleToken[] | undefined): LuaStringArg | undefined {
  if (!group || group.length !== 1) {
    return undefined;
  }
  const tok = group[0];
  if (
    tok.kind !== "string" ||
    tok.unclosed ||
    tok.value === undefined ||
    tok.contentStart === undefined ||
    tok.contentEnd === undefined
  ) {
    return undefined;
  }
  return {
    value: tok.value,
    literalStart: tok.start,
    literalEnd: tok.end,
    contentStart: tok.contentStart,
    contentEnd: tok.contentEnd,
  };
}

function isI18nGetValueCall(tokens: readonly SimpleToken[], idx: number): boolean {
  if (idx + 3 >= tokens.length) {
    return false;
  }
  // Ensure `i18n` is not a member of another table (`foo.i18n.get_value`)
  if (idx > 0 && tokens[idx - 1].kind === "punct" && (tokens[idx - 1].text === "." || tokens[idx - 1].text === ":")) {
    return false;
  }
  return (
    tokens[idx].kind === "ident" &&
    tokens[idx].text === "i18n" &&
    tokens[idx + 1].kind === "punct" &&
    tokens[idx + 1].text === "." &&
    tokens[idx + 2].kind === "ident" &&
    tokens[idx + 2].text === "get_value" &&
    tokens[idx + 3].kind === "punct" &&
    tokens[idx + 3].text === "("
  );
}

/** Scan all `i18n.get_value(namespace, key, ...)` calls in a Lua source string. */
export function scanLuaI18nCalls(source: string): LuaI18nCall[] {
  const tokens = tokenizeLuaForI18n(source);
  const calls: LuaI18nCall[] = [];

  for (let i = 0; i < tokens.length; i += 1) {
    if (!isI18nGetValueCall(tokens, i)) {
      continue;
    }
    const groups = collectCallArgGroups(tokens, i + 3);
    const namespaceArg = asSingleStringArg(groups[0]);
    const keyArg = asSingleStringArg(groups[1]);
    if (namespaceArg || keyArg) {
      calls.push({ namespaceArg, keyArg });
    }
  }
  return calls;
}

/**
 * Determine if `offset` is inside the 1st (`namespace`) or 2nd (`key`) string argument
 * of an `i18n.get_value(...)` call.
 */
export function findLuaI18nCompletionContext(
  source: string,
  offset: number
): LuaI18nCompletionContext | undefined {
  const tokens = tokenizeLuaForI18n(source);

  for (let i = 0; i < tokens.length; i += 1) {
    if (!isI18nGetValueCall(tokens, i)) {
      continue;
    }
    const openParen = tokens[i + 3];
    if (offset < openParen.end) {
      continue;
    }

    const groups = collectCallArgGroups(tokens, i + 3);
    // Check arg 0 string
    const arg0 = groups[0]?.length === 1 && groups[0][0].kind === "string" ? groups[0][0] : undefined;
    if (
      arg0 &&
      arg0.contentStart !== undefined &&
      arg0.contentEnd !== undefined &&
      offset >= arg0.contentStart &&
      offset <= arg0.contentEnd
    ) {
      return {
        argIndex: 0,
        replaceStart: arg0.contentStart,
        replaceEnd: arg0.contentEnd,
      };
    }

    // Check arg 1 string
    const arg1 = groups[1]?.length === 1 && groups[1][0].kind === "string" ? groups[1][0] : undefined;
    if (
      arg1 &&
      arg1.contentStart !== undefined &&
      arg1.contentEnd !== undefined &&
      offset >= arg1.contentStart &&
      offset <= arg1.contentEnd
    ) {
      const nsValue = arg0 && !arg0.unclosed ? arg0.value : undefined;
      return {
        argIndex: 1,
        namespaceValue: nsValue,
        replaceStart: arg1.contentStart,
        replaceEnd: arg1.contentEnd,
      };
    }
  }
  return undefined;
}

/** Validate `i18n.get_value(namespace, key)` calls against the indexed language files. */
export function validateLuaI18nCalls(
  source: string,
  index: LuaI18nIndex,
  locale: SupportedLocale
): LuaI18nIssue[] {
  const calls = scanLuaI18nCalls(source);
  const issues: LuaI18nIssue[] = [];

  for (const call of calls) {
    const nsArg = call.namespaceArg;
    const keyArg = call.keyArg;

    if (nsArg && nsArg.value.trim().length === 0) {
      issues.push({
        code: "lua-i18n-empty-namespace",
        message: formatMessage(locale, "luaI18nEmptyNamespace"),
        start: nsArg.literalStart,
        end: nsArg.literalEnd,
      });
    }
    if (keyArg && keyArg.value.trim().length === 0) {
      issues.push({
        code: "lua-i18n-empty-key",
        message: formatMessage(locale, "luaI18nEmptyKey"),
        start: keyArg.literalStart,
        end: keyArg.literalEnd,
      });
    }

    if (index.languages.length === 0 || !nsArg || nsArg.value.trim().length === 0) {
      continue;
    }

    const nsLangMap = index.namespaces.get(nsArg.value);
    if (!nsLangMap || nsLangMap.size === 0) {
      issues.push({
        code: "lua-i18n-unknown-namespace",
        message: formatMessage(locale, "luaI18nUnknownNamespace", { namespace: nsArg.value }),
        start: nsArg.literalStart,
        end: nsArg.literalEnd,
      });
      continue;
    }

    if (keyArg && keyArg.value.trim().length > 0) {
      const missingLangs: string[] = [];
      for (const [lang, fileEntry] of nsLangMap.entries()) {
        if (!fileEntry.keys.has(keyArg.value)) {
          missingLangs.push(lang);
        }
      }
      if (missingLangs.length > 0) {
        issues.push({
          code: "lua-i18n-missing-key",
          message: formatMessage(locale, "luaI18nMissingKey", {
            namespace: nsArg.value,
            key: keyArg.value,
            languages: missingLangs.sort().join("、"),
          }),
          start: keyArg.literalStart,
          end: keyArg.literalEnd,
        });
      }
    }
  }

  return issues;
}

/** Resolve hover translation preview for `i18n.get_value(namespace, key)`. */
export function resolveLuaI18nHover(
  source: string,
  offset: number,
  index: LuaI18nIndex
): LuaI18nHoverResult | undefined {
  const calls = scanLuaI18nCalls(source);

  for (const call of calls) {
    const nsArg = call.namespaceArg;
    const keyArg = call.keyArg;

    if (nsArg && offset >= nsArg.literalStart && offset <= nsArg.literalEnd) {
      const nsLangMap = index.namespaces.get(nsArg.value);
      if (!nsLangMap || nsLangMap.size === 0) {
        return undefined;
      }
      const lines: string[] = [
        `**i18n 命名空间 \`${nsArg.value}\`**`,
        "",
        `对应文件：\`assets/language/<lang>/${nsArg.value}.json\``,
        "",
      ];
      for (const [lang, entry] of [...nsLangMap.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
        lines.push(`- \`${lang}\`：${entry.keys.size} 条翻译`);
      }
      return {
        markdown: lines.join("\n"),
        start: nsArg.literalStart,
        end: nsArg.literalEnd,
      };
    }

    if (nsArg && keyArg && offset >= keyArg.literalStart && offset <= keyArg.literalEnd) {
      const nsLangMap = index.namespaces.get(nsArg.value);
      if (!nsLangMap || nsLangMap.size === 0) {
        return undefined;
      }
      const lines: string[] = [`**i18n \`${nsArg.value}.${keyArg.value}\`**`, ""];
      let foundAny = false;
      for (const [lang, entry] of [...nsLangMap.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
        const loc = entry.keys.get(keyArg.value);
        if (loc) {
          foundAny = true;
          const preview = loc.value.replace(/\r?\n/g, " ↵ ");
          lines.push(`- **\`${lang}\`**：${preview}`);
        } else {
          lines.push(`- **\`${lang}\`**：*（未定义）*`);
        }
      }
      if (!foundAny) {
        return undefined;
      }
      return {
        markdown: lines.join("\n"),
        start: keyArg.literalStart,
        end: keyArg.literalEnd,
      };
    }
  }
  return undefined;
}

/** Resolve `Ctrl+Click` navigation links for `i18n.get_value(namespace, key)`. */
export function resolveLuaI18nLinks(
  source: string,
  index: LuaI18nIndex,
  preferredLocale: string = "zh_cn"
): LuaI18nLink[] {
  const calls = scanLuaI18nCalls(source);
  const links: LuaI18nLink[] = [];

  for (const call of calls) {
    const nsArg = call.namespaceArg;
    const keyArg = call.keyArg;
    if (!nsArg) continue;
    const nsLangMap = index.namespaces.get(nsArg.value);
    if (!nsLangMap || nsLangMap.size === 0) continue;

    const sortedLangs = [...nsLangMap.keys()].sort();
    const preferredLang = nsLangMap.has(preferredLocale) ? preferredLocale : sortedLangs[0];
    const preferredFile = nsLangMap.get(preferredLang)!;

    links.push({
      start: nsArg.contentStart,
      end: nsArg.contentEnd,
      filePath: preferredFile.filePath,
      line: 0,
      character: 0,
      tooltip: `打开 assets/language/${preferredLang}/${nsArg.value}.json`,
    });

    if (keyArg && keyArg.value.length > 0) {
      let targetLang = preferredLang;
      let targetLoc = preferredFile.keys.get(keyArg.value);
      if (!targetLoc) {
        for (const lang of sortedLangs) {
          const loc = nsLangMap.get(lang)?.keys.get(keyArg.value);
          if (loc) {
            targetLang = lang;
            targetLoc = loc;
            break;
          }
        }
      }
      if (targetLoc) {
        links.push({
          start: keyArg.contentStart,
          end: keyArg.contentEnd,
          filePath: targetLoc.filePath,
          line: targetLoc.line,
          character: targetLoc.character,
          tooltip: `跳转到 ${targetLang}/${nsArg.value}.json 第 ${targetLoc.line + 1} 行`,
        });
      }
    }
  }

  return links;
}
