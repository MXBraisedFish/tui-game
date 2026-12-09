import * as fs from "node:fs";
import * as path from "node:path";
import { SupportedLocale } from "../i18n";

export interface ApiParamSpec {
  name: string;
  type: string;
  description: string;
}

export interface ApiOptionSpec {
  name: string;
  type: string;
  default: string;
  description: string;
  constGroup?: string;
}

export interface ApiMethodSpec {
  summary: string;
  required: ApiParamSpec[];
  optional: ApiOptionSpec[];
  returns: string[];
}

export interface ApiConstantSpec {
  symbol: string;
  summary: string;
  value?: string;
}

export interface ApiIndex {
  methods: Record<string, ApiMethodSpec>;
  constantsByParam: Record<string, ApiConstantSpec[]>;
  constantsByGroup: Record<string, ApiConstantSpec[]>;
}

/**
 * Resolve writable value suggestions (booleans, documented constants, or literal unions)
 * for a given option field.
 */
export function resolveWritableValues(
  option: ApiOptionSpec,
  index: ApiIndex
): ApiConstantSpec[] {
  const results: ApiConstantSpec[] = [];
  const seen = new Set<string>();

  const pushUnique = (item: ApiConstantSpec) => {
    if (!seen.has(item.symbol)) {
      seen.add(item.symbol);
      results.push(item);
    }
  };

  const parts = option.type.split("/").map((p) => p.trim());
  if (parts.includes("boolean")) {
    pushUnique({ symbol: "true", summary: "布尔值：启用 / 是" });
    pushUnique({ symbol: "false", summary: "布尔值：关闭 / 否" });
  }

  for (const part of parts) {
    const litMatch = /^`?("[^"]*"|'[^']*')`?$/.exec(part);
    if (litMatch) {
      pushUnique({ symbol: litMatch[1], summary: "限定字面量值" });
    }
  }

  const byParam = index.constantsByParam[option.name];
  if (byParam && byParam.length > 0) {
    for (const c of byParam) {
      pushUnique(c);
    }
  } else if (option.constGroup && index.constantsByGroup[option.constGroup]) {
    for (const c of index.constantsByGroup[option.constGroup]) {
      pushUnique(c);
    }
  }

  return results;
}

/** Format a concise preview of writable values for Signature Help & option descriptions. */
export function formatWritableValuesHint(values: readonly ApiConstantSpec[]): string {
  if (values.length === 0) {
    return "";
  }
  const MAX_SHOWN = 6;
  const head = values
    .slice(0, MAX_SHOWN)
    .map((v) => `\`${v.symbol}\``)
    .join(" / ");
  if (values.length > MAX_SHOWN) {
    return `${head} 等共 ${values.length} 项`;
  }
  return head;
}

/** Load `lua-meta/<locale>/api-index.json` with automatic fallback to `zh_cn`. */
export function loadApiIndex(extensionPath: string, locale: SupportedLocale): ApiIndex | undefined {
  const candidateRoots = [
    path.join(extensionPath, "lua-meta"),
    path.resolve(extensionPath, "..", "lua-meta"),
  ];
  const locales: SupportedLocale[] = locale === "zh_cn" ? ["zh_cn"] : [locale, "zh_cn"];

  for (const root of candidateRoots) {
    for (const loc of locales) {
      const filePath = path.join(root, loc, "api-index.json");
      if (fs.existsSync(filePath)) {
        try {
          const raw = fs.readFileSync(filePath, "utf8");
          return JSON.parse(raw) as ApiIndex;
        } catch {
          return undefined;
        }
      }
    }
  }
  return undefined;
}
