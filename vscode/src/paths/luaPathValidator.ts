import * as fs from "node:fs";
import * as path from "node:path";
import { SupportedLocale, formatMessage } from "../i18n";
import { LuaPathReference, scanLuaPathReferences } from "./luaPathScanner";
import { LuaPathApiRule } from "./luaPathSpec";
import {
  SafeRelativePath,
  SandboxPathErrorCode,
  classifyLinkTarget,
  inspectSandboxTarget,
  parseSafeRelativePath,
  withSafePathExtension,
} from "./sandboxPath";

/** Maximum Lua module source size enforced by `crates/service/lua/src/api/libraries/loader.rs`. */
export const MAX_LUA_MODULE_BYTES = 1024 * 1024;

export type LuaPathIssueSeverity = "error" | "warning";

/** A single path diagnostic located at a string literal in a Lua document. */
export interface LuaPathIssue {
  readonly severity: LuaPathIssueSeverity;
  readonly code: string;
  readonly message: string;
  readonly start: number;
  readonly end: number;
}

/** Resolved filesystem or URL target for Ctrl+Click navigation. */
export interface ResolvedLuaPathTarget {
  readonly kind: "file" | "directory" | "http-url";
  readonly target: string;
  readonly displayPath: string;
}

function isValidUtf8Buffer(buf: Buffer): boolean {
  try {
    new TextDecoder("utf-8", { fatal: true }).decode(buf);
    return true;
  } catch {
    return false;
  }
}

function formatSandboxErrorMessage(
  error: SandboxPathErrorCode,
  rule: LuaPathApiRule,
  rawPath: string,
  locale: SupportedLocale
): string {
  const rootDir = `${rule.root}/`;
  switch (error) {
    case "empty":
      return formatMessage(locale, "luaPathEmpty", { api: rule.callee });
    case "too-long":
      return formatMessage(locale, "luaPathTooLong", { api: rule.callee });
    case "contains-nul":
      return formatMessage(locale, "luaPathContainsNul", { api: rule.callee });
    case "absolute":
      return formatMessage(locale, "luaPathAbsoluteNotAllowed", {
        api: rule.callee,
        path: rawPath,
        rootDir,
      });
    case "parent-traversal":
      return formatMessage(locale, "luaPathParentTraversal", {
        api: rule.callee,
        path: rawPath,
        rootDir,
      });
    case "invalid-segment":
      return formatMessage(locale, "luaPathInvalidSegment", {
        api: rule.callee,
        path: rawPath,
      });
    case "escapes-root":
      return formatMessage(locale, "luaPathEscapesRoot", {
        api: rule.callee,
        path: rawPath,
        rootDir,
      });
    default:
      return formatMessage(locale, "luaPathInvalidSegment", {
        api: rule.callee,
        path: rawPath,
      });
  }
}

function formatExtensionList(extensions: readonly string[]): string {
  return extensions.map((ext) => `.${ext}`).join("、");
}

function buildDisplayPath(root: "scripts" | "assets", virtualPath: string): string {
  return virtualPath === "." ? `${root}/` : `${root}/${virtualPath}`;
}

interface CandidateMatch {
  readonly matchedPath: SafeRelativePath;
  readonly stat: ReturnType<typeof inspectSandboxTarget>;
}

/**
 * Resolve a parsed `SafeRelativePath` against `rootDir`, applying `autoExtensions`
 * when the user omitted an explicit extension (e.g. `loader.*` `.lua` or `image.load` `.png`/`.jpg`/`.jpeg`).
 */
function resolveWithAutoExtensions(
  rootDir: string,
  parsed: SafeRelativePath,
  rule: LuaPathApiRule
): CandidateMatch {
  if (!parsed.extension && rule.autoExtensions && rule.autoExtensions.length > 0) {
    let firstMissing: CandidateMatch | undefined;
    for (const ext of rule.autoExtensions) {
      const candidate = withSafePathExtension(parsed, ext);
      const stat = inspectSandboxTarget(rootDir, candidate);
      if (stat.status === "exists" || stat.status === "escapes-root") {
        return { matchedPath: candidate, stat };
      }
      if (!firstMissing) {
        firstMissing = { matchedPath: candidate, stat };
      }
    }
    return firstMissing ?? { matchedPath: parsed, stat: inspectSandboxTarget(rootDir, parsed) };
  }
  return { matchedPath: parsed, stat: inspectSandboxTarget(rootDir, parsed) };
}

/**
 * Resolve a static Lua API path literal to an existing file, directory, or HTTP(S) URL
 * (used by `DocumentLinkProvider` for Ctrl+Click navigation).
 */
export function resolveLuaPathTarget(
  packageRoot: string,
  rule: LuaPathApiRule,
  rawValue: string
): ResolvedLuaPathTarget | undefined {
  if (rule.allowHttpUrl) {
    const linkKind = classifyLinkTarget(rawValue);
    if (linkKind.kind === "http-url") {
      return {
        kind: "http-url",
        target: linkKind.url,
        displayPath: linkKind.url,
      };
    }
    if (linkKind.kind !== "relative-path") {
      return undefined;
    }
  }

  const parsed = parseSafeRelativePath(rawValue);
  if (!parsed.ok) {
    return undefined;
  }
  if (rule.disallowRoot && parsed.value.isRoot) {
    return undefined;
  }
  if (
    parsed.value.extension &&
    rule.allowedExtensions &&
    !rule.allowedExtensions.includes(parsed.value.extension.toLowerCase())
  ) {
    return undefined;
  }

  const rootDir = path.join(packageRoot, rule.root);
  const { matchedPath, stat } = resolveWithAutoExtensions(rootDir, parsed.value, rule);
  if (stat.status !== "exists" || !stat.resolvedPath) {
    return undefined;
  }
  if (stat.isFile) {
    return {
      kind: "file",
      target: stat.resolvedPath,
      displayPath: buildDisplayPath(rule.root, matchedPath.virtualPath),
    };
  }
  if (stat.isDirectory) {
    return {
      kind: "directory",
      target: stat.resolvedPath,
      displayPath: buildDisplayPath(rule.root, matchedPath.virtualPath),
    };
  }
  return undefined;
}

/** Validate a single static path reference against all three rule categories. */
export function validateLuaPathReference(
  packageRoot: string,
  ref: LuaPathReference,
  locale: SupportedLocale
): LuaPathIssue[] {
  const { rule, value } = ref;
  const start = ref.literalStart;
  const end = ref.literalEnd;
  const rootDirLabel = `${rule.root}/`;

  // 0. Special handling for `widget.link.*` HTTP/HTTPS URLs vs invalid URI schemes.
  if (rule.allowHttpUrl) {
    const linkClass = classifyLinkTarget(value);
    if (linkClass.kind === "http-url") {
      return [];
    }
    if (linkClass.kind === "invalid-url-scheme") {
      return [
        {
          severity: "error",
          code: "lua-path-invalid-url-scheme",
          message: formatMessage(locale, "luaPathInvalidLinkScheme", {
            api: rule.callee,
            scheme: linkClass.scheme,
          }),
          start,
          end,
        },
      ];
    }
    if (linkClass.kind === "invalid-url-format") {
      return [
        {
          severity: "error",
          code: "lua-path-invalid-url",
          message: formatMessage(locale, "luaPathInvalidLinkUrl", {
            api: rule.callee,
            path: value,
          }),
          start,
          end,
        },
      ];
    }
  }

  // 1. Path legality (`SafeRelativePath` + API-specific constraints).
  const parsed = parseSafeRelativePath(value);
  if (!parsed.ok) {
    return [
      {
        severity: "error",
        code: `lua-path-${parsed.error}`,
        message: formatSandboxErrorMessage(parsed.error, rule, value, locale),
        start,
        end,
      },
    ];
  }

  const safePath = parsed.value;
  if (rule.disallowRoot && safePath.isRoot) {
    return [
      {
        severity: "error",
        code: "lua-path-root-disallowed",
        message: formatMessage(locale, "luaPathRootDisallowed", {
          api: rule.callee,
          rootDir: rootDirLabel,
        }),
        start,
        end,
      },
    ];
  }

  if (rule.maxDepth !== undefined && safePath.segments.length > rule.maxDepth) {
    return [
      {
        severity: "error",
        code: "lua-path-max-depth",
        message: formatMessage(locale, "luaPathMaxDepthExceeded", {
          api: rule.callee,
          maxDepth: rule.maxDepth,
        }),
        start,
        end,
      },
    ];
  }

  // 2. File format / extension legality.
  if (
    safePath.extension !== undefined &&
    rule.allowedExtensions &&
    !rule.allowedExtensions.includes(safePath.extension.toLowerCase())
  ) {
    return [
      {
        severity: "error",
        code: "lua-path-invalid-extension",
        message: formatMessage(locale, "luaPathInvalidExtension", {
          api: rule.callee,
          ext: `.${safePath.extension}`,
          allowed: formatExtensionList(rule.allowedExtensions),
        }),
        start,
        end,
      },
    ];
  }

  // 3. Filesystem existence, sandbox escape, target type, and Lua module content checks.
  const rootDir = path.join(packageRoot, rule.root);
  const { matchedPath, stat } = resolveWithAutoExtensions(rootDir, safePath, rule);
  const displayPath = buildDisplayPath(rule.root, matchedPath.virtualPath);

  if (stat.status === "escapes-root") {
    return [
      {
        severity: "error",
        code: "lua-path-escapes-root",
        message: formatSandboxErrorMessage("escapes-root", rule, value, locale),
        start,
        end,
      },
    ];
  }

  if (stat.status === "root-unavailable") {
    if (rule.missingSeverity !== "none") {
      return [
        {
          severity: rule.missingSeverity,
          code: "lua-path-root-missing",
          message: formatMessage(locale, "luaPathRootDirMissing", {
            api: rule.callee,
            rootDir: rootDirLabel,
          }),
          start,
          end,
        },
      ];
    }
    return [];
  }

  if (stat.status === "exists") {
    // Check file vs directory mismatches.
    if ((rule.targetKind === "file" || rule.targetKind === "writable-file") && !stat.isFile) {
      return [
        {
          severity: "error",
          code: "lua-path-not-file",
          message: formatMessage(locale, "luaPathNotFile", {
            api: rule.callee,
            resolvedPath: displayPath,
          }),
          start,
          end,
        },
      ];
    }
    if (
      (rule.targetKind === "directory" || rule.targetKind === "writable-directory") &&
      !stat.isDirectory
    ) {
      return [
        {
          severity: "error",
          code: "lua-path-not-directory",
          message: formatMessage(locale, "luaPathNotDirectory", {
            api: rule.callee,
            resolvedPath: displayPath,
          }),
          start,
          end,
        },
      ];
    }

    // Extra format checks for `loader.*` modules matching `loader.rs`.
    if (rule.validateLuaModuleContent && stat.resolvedPath) {
      try {
        const bytes = fs.readFileSync(stat.resolvedPath);
        if (bytes.length > MAX_LUA_MODULE_BYTES) {
          return [
            {
              severity: "error",
              code: "lua-module-too-large",
              message: formatMessage(locale, "luaModuleTooLarge", {
                resolvedPath: displayPath,
              }),
              start,
              end,
            },
          ];
        }
        if (bytes.length > 0 && bytes[0] === 0x1b) {
          return [
            {
              severity: "error",
              code: "lua-module-bytecode",
              message: formatMessage(locale, "luaModuleBytecodeNotAllowed", {
                resolvedPath: displayPath,
              }),
              start,
              end,
            },
          ];
        }
        if (!isValidUtf8Buffer(bytes)) {
          return [
            {
              severity: "error",
              code: "lua-module-invalid-utf8",
              message: formatMessage(locale, "luaModuleInvalidUtf8", {
                resolvedPath: displayPath,
              }),
              start,
              end,
            },
          ];
        }
      } catch {
        // Ignore transient read failures.
      }
    }

    return [];
  }

  // `stat.status === "missing"`
  if (rule.targetKind === "writable-file") {
    // Target file itself need not exist yet, but parent directory must exist and be a directory.
    if (!stat.parentExists) {
      const parentVirtual =
        safePath.segments.length > 1
          ? `${rule.root}/${safePath.segments.slice(0, -1).join("/")}/`
          : rootDirLabel;
      return [
        {
          severity: "warning",
          code: "lua-path-parent-missing",
          message: formatMessage(locale, "luaPathParentDirMissing", {
            api: rule.callee,
            parentPath: parentVirtual,
          }),
          start,
          end,
        },
      ];
    }
    if (!stat.parentIsDirectory) {
      const parentVirtual =
        safePath.segments.length > 1
          ? `${rule.root}/${safePath.segments.slice(0, -1).join("/")}`
          : rootDirLabel;
      return [
        {
          severity: "error",
          code: "lua-path-parent-not-directory",
          message: formatMessage(locale, "luaPathParentNotDirectory", {
            api: rule.callee,
            parentPath: parentVirtual,
          }),
          start,
          end,
        },
      ];
    }
    return [];
  }

  if (rule.missingSeverity === "none") {
    return [];
  }

  // Missing target diagnostics tailored to API category.
  if (rule.root === "scripts") {
    return [
      {
        severity: rule.missingSeverity,
        code: "lua-module-not-found",
        message: formatMessage(locale, "luaModuleNotFound", {
          api: rule.callee,
          resolvedPath: displayPath,
        }),
        start,
        end,
      },
    ];
  }

  if (rule.autoExtensions && rule.autoExtensions.length > 1 && !safePath.extension) {
    const tried = rule.autoExtensions
      .map((ext) => `${rule.root}/${withSafePathExtension(safePath, ext).virtualPath}`)
      .join(" / ");
    return [
      {
        severity: rule.missingSeverity,
        code: "lua-image-not-found",
        message: formatMessage(locale, "luaImageAutoExtNotFound", {
          api: rule.callee,
          candidates: tried,
        }),
        start,
        end,
      },
    ];
  }

  if (rule.targetKind === "directory") {
    return [
      {
        severity: rule.missingSeverity,
        code: "lua-dir-not-found",
        message: formatMessage(locale, "luaDirNotFound", {
          api: rule.callee,
          resolvedPath: displayPath,
        }),
        start,
        end,
      },
    ];
  }

  return [
    {
      severity: rule.missingSeverity,
      code: "lua-asset-not-found",
      message: formatMessage(locale, "luaAssetNotFound", {
        api: rule.callee,
        resolvedPath: displayPath,
      }),
      start,
      end,
    },
  ];
}

/**
 * Scan and validate all static path arguments in a Lua source file against `packageRoot`.
 */
export function validateLuaDocumentPaths(
  packageRoot: string,
  luaSource: string,
  locale: SupportedLocale
): LuaPathIssue[] {
  const refs = scanLuaPathReferences(luaSource);
  const issues: LuaPathIssue[] = [];
  for (const ref of refs) {
    issues.push(...validateLuaPathReference(packageRoot, ref, locale));
  }
  return issues;
}
