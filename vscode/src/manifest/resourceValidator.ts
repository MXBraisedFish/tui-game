import * as fs from "node:fs";
import * as path from "node:path";
import { TuiGamePackageType } from "../core/projectDetector";
import { SupportedLocale, formatMessage } from "../i18n";
import { validateEntryScriptCallbacks } from "./entryScriptValidator";
import { JsonNode, JsonProperty, JsonSpan, parseJsonAst } from "./jsonAst";
import { ManifestFileKind, ManifestIssue, applicableConfigFiles } from "./validator";

interface I18nRef {
  key: string;
  span: JsonSpan;
}

type TranslationFileState =
  | { status: "ok"; keys: ReadonlySet<string> }
  | { status: "missing" }
  | { status: "invalid" };

function isAbsoluteOrDrivePath(raw: string): boolean {
  if (path.isAbsolute(raw) || raw.startsWith("/") || raw.startsWith("\\")) {
    return true;
  }
  return /^[A-Za-z]:/.test(raw);
}

/**
 * Resolve `rawRelative` strictly inside `baseDir`, returning `undefined` on absolute paths
 * or `..` escapes outside `baseDir`.
 */
export function resolveSafeSubpath(baseDir: string, rawRelative: string): string | undefined {
  const trimmed = rawRelative.trim();
  if (trimmed.length === 0 || isAbsoluteOrDrivePath(trimmed)) {
    return undefined;
  }
  const normalizedBase = path.resolve(baseDir);
  const resolved = path.resolve(normalizedBase, trimmed);
  const rel = path.relative(normalizedBase, resolved);
  if (rel.startsWith("..") || path.isAbsolute(rel)) {
    return undefined;
  }
  return resolved;
}

function getObjectPropMap(node: Extract<JsonNode, { kind: "object" }>): Map<string, JsonProperty> {
  const map = new Map<string, JsonProperty>();
  for (const prop of node.properties) {
    if (!map.has(prop.key)) {
      map.set(prop.key, prop);
    }
  }
  return map;
}

function collectI18nRef(node: JsonNode | undefined, out: I18nRef[]): void {
  if (!node || node.kind !== "object") {
    return;
  }
  const props = getObjectPropMap(node);
  const typeProp = props.get("type");
  const keyProp = props.get("key");
  if (
    typeProp?.value.kind === "string" &&
    typeProp.value.value === "i18n" &&
    keyProp?.value.kind === "string" &&
    keyProp.value.value.trim().length > 0
  ) {
    out.push({
      key: keyProp.value.value,
      span: { start: keyProp.value.start, end: keyProp.value.end },
    });
  }
}

function discoverPackageLanguages(
  packageRoot: string,
  packageType: TuiGamePackageType | undefined
): string[] {
  const langs = new Set<string>();

  // 1. Existing subdirectories under `assets/language/`
  const langRoot = path.join(packageRoot, "assets", "language");
  try {
    for (const entry of fs.readdirSync(langRoot, { withFileTypes: true })) {
      if (entry.isDirectory() && entry.name.trim().length > 0) {
        langs.add(entry.name);
      }
    }
  } catch {
    // assets/language may not exist yet
  }

  // 2. Languages declared in `game.json` (for game packages)
  if (packageType === "game") {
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
      // ignore invalid or missing game.json
    }
  }

  return [...langs].sort();
}

function loadPackageTranslationFile(
  packageRoot: string,
  lang: string,
  fileKind: ManifestFileKind
): TranslationFileState {
  const filePath = path.join(packageRoot, "assets", "language", lang, "package", fileKind);
  if (!fs.existsSync(filePath)) {
    return { status: "missing" };
  }
  try {
    const raw = fs.readFileSync(filePath, "utf8");
    const normalized = raw.charCodeAt(0) === 0xfeff ? raw.slice(1) : raw;
    const parsed: unknown = JSON.parse(normalized);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
      return { status: "invalid" };
    }
    const keys = new Set<string>();
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (typeof v !== "string") {
        return { status: "invalid" };
      }
      keys.add(k);
    }
    return { status: "ok", keys };
  } catch {
    return { status: "invalid" };
  }
}

function validateI18nReferences(
  packageRoot: string,
  packageType: TuiGamePackageType | undefined,
  fileKind: ManifestFileKind,
  refs: readonly I18nRef[],
  locale: SupportedLocale,
  issues: ManifestIssue[]
): void {
  if (refs.length === 0) {
    return;
  }
  const languages = discoverPackageLanguages(packageRoot, packageType);
  if (languages.length === 0) {
    return;
  }

  const fileStates = new Map<string, TranslationFileState>();
  for (const lang of languages) {
    fileStates.set(lang, loadPackageTranslationFile(packageRoot, lang, fileKind));
  }

  const missingFileLangs: string[] = [];
  const invalidFileLangs: string[] = [];
  for (const [lang, state] of fileStates.entries()) {
    if (state.status === "missing") {
      missingFileLangs.push(lang);
    } else if (state.status === "invalid") {
      invalidFileLangs.push(lang);
    }
  }

  const relFileLabel = `package/${fileKind}`;

  for (const ref of refs) {
    const missingKeyLangs: string[] = [];
    for (const [lang, state] of fileStates.entries()) {
      if (state.status === "ok" && !state.keys.has(ref.key)) {
        missingKeyLangs.push(lang);
      }
    }

    if (missingKeyLangs.length > 0) {
      issues.push({
        severity: "warning",
        code: "i18n-missing-key",
        message: formatMessage(locale, "i18nKeyMissingInLanguages", {
          key: ref.key,
          file: relFileLabel,
          languages: missingKeyLangs.join("、"),
        }),
        start: ref.span.start,
        end: ref.span.end,
      });
    }

    if (missingFileLangs.length > 0) {
      issues.push({
        severity: "warning",
        code: "i18n-missing-file",
        message: formatMessage(locale, "i18nFileMissingInLanguages", {
          file: relFileLabel,
          languages: missingFileLangs.join("、"),
        }),
        start: ref.span.start,
        end: ref.span.end,
      });
    }

    if (invalidFileLangs.length > 0) {
      issues.push({
        severity: "warning",
        code: "i18n-invalid-file",
        message: formatMessage(locale, "i18nFileInvalidInLanguages", {
          file: relFileLabel,
          languages: invalidFileLangs.join("、"),
        }),
        start: ref.span.start,
        end: ref.span.end,
      });
    }
  }
}

function checkAssetPathField(
  packageRoot: string,
  node: JsonNode,
  fieldPath: string,
  locale: SupportedLocale,
  issues: ManifestIssue[]
): void {
  if (node.kind !== "string" || node.value.trim().length === 0) {
    return;
  }
  const assetsRoot = path.join(packageRoot, "assets");
  const resolved = resolveSafeSubpath(assetsRoot, node.value);
  if (!resolved) {
    issues.push({
      severity: "error",
      code: "unsafe-path",
      message: formatMessage(locale, "unsafeRelativePath", {
        field: fieldPath,
        path: node.value,
        rootDir: "assets/",
      }),
      start: node.start,
      end: node.end,
    });
    return;
  }
  const displayRel = `assets/${node.value.trim().replace(/\\/g, "/")}`;
  try {
    const stat = fs.statSync(resolved);
    if (!stat.isFile()) {
      issues.push({
        severity: "error",
        code: "asset-not-file",
        message: formatMessage(locale, "assetPathNotFile", {
          field: fieldPath,
          resolvedPath: displayRel,
        }),
        start: node.start,
        end: node.end,
      });
    }
  } catch {
    issues.push({
      severity: "error",
      code: "asset-not-found",
      message: formatMessage(locale, "assetFileNotFound", {
        field: fieldPath,
        resolvedPath: displayRel,
      }),
      start: node.start,
      end: node.end,
    });
  }
}

interface EntryCheckContext {
  packageType: TuiGamePackageType;
  saveGame: boolean;
  bestScoreEnable: boolean;
  readFileOverride?: (absPath: string) => string | undefined;
}

function checkEntryScriptField(
  packageRoot: string,
  node: JsonNode,
  locale: SupportedLocale,
  entryCtx: EntryCheckContext,
  issues: ManifestIssue[]
): void {
  if (node.kind !== "string" || node.value.trim().length === 0) {
    return;
  }
  const raw = node.value.trim();
  const normalizedRel = raw.toLowerCase().endsWith(".lua") ? raw : `${raw}.lua`;
  const scriptsRoot = path.join(packageRoot, "scripts");
  const resolved = resolveSafeSubpath(scriptsRoot, normalizedRel);
  if (!resolved) {
    issues.push({
      severity: "error",
      code: "unsafe-path",
      message: formatMessage(locale, "unsafeRelativePath", {
        field: "entry",
        path: raw,
        rootDir: "scripts/",
      }),
      start: node.start,
      end: node.end,
    });
    return;
  }
  const displayRel = `scripts/${normalizedRel.replace(/\\/g, "/")}`;
  try {
    const stat = fs.statSync(resolved);
    if (!stat.isFile()) {
      issues.push({
        severity: "error",
        code: "entry-not-found",
        message: formatMessage(locale, "entryScriptNotFound", {
          resolvedPath: displayRel,
        }),
        start: node.start,
        end: node.end,
      });
      return;
    }
  } catch {
    issues.push({
      severity: "error",
      code: "entry-not-found",
      message: formatMessage(locale, "entryScriptNotFound", {
        resolvedPath: displayRel,
      }),
      start: node.start,
      end: node.end,
    });
    return;
  }

  let luaSource = entryCtx.readFileOverride?.(resolved);
  if (luaSource === undefined) {
    try {
      luaSource = fs.readFileSync(resolved, "utf8");
    } catch {
      return;
    }
  }

  const callbackIssues = validateEntryScriptCallbacks(luaSource, {
    packageType: entryCtx.packageType,
    saveGame: entryCtx.saveGame,
    bestScoreEnable: entryCtx.bestScoreEnable,
    entryDisplayPath: displayRel,
    entrySpan: { start: node.start, end: node.end },
    locale,
  });
  issues.push(...callbackIssues);
}

/**
 * Validate filesystem path existence (`icon.path`, `banner.path`, `entry`, `language`),
 * entry script lifecycle callbacks (`Init`, `HandleEvent`, `Update`, `UpdateFrame`, `Render`,
 * and conditional `SaveGame` / `SaveBest`), and `i18n` key existence inside
 * `assets/language/<lang>/package/<config>.json`.
 */
export function validateManifestResources(
  packageRoot: string,
  fileKind: ManifestFileKind,
  packageType: TuiGamePackageType | undefined,
  text: string,
  locale: SupportedLocale,
  readFileOverride?: (absPath: string) => string | undefined
): ManifestIssue[] {
  if (!applicableConfigFiles(packageType).includes(fileKind)) {
    return [];
  }
  const parsed = parseJsonAst(text);
  if (!parsed.root || parsed.root.kind !== "object") {
    return [];
  }

  const issues: ManifestIssue[] = [];
  const props = getObjectPropMap(parsed.root);
  const i18nRefs: I18nRef[] = [];

  if (fileKind === "package.json") {
    collectI18nRef(props.get("version")?.value, i18nRefs);
  } else if (fileKind === "display.json") {
    collectI18nRef(props.get("title")?.value, i18nRefs);
    collectI18nRef(props.get("description")?.value, i18nRefs);
    collectI18nRef(props.get("author")?.value, i18nRefs);

    for (const assetField of ["icon", "banner"] as const) {
      const assetNode = props.get(assetField)?.value;
      if (assetNode?.kind === "object") {
        const sub = getObjectPropMap(assetNode);
        const pathNode = sub.get("path")?.value;
        if (pathNode) {
          checkAssetPathField(packageRoot, pathNode, `${assetField}.path`, locale, issues);
        }
      }
    }
  } else if (fileKind === "game.json") {
    collectI18nRef(props.get("name")?.value, i18nRefs);
    collectI18nRef(props.get("detail")?.value, i18nRefs);
    const bestNode = props.get("best_score")?.value;
    let bestScoreEnable = false;
    if (bestNode?.kind === "object") {
      const bestSub = getObjectPropMap(bestNode);
      collectI18nRef(bestSub.get("empty_text")?.value, i18nRefs);
      const enableNode = bestSub.get("enable")?.value;
      if (enableNode?.kind === "boolean") {
        bestScoreEnable = enableNode.value;
      }
    }

    const saveGameNode = props.get("save_game")?.value;
    const saveGame = saveGameNode?.kind === "boolean" ? saveGameNode.value : false;

    const entryNode = props.get("entry")?.value;
    if (entryNode) {
      checkEntryScriptField(
        packageRoot,
        entryNode,
        locale,
        {
          packageType: "game",
          saveGame,
          bestScoreEnable,
          readFileOverride,
        },
        issues
      );
    }

    const langNode = props.get("language")?.value;
    if (langNode?.kind === "array") {
      const langBase = path.join(packageRoot, "assets", "language");
      for (const elem of langNode.elements) {
        if (elem.kind === "string" && elem.value.trim().length > 0) {
          const langCode = elem.value.trim();
          const resolved = resolveSafeSubpath(langBase, langCode);
          let exists = false;
          if (resolved) {
            try {
              exists = fs.statSync(resolved).isDirectory();
            } catch {
              exists = false;
            }
          }
          if (!exists) {
            issues.push({
              severity: "warning",
              code: "language-dir-not-found",
              message: formatMessage(locale, "languageDirNotFound", { lang: langCode }),
              start: elem.start,
              end: elem.end,
            });
          }
        }
      }
    }
  } else if (fileKind === "screensaver.json") {
    collectI18nRef(props.get("name")?.value, i18nRefs);
    const entryNode = props.get("entry")?.value;
    if (entryNode) {
      checkEntryScriptField(
        packageRoot,
        entryNode,
        locale,
        {
          packageType: "screensaver",
          saveGame: false,
          bestScoreEnable: false,
          readFileOverride,
        },
        issues
      );
    }
  } else if (fileKind === "actions.json") {
    for (const actionProp of parsed.root.properties) {
      if (actionProp.value.kind === "object") {
        const sub = getObjectPropMap(actionProp.value);
        collectI18nRef(sub.get("description")?.value, i18nRefs);
      }
    }
  }

  validateI18nReferences(packageRoot, packageType, fileKind, i18nRefs, locale, issues);
  return issues;
}

/**
 * Load declared action IDs from `<packageRoot>/actions.json` (used by rich-text `{key:...}` support).
 */
export function loadDeclaredActionIds(packageRoot: string): string[] {
  const actionsPath = path.join(packageRoot, "actions.json");
  try {
    const raw = fs.readFileSync(actionsPath, "utf8");
    const normalized = raw.charCodeAt(0) === 0xfeff ? raw.slice(1) : raw;
    const parsed: unknown = JSON.parse(normalized);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
      return [];
    }
    return Object.keys(parsed as Record<string, unknown>)
      .filter((k) => k.trim().length > 0)
      .sort();
  } catch {
    return [];
  }
}
