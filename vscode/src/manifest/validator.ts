import { TuiGamePackageType } from "../core/projectDetector";
import { SupportedLocale, formatMessage } from "../i18n";
import { MessageKey } from "../i18n/locales/zh_cn";
import { validateApiVersionExpression } from "./apiVersionParser";
import { JsonNode, JsonProperty, JsonSpan, parseJsonAst } from "./jsonAst";
import { isValidPhysicalKeyCode } from "./keyCodes";

export type ManifestSeverity = "error" | "warning";

export interface ManifestIssue {
  severity: ManifestSeverity;
  code: string;
  message: string;
  start: number;
  end: number;
}

export type ManifestFileKind =
  | "package.json"
  | "display.json"
  | "game.json"
  | "screensaver.json"
  | "actions.json";

const MOD_ID_PATTERN = /^[A-Za-z0-9_]+$/;
const TARGET_FPS_VALUES = new Set<number>([30, 60, 120]);
const TEXT_EXTENSIONS = [".txt"];
const IMAGE_EXTENSIONS = [".png", ".jpg", ".jpeg"];

class ValidationContext {
  public readonly issues: ManifestIssue[] = [];

  constructor(private readonly locale: SupportedLocale) {}

  public error(
    span: JsonSpan,
    code: string,
    key: MessageKey,
    params?: Readonly<Record<string, string | number>>
  ): void {
    this.issues.push({
      severity: "error",
      code,
      message: formatMessage(this.locale, key, params),
      start: span.start,
      end: span.end,
    });
  }

  public warn(
    span: JsonSpan,
    code: string,
    key: MessageKey,
    params?: Readonly<Record<string, string | number>>
  ): void {
    this.issues.push({
      severity: "warning",
      code,
      message: formatMessage(this.locale, key, params),
      start: span.start,
      end: span.end,
    });
  }

  public msg(key: MessageKey, params?: Readonly<Record<string, string | number>>): string {
    return formatMessage(this.locale, key, params);
  }
}

function objectAnchorSpan(node: Extract<JsonNode, { kind: "object" }>, fallback?: JsonSpan): JsonSpan {
  if (fallback) {
    return fallback;
  }
  return { start: node.start, end: Math.min(node.start + 1, node.end) };
}

function indexObjectProperties(
  ctx: ValidationContext,
  obj: Extract<JsonNode, { kind: "object" }>,
  allowedKeys?: ReadonlySet<string>
): Map<string, JsonProperty> {
  const map = new Map<string, JsonProperty>();
  for (const prop of obj.properties) {
    if (map.has(prop.key)) {
      ctx.error(prop.keySpan, "duplicate-field", "jsonDuplicateKey", { key: prop.key });
    } else {
      map.set(prop.key, prop);
    }
    if (allowedKeys && !allowedKeys.has(prop.key)) {
      ctx.warn(prop.keySpan, "unknown-field", "unknownField", { field: prop.key });
    }
  }
  return map;
}

function parseRootObject(
  ctx: ValidationContext,
  text: string
): Extract<JsonNode, { kind: "object" }> | undefined {
  const parsed = parseJsonAst(text);
  if (parsed.error || !parsed.root) {
    const err = parsed.error ?? { message: "JSON 解析失败", start: 0, end: 0 };
    ctx.error({ start: err.start, end: err.end }, "json-syntax", "jsonSyntaxError", {
      detail: err.message,
    });
    return undefined;
  }
  if (parsed.root.kind !== "object") {
    ctx.error(
      { start: parsed.root.start, end: parsed.root.end },
      "invalid-root",
      "jsonRootMustBeObject"
    );
    return undefined;
  }
  return parsed.root;
}

/**
 * Validate a Language Config Table field (`string | { type: "text", text } | { type: "i18n", key, callback }`).
 */
function validateLanguageConfigTable(
  ctx: ValidationContext,
  node: JsonNode,
  fieldPath: string,
  ownerSpan?: JsonSpan
): void {
  if (node.kind === "string") {
    return;
  }
  if (node.kind !== "object") {
    ctx.error({ start: node.start, end: node.end }, "invalid-type", "langTableInvalidType", {
      field: fieldPath,
    });
    return;
  }

  const anchor = objectAnchorSpan(node, ownerSpan);
  const rawMap = indexObjectProperties(ctx, node);
  const typeProp = rawMap.get("type");
  if (!typeProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: `${fieldPath}.type` });
    return;
  }
  if (typeProp.value.kind !== "string" || (typeProp.value.value !== "text" && typeProp.value.value !== "i18n")) {
    ctx.error(
      { start: typeProp.value.start, end: typeProp.value.end },
      "invalid-value",
      "langTableInvalidKind",
      { field: fieldPath }
    );
    return;
  }

  if (typeProp.value.value === "text") {
    const allowed = new Set(["type", "text"]);
    for (const prop of node.properties) {
      if (!allowed.has(prop.key)) {
        ctx.warn(prop.keySpan, "unknown-field", "unknownField", {
          field: `${fieldPath}.${prop.key}`,
        });
      }
    }
    const textProp = rawMap.get("text");
    if (!textProp) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field: `${fieldPath}.text` });
    } else if (textProp.value.kind !== "string") {
      ctx.error(
        { start: textProp.value.start, end: textProp.value.end },
        "invalid-type",
        "expectedType",
        { field: `${fieldPath}.text`, expected: "string" }
      );
    }
    return;
  }

  // type === "i18n"
  const allowed = new Set(["type", "key", "callback"]);
  for (const prop of node.properties) {
    if (!allowed.has(prop.key)) {
      ctx.warn(prop.keySpan, "unknown-field", "unknownField", {
        field: `${fieldPath}.${prop.key}`,
      });
    }
  }
  const keyProp = rawMap.get("key");
  if (!keyProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: `${fieldPath}.key` });
  } else if (keyProp.value.kind !== "string" || keyProp.value.value.trim().length === 0) {
    ctx.error(
      { start: keyProp.value.start, end: keyProp.value.end },
      "invalid-value",
      "expectedNonEmptyString",
      { field: `${fieldPath}.key` }
    );
  }

  const callbackProp = rawMap.get("callback");
  if (!callbackProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", {
      field: `${fieldPath}.callback`,
    });
  } else if (callbackProp.value.kind !== "string") {
    ctx.error(
      { start: callbackProp.value.start, end: callbackProp.value.end },
      "invalid-type",
      "expectedType",
      { field: `${fieldPath}.callback`, expected: "string" }
    );
  }
}

function validateNonEmptyStringField(
  ctx: ValidationContext,
  prop: JsonProperty | undefined,
  fieldPath: string,
  required: boolean,
  anchor: JsonSpan
): void {
  if (!prop) {
    if (required) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field: fieldPath });
    }
    return;
  }
  if (prop.value.kind !== "string") {
    ctx.error(
      { start: prop.value.start, end: prop.value.end },
      "invalid-type",
      "expectedType",
      { field: fieldPath, expected: "string" }
    );
  } else if (prop.value.value.trim().length === 0) {
    ctx.error(
      { start: prop.value.start, end: prop.value.end },
      "invalid-value",
      "expectedNonEmptyString",
      { field: fieldPath }
    );
  }
}

function validateBooleanField(
  ctx: ValidationContext,
  prop: JsonProperty | undefined,
  fieldPath: string,
  required: boolean,
  anchor: JsonSpan
): void {
  if (!prop) {
    if (required) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field: fieldPath });
    }
    return;
  }
  if (prop.value.kind !== "boolean") {
    ctx.error(
      { start: prop.value.start, end: prop.value.end },
      "invalid-type",
      "expectedType",
      { field: fieldPath, expected: "boolean" }
    );
  }
}

function validateNonNegativeIntField(
  ctx: ValidationContext,
  prop: JsonProperty | undefined,
  fieldPath: string,
  required: boolean,
  anchor: JsonSpan
): void {
  if (!prop) {
    if (required) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field: fieldPath });
    }
    return;
  }
  if (prop.value.kind !== "number" || !prop.value.isInteger || prop.value.value < 0) {
    ctx.error(
      { start: prop.value.start, end: prop.value.end },
      "invalid-value",
      "expectedNonNegativeInteger",
      { field: fieldPath }
    );
  }
}

/** Validate `package.json` per `PACKAGE_GAME.md` / `PACKAGE_SCREENSAVER.md`. */
export function validatePackageJson(text: string, locale: SupportedLocale): ManifestIssue[] {
  const ctx = new ValidationContext(locale);
  const root = parseRootObject(ctx, text);
  if (!root) {
    return ctx.issues;
  }

  const allowed = new Set([
    "package",
    "mod_id",
    "manifest_version",
    "type",
    "version",
    "version_code",
    "api_version",
  ]);
  const props = indexObjectProperties(ctx, root, allowed);
  const anchor = objectAnchorSpan(root);

  // package (optional, "tui game")
  const pkgProp = props.get("package");
  if (pkgProp) {
    if (pkgProp.value.kind !== "string" || pkgProp.value.value !== "tui game") {
      ctx.error(
        { start: pkgProp.value.start, end: pkgProp.value.end },
        "invalid-value",
        "expectedAllowedValue",
        { field: "package", allowed: '"tui game"' }
      );
    }
  }

  // mod_id (required, ^[A-Za-z0-9_]+$)
  const modIdProp = props.get("mod_id");
  if (!modIdProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "mod_id" });
  } else if (modIdProp.value.kind !== "string" || !MOD_ID_PATTERN.test(modIdProp.value.value)) {
    ctx.error(
      { start: modIdProp.value.start, end: modIdProp.value.end },
      "invalid-value",
      "invalidModId"
    );
  }

  // manifest_version (required, integer[] non-empty positive integers)
  const mvProp = props.get("manifest_version");
  if (!mvProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "manifest_version" });
  } else if (mvProp.value.kind !== "array") {
    ctx.error(
      { start: mvProp.value.start, end: mvProp.value.end },
      "invalid-type",
      "expectedType",
      { field: "manifest_version", expected: "integer[]" }
    );
  } else if (mvProp.value.elements.length === 0) {
    ctx.error(
      { start: mvProp.value.start, end: mvProp.value.end },
      "invalid-value",
      "expectedNonEmptyArray",
      { field: "manifest_version" }
    );
  } else {
    mvProp.value.elements.forEach((elem, index) => {
      if (elem.kind !== "number" || !elem.isInteger || elem.value < 1) {
        ctx.error(
          { start: elem.start, end: elem.end },
          "invalid-value",
          "expectedPositiveInteger",
          { field: `manifest_version[${index}]` }
        );
      }
    });
  }

  // type (required, "game" | "screensaver")
  const typeProp = props.get("type");
  if (!typeProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "type" });
  } else if (
    typeProp.value.kind !== "string" ||
    (typeProp.value.value !== "game" && typeProp.value.value !== "screensaver")
  ) {
    ctx.error(
      { start: typeProp.value.start, end: typeProp.value.end },
      "invalid-value",
      "expectedAllowedValue",
      { field: "type", allowed: '"game"、"screensaver"' }
    );
  }

  // version (required, Language Config Table)
  const versionProp = props.get("version");
  if (!versionProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "version" });
  } else {
    validateLanguageConfigTable(ctx, versionProp.value, "version", versionProp.keySpan);
  }

  // version_code (required, integer >= 0)
  validateNonNegativeIntField(ctx, props.get("version_code"), "version_code", true, anchor);

  // api_version (required, API version range expression)
  const apiProp = props.get("api_version");
  if (!apiProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "api_version" });
  } else if (apiProp.value.kind !== "string") {
    ctx.error(
      { start: apiProp.value.start, end: apiProp.value.end },
      "invalid-type",
      "expectedType",
      { field: "api_version", expected: "string" }
    );
  } else {
    const check = validateApiVersionExpression(apiProp.value.value);
    if (!check.ok) {
      ctx.error(
        { start: apiProp.value.start, end: apiProp.value.end },
        "invalid-value",
        "invalidApiVersion",
        { reason: ctx.msg(check.reasonKey) }
      );
    }
  }

  return ctx.issues;
}

function validateVisualAsset(
  ctx: ValidationContext,
  prop: JsonProperty,
  fieldName: "icon" | "banner"
): void {
  if (prop.value.kind !== "object") {
    ctx.error(
      { start: prop.value.start, end: prop.value.end },
      "invalid-type",
      "expectedType",
      { field: fieldName, expected: "object" }
    );
    return;
  }

  const allowed = new Set(["type", "path", "block"]);
  const sub = indexObjectProperties(ctx, prop.value, allowed);
  const anchor = objectAnchorSpan(prop.value, prop.keySpan);

  // type (required, "image" | "text")
  const typeProp = sub.get("type");
  let assetType: "image" | "text" | undefined;
  if (!typeProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: `${fieldName}.type` });
  } else if (
    typeProp.value.kind !== "string" ||
    (typeProp.value.value !== "image" && typeProp.value.value !== "text")
  ) {
    ctx.error(
      { start: typeProp.value.start, end: typeProp.value.end },
      "invalid-value",
      "expectedAllowedValue",
      { field: `${fieldName}.type`, allowed: '"image"、"text"' }
    );
  } else {
    assetType = typeProp.value.value;
  }

  // path (required, non-empty string + extension match per doc)
  const pathProp = sub.get("path");
  if (!pathProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: `${fieldName}.path` });
  } else if (pathProp.value.kind !== "string") {
    ctx.error(
      { start: pathProp.value.start, end: pathProp.value.end },
      "invalid-type",
      "expectedType",
      { field: `${fieldName}.path`, expected: "string" }
    );
  } else if (pathProp.value.value.trim().length === 0) {
    ctx.error(
      { start: pathProp.value.start, end: pathProp.value.end },
      "invalid-value",
      "expectedNonEmptyString",
      { field: `${fieldName}.path` }
    );
  } else if (assetType) {
    const lower = pathProp.value.value.trim().toLowerCase();
    const validExts = assetType === "text" ? TEXT_EXTENSIONS : IMAGE_EXTENSIONS;
    if (!validExts.some((ext) => lower.endsWith(ext))) {
      ctx.error(
        { start: pathProp.value.start, end: pathProp.value.end },
        "invalid-value",
        "invalidAssetExtension",
        {
          field: `${fieldName}.path`,
          assetType,
          extensions: validExts.join("、"),
        }
      );
    }
  }

  // block (optional, "half_block" | "mix_block")
  const blockProp = sub.get("block");
  if (blockProp) {
    if (
      blockProp.value.kind !== "string" ||
      (blockProp.value.value !== "half_block" && blockProp.value.value !== "mix_block")
    ) {
      ctx.error(
        { start: blockProp.value.start, end: blockProp.value.end },
        "invalid-value",
        "expectedAllowedValue",
        { field: `${fieldName}.block`, allowed: '"half_block"、"mix_block"' }
      );
    }
  }
}

/** Validate `display.json` per `PACKAGE_GAME.md` / `PACKAGE_SCREENSAVER.md`. */
export function validateDisplayJson(text: string, locale: SupportedLocale): ManifestIssue[] {
  const ctx = new ValidationContext(locale);
  const root = parseRootObject(ctx, text);
  if (!root) {
    return ctx.issues;
  }

  const allowed = new Set(["title", "description", "author", "icon", "banner"]);
  const props = indexObjectProperties(ctx, root, allowed);
  const anchor = objectAnchorSpan(root);

  for (const field of ["title", "description", "author"] as const) {
    const prop = props.get(field);
    if (!prop) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field });
    } else {
      validateLanguageConfigTable(ctx, prop.value, field, prop.keySpan);
    }
  }

  const iconProp = props.get("icon");
  if (iconProp) {
    validateVisualAsset(ctx, iconProp, "icon");
  }
  const bannerProp = props.get("banner");
  if (bannerProp) {
    validateVisualAsset(ctx, bannerProp, "banner");
  }

  return ctx.issues;
}

function validateTargetFpsField(
  ctx: ValidationContext,
  fpsProp: JsonProperty | undefined
): void {
  if (!fpsProp) {
    return;
  }
  if (
    fpsProp.value.kind !== "number" ||
    !fpsProp.value.isInteger ||
    !TARGET_FPS_VALUES.has(fpsProp.value.value)
  ) {
    ctx.error(
      { start: fpsProp.value.start, end: fpsProp.value.end },
      "invalid-value",
      "expectedAllowedValue",
      { field: "target_fps", allowed: "30、60、120" }
    );
  }
}

/** Validate `game.json` per `PACKAGE_GAME.md`. */
export function validateGameJson(text: string, locale: SupportedLocale): ManifestIssue[] {
  const ctx = new ValidationContext(locale);
  const root = parseRootObject(ctx, text);
  if (!root) {
    return ctx.issues;
  }

  const allowed = new Set([
    "name",
    "detail",
    "command",
    "entry",
    "min_width",
    "min_height",
    "mouse",
    "truecolor",
    "target_fps",
    "language",
    "save_game",
    "best_score",
  ]);
  const props = indexObjectProperties(ctx, root, allowed);
  const anchor = objectAnchorSpan(root);

  for (const field of ["name", "detail"] as const) {
    const prop = props.get(field);
    if (!prop) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field });
    } else {
      validateLanguageConfigTable(ctx, prop.value, field, prop.keySpan);
    }
  }

  validateNonEmptyStringField(ctx, props.get("command"), "command", true, anchor);
  validateNonEmptyStringField(ctx, props.get("entry"), "entry", true, anchor);
  validateNonNegativeIntField(ctx, props.get("min_width"), "min_width", false, anchor);
  validateNonNegativeIntField(ctx, props.get("min_height"), "min_height", false, anchor);
  validateBooleanField(ctx, props.get("mouse"), "mouse", false, anchor);
  validateBooleanField(ctx, props.get("truecolor"), "truecolor", false, anchor);

  validateTargetFpsField(ctx, props.get("target_fps"));

  const langProp = props.get("language");
  if (!langProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "language" });
  } else if (langProp.value.kind !== "array") {
    ctx.error(
      { start: langProp.value.start, end: langProp.value.end },
      "invalid-type",
      "expectedType",
      { field: "language", expected: "string[]" }
    );
  } else {
    langProp.value.elements.forEach((elem, index) => {
      if (elem.kind !== "string" || elem.value.trim().length === 0) {
        ctx.error(
          { start: elem.start, end: elem.end },
          "invalid-value",
          "expectedNonEmptyString",
          { field: `language[${index}]` }
        );
      }
    });
  }

  validateBooleanField(ctx, props.get("save_game"), "save_game", false, anchor);

  const bestProp = props.get("best_score");
  if (bestProp) {
    if (bestProp.value.kind !== "object") {
      ctx.error(
        { start: bestProp.value.start, end: bestProp.value.end },
        "invalid-type",
        "expectedType",
        { field: "best_score", expected: "object" }
      );
    } else {
      const bestAllowed = new Set(["enable", "empty_text"]);
      const bestSub = indexObjectProperties(ctx, bestProp.value, bestAllowed);
      const bestAnchor = objectAnchorSpan(bestProp.value, bestProp.keySpan);

      validateBooleanField(ctx, bestSub.get("enable"), "best_score.enable", true, bestAnchor);
      const emptyTextProp = bestSub.get("empty_text");
      if (emptyTextProp) {
        validateLanguageConfigTable(
          ctx,
          emptyTextProp.value,
          "best_score.empty_text",
          emptyTextProp.keySpan
        );
      }
    }
  }

  return ctx.issues;
}

/** Validate `screensaver.json` per `PACKAGE_SCREENSAVER.md`. */
export function validateScreensaverJson(text: string, locale: SupportedLocale): ManifestIssue[] {
  const ctx = new ValidationContext(locale);
  const root = parseRootObject(ctx, text);
  if (!root) {
    return ctx.issues;
  }

  const allowed = new Set([
    "name",
    "command",
    "entry",
    "min_width",
    "min_height",
    "truecolor",
    "target_fps",
  ]);
  const props = indexObjectProperties(ctx, root, allowed);
  const anchor = objectAnchorSpan(root);

  const nameProp = props.get("name");
  if (!nameProp) {
    ctx.error(anchor, "missing-field", "missingRequiredField", { field: "name" });
  } else {
    validateLanguageConfigTable(ctx, nameProp.value, "name", nameProp.keySpan);
  }

  validateNonEmptyStringField(ctx, props.get("command"), "command", true, anchor);
  validateNonEmptyStringField(ctx, props.get("entry"), "entry", true, anchor);
  validateNonNegativeIntField(ctx, props.get("min_width"), "min_width", false, anchor);
  validateNonNegativeIntField(ctx, props.get("min_height"), "min_height", false, anchor);
  validateBooleanField(ctx, props.get("truecolor"), "truecolor", false, anchor);
  validateTargetFpsField(ctx, props.get("target_fps"));

  return ctx.issues;
}

/** Validate `actions.json` per `PACKAGE_GAME.md` and `KEY.md`. */
export function validateActionsJson(text: string, locale: SupportedLocale): ManifestIssue[] {
  const ctx = new ValidationContext(locale);
  const root = parseRootObject(ctx, text);
  if (!root) {
    return ctx.issues;
  }

  const actionsMap = indexObjectProperties(ctx, root);
  const actionAllowed = new Set(["description", "keys", "lock", "priority"]);

  for (const [actionId, actionProp] of actionsMap.entries()) {
    if (actionId.trim().length === 0) {
      ctx.error(actionProp.keySpan, "invalid-value", "actionIdEmpty");
    }
    if (actionProp.value.kind !== "object") {
      ctx.error(
        { start: actionProp.value.start, end: actionProp.value.end },
        "invalid-type",
        "expectedType",
        { field: actionId, expected: "object" }
      );
      continue;
    }

    const sub = indexObjectProperties(ctx, actionProp.value, actionAllowed);
    const anchor = objectAnchorSpan(actionProp.value, actionProp.keySpan);

    // description (required, Language Config Table)
    const descProp = sub.get("description");
    if (!descProp) {
      ctx.error(anchor, "missing-field", "missingRequiredField", {
        field: `${actionId}.description`,
      });
    } else {
      validateLanguageConfigTable(ctx, descProp.value, `${actionId}.description`, descProp.keySpan);
    }

    // keys (required, string[][], max 2x2)
    const keysProp = sub.get("keys");
    if (!keysProp) {
      ctx.error(anchor, "missing-field", "missingRequiredField", { field: `${actionId}.keys` });
    } else if (keysProp.value.kind !== "array") {
      ctx.error(
        { start: keysProp.value.start, end: keysProp.value.end },
        "invalid-type",
        "expectedType",
        { field: `${actionId}.keys`, expected: "string[][]" }
      );
    } else {
      if (keysProp.value.elements.length > 2) {
        ctx.error(
          { start: keysProp.value.start, end: keysProp.value.end },
          "invalid-value",
          "actionKeysTooManyBindings",
          { field: `${actionId}.keys` }
        );
      }
      keysProp.value.elements.forEach((bindingNode, bIdx) => {
        if (bindingNode.kind !== "array") {
          ctx.error(
            { start: bindingNode.start, end: bindingNode.end },
            "invalid-type",
            "actionKeysBindingMustBeArray",
            { field: `${actionId}.keys[${bIdx}]` }
          );
          return;
        }
        if (bindingNode.elements.length < 1 || bindingNode.elements.length > 2) {
          ctx.error(
            { start: bindingNode.start, end: bindingNode.end },
            "invalid-value",
            "actionKeysBindingLength",
            { field: `${actionId}.keys[${bIdx}]` }
          );
        }
        bindingNode.elements.forEach((keyNode, kIdx) => {
          if (keyNode.kind !== "string") {
            ctx.error(
              { start: keyNode.start, end: keyNode.end },
              "invalid-type",
              "expectedType",
              { field: `${actionId}.keys[${bIdx}][${kIdx}]`, expected: "string" }
            );
          } else if (!isValidPhysicalKeyCode(keyNode.value)) {
            ctx.error(
              { start: keyNode.start, end: keyNode.end },
              "invalid-value",
              "actionKeyInvalidCode",
              { field: `${actionId}.keys[${bIdx}][${kIdx}]`, code: keyNode.value }
            );
          }
        });
      });
    }

    // lock (optional, boolean)
    validateBooleanField(ctx, sub.get("lock"), `${actionId}.lock`, false, anchor);

    // priority (optional, integer)
    const prioProp = sub.get("priority");
    if (prioProp && (prioProp.value.kind !== "number" || !prioProp.value.isInteger)) {
      ctx.error(
        { start: prioProp.value.start, end: prioProp.value.end },
        "invalid-type",
        "expectedType",
        { field: `${actionId}.priority`, expected: "integer" }
      );
    }
  }

  return ctx.issues;
}

/**
 * Determine which root config filenames apply to the given package `type`.
 */
export function applicableConfigFiles(
  packageType: TuiGamePackageType | undefined
): readonly ManifestFileKind[] {
  if (packageType === "game") {
    return ["package.json", "display.json", "game.json", "actions.json"];
  }
  if (packageType === "screensaver") {
    return ["package.json", "display.json", "screensaver.json"];
  }
  // When `type` is missing/invalid in `package.json`, still validate `package.json` & `display.json`.
  return ["package.json", "display.json"];
}

/**
 * Validate a root config file if it belongs to the detected package type.
 */
export function validateManifestFile(
  fileKind: ManifestFileKind,
  packageType: TuiGamePackageType | undefined,
  text: string,
  locale: SupportedLocale
): ManifestIssue[] | undefined {
  if (!applicableConfigFiles(packageType).includes(fileKind)) {
    return undefined;
  }
  switch (fileKind) {
    case "package.json":
      return validatePackageJson(text, locale);
    case "display.json":
      return validateDisplayJson(text, locale);
    case "game.json":
      return validateGameJson(text, locale);
    case "screensaver.json":
      return validateScreensaverJson(text, locale);
    case "actions.json":
      return validateActionsJson(text, locale);
  }
}
