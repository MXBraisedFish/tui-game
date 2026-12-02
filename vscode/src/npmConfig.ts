/** Language ID assigned to root `package.json` inside detected TUI GAME projects. */
export const TUI_GAME_PACKAGE_LANGUAGE_ID = "tui-game-package";

/** Glob pattern excluding `package.json` from VS Code npm scanning. */
export const NPM_EXCLUDE_GLOB = "**/package.json";

/**
 * Merge an item into a string-array setting without duplicates.
 */
export function mergeStringArray(
  existing: unknown,
  item: string
): { changed: boolean; value: string[] } {
  const current = Array.isArray(existing)
    ? existing.filter((entry): entry is string => typeof entry === "string")
    : [];
  if (current.includes(item)) {
    return { changed: false, value: current };
  }
  return { changed: true, value: [...current, item] };
}

/**
 * Remove an item from a string-array setting, returning `undefined` when empty.
 */
export function removeFromStringArray(
  existing: unknown,
  item: string
): { changed: boolean; value: string[] | undefined } {
  if (!Array.isArray(existing)) {
    return { changed: false, value: undefined };
  }
  const current = existing.filter((entry): entry is string => typeof entry === "string");
  if (!current.includes(item)) {
    return { changed: false, value: current };
  }
  const next = current.filter((entry) => entry !== item);
  return { changed: true, value: next.length > 0 ? next : undefined };
}

/**
 * Merge `npm.exclude` (which VS Code accepts as either string or string[]).
 */
export function mergeNpmExclude(
  existing: unknown
): { changed: boolean; value: string | string[] } {
  if (existing === NPM_EXCLUDE_GLOB) {
    return { changed: false, value: NPM_EXCLUDE_GLOB };
  }
  if (typeof existing === "string" && existing.trim().length > 0) {
    return { changed: true, value: [existing, NPM_EXCLUDE_GLOB] };
  }
  if (Array.isArray(existing)) {
    return mergeStringArray(existing, NPM_EXCLUDE_GLOB);
  }
  return { changed: true, value: NPM_EXCLUDE_GLOB };
}

/**
 * Remove our glob entry from `npm.exclude`.
 */
export function removeNpmExclude(
  existing: unknown
): { changed: boolean; value: string | string[] | undefined } {
  if (existing === NPM_EXCLUDE_GLOB) {
    return { changed: true, value: undefined };
  }
  if (Array.isArray(existing)) {
    return removeFromStringArray(existing, NPM_EXCLUDE_GLOB);
  }
  return { changed: false, value: undefined };
}

/**
 * Merge a `files.associations` entry cleanly.
 */
export function mergeFileAssociation(
  existing: unknown,
  pattern: string,
  languageId: string
): { changed: boolean; value: Record<string, string> } {
  const base: Record<string, string> =
    typeof existing === "object" && existing !== null && !Array.isArray(existing)
      ? { ...(existing as Record<string, string>) }
      : {};
  if (base[pattern] === languageId) {
    return { changed: false, value: base };
  }
  base[pattern] = languageId;
  return { changed: true, value: base };
}

/**
 * Remove a `files.associations` entry only if it still maps to `expectedLanguageId`.
 */
export function removeFileAssociation(
  existing: unknown,
  pattern: string,
  expectedLanguageId: string
): { changed: boolean; value: Record<string, string> | undefined } {
  if (typeof existing !== "object" || existing === null || Array.isArray(existing)) {
    return { changed: false, value: undefined };
  }
  const base = { ...(existing as Record<string, string>) };
  if (base[pattern] !== expectedLanguageId) {
    return { changed: false, value: base };
  }
  delete base[pattern];
  return {
    changed: true,
    value: Object.keys(base).length > 0 ? base : undefined,
  };
}
