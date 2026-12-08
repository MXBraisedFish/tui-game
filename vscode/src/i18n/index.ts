import { MessageCatalog, MessageKey, zhCnMessages } from "./locales/zh_cn";
import { enUsMessages } from "./locales/en_us";

/** Supported plugin locale identifiers. */
export type SupportedLocale = "zh_cn" | "en_us";

/** User-facing language setting value. */
export type LanguagePreference = "auto" | SupportedLocale;

const CATALOGS: Record<SupportedLocale, MessageCatalog> = {
  zh_cn: zhCnMessages,
  en_us: enUsMessages,
};

/**
 * Resolve a `tuiGame.language` preference and VS Code UI language tag into a supported locale.
 */
export function resolveLocale(
  preference: string | undefined,
  vscodeLanguage: string | undefined
): SupportedLocale {
  if (preference === "zh_cn" || preference === "en_us") {
    return preference;
  }
  const normalized = (vscodeLanguage ?? "").toLowerCase();
  if (normalized.startsWith("en")) {
    return "en_us";
  }
  return "zh_cn";
}

/**
 * Format a localized message with `{name}` placeholder substitution.
 */
export function formatMessage(
  locale: SupportedLocale,
  key: MessageKey,
  params?: Readonly<Record<string, string | number>>
): string {
  const catalog = CATALOGS[locale] ?? zhCnMessages;
  let template = catalog[key] ?? zhCnMessages[key];
  if (params) {
    for (const [name, value] of Object.entries(params)) {
      template = template.replace(new RegExp(`\\{${name}\\}`, "g"), String(value));
    }
  }
  return template;
}
