import * as fs from "node:fs";
import * as path from "node:path";

/** Maximum byte length permitted by `tg_core_sandbox_path::SafeRelativePath`. */
export const MAX_VIRTUAL_PATH_BYTES = 8192;

/** Maximum directory depth enforced by TUI GAME `file.create_dir` (see `format/SAFE.md`). */
export const MAX_CREATE_DIR_DEPTH = 32;

/** Error codes matching `tg_core_sandbox_path::SandboxPathError`. */
export type SandboxPathErrorCode =
  | "empty"
  | "too-long"
  | "contains-nul"
  | "absolute"
  | "parent-traversal"
  | "invalid-segment"
  | "root-unavailable"
  | "not-found"
  | "parent-unavailable"
  | "escapes-root"
  | "not-file"
  | "not-directory";

/** Normalized relative path constrained to a TUI GAME sandbox root (`scripts/` or `assets/`). */
export interface SafeRelativePath {
  readonly segments: readonly string[];
  /** Canonical forward-slash path, or `"."` when pointing to the root itself. */
  readonly virtualPath: string;
  /** True when the normalized path denotes the sandbox root itself. */
  readonly isRoot: boolean;
  /** File extension without leading dot (Rust `Path::extension()` semantics). */
  readonly extension: string | undefined;
}

export type ParseSafePathResult =
  | { readonly ok: true; readonly value: SafeRelativePath }
  | { readonly ok: false; readonly error: SandboxPathErrorCode };

const RESERVED_WINDOWS_NAMES = new Set(["CON", "PRN", "AUX", "NUL"]);

/**
 * Extract the extension of a filename matching Rust `Path::extension()` semantics:
 * a leading dot alone (e.g. `.gitignore`) has no extension; trailing dots are already
 * rejected by portable segment validation.
 */
export function extractFileExtension(fileName: string): string | undefined {
  const dotIdx = fileName.lastIndexOf(".");
  if (dotIdx <= 0 || dotIdx === fileName.length - 1) {
    return undefined;
  }
  return fileName.slice(dotIdx + 1);
}

/** Validate a single portable path segment (Windows + POSIX safe). */
export function isValidPortableSegment(segment: string): boolean {
  if (/[<>:"|?*]/.test(segment)) {
    return false;
  }
  if (segment.endsWith(" ") || segment.endsWith(".")) {
    return false;
  }
  const dotIdx = segment.indexOf(".");
  const stem = (dotIdx >= 0 ? segment.slice(0, dotIdx) : segment).toUpperCase();
  if (RESERVED_WINDOWS_NAMES.has(stem)) {
    return false;
  }
  if (stem.length === 4 && (stem.startsWith("COM") || stem.startsWith("LPT"))) {
    const code = stem.charCodeAt(3);
    if (code >= 49 /* '1' */ && code <= 57 /* '9' */) {
      return false;
    }
  }
  return true;
}

/**
 * Parse and normalize a portable relative path strictly matching
 * `crates/core/sandbox_path/src/lib.rs` (`SafeRelativePath::parse`).
 */
export function parseSafeRelativePath(input: string): ParseSafePathResult {
  if (input.length === 0) {
    return { ok: false, error: "empty" };
  }
  if (Buffer.byteLength(input, "utf8") > MAX_VIRTUAL_PATH_BYTES) {
    return { ok: false, error: "too-long" };
  }
  if (input.includes("\0")) {
    return { ok: false, error: "contains-nul" };
  }

  const portable = input.replace(/\\/g, "/");
  if (portable.startsWith("/") || /^[A-Za-z]:(?:\/|$)/.test(portable)) {
    return { ok: false, error: "absolute" };
  }

  const segments: string[] = [];
  for (const segment of portable.split("/")) {
    if (segment === "" || segment === ".") {
      continue;
    }
    if (segment === "..") {
      return { ok: false, error: "parent-traversal" };
    }
    if (!isValidPortableSegment(segment)) {
      return { ok: false, error: "invalid-segment" };
    }
    segments.push(segment);
  }

  const virtualPath = segments.length === 0 ? "." : segments.join("/");
  const last = segments.length > 0 ? segments[segments.length - 1] : undefined;
  return {
    ok: true,
    value: {
      segments,
      virtualPath,
      isRoot: segments.length === 0,
      extension: last ? extractFileExtension(last) : undefined,
    },
  };
}

/** Return a copy of `safePath` with its last segment's extension replaced or appended. */
export function withSafePathExtension(
  safePath: SafeRelativePath,
  extension: string
): SafeRelativePath {
  if (safePath.segments.length === 0) {
    return safePath;
  }
  const cleanExt = extension.replace(/^\.+/, "");
  const nextSegments = [...safePath.segments];
  const last = nextSegments[nextSegments.length - 1];
  const existingExt = extractFileExtension(last);
  const stem = existingExt ? last.slice(0, last.length - existingExt.length - 1) : last;
  nextSegments[nextSegments.length - 1] = cleanExt.length > 0 ? `${stem}.${cleanExt}` : stem;
  return {
    segments: nextSegments,
    virtualPath: nextSegments.join("/"),
    isRoot: false,
    extension: cleanExt.length > 0 ? cleanExt : undefined,
  };
}

/** Normalize a path for containment checks across Windows and POSIX. */
function normalizeForCompare(target: string): string {
  const resolved = path.resolve(target).replace(/[\\/]+$/, "");
  return process.platform === "win32" ? resolved.toLowerCase() : resolved;
}

/** Return true if `candidate` equals `canonicalRoot` or resides strictly inside it. */
export function isWithinCanonicalRoot(canonicalRoot: string, candidate: string): boolean {
  const normRoot = normalizeForCompare(canonicalRoot);
  const normCand = normalizeForCompare(candidate);
  if (normCand === normRoot) {
    return true;
  }
  return normCand.startsWith(`${normRoot}${path.sep}`);
}

export interface SandboxStatResult {
  readonly status: "exists" | "missing" | "root-unavailable" | "escapes-root";
  readonly resolvedPath?: string;
  readonly isFile?: boolean;
  readonly isDirectory?: boolean;
  /** Whether the immediate parent directory exists inside the sandbox root (when target is missing). */
  readonly parentExists?: boolean;
  readonly parentIsDirectory?: boolean;
}

/**
 * Inspect `relative` under `rootDir` while verifying that realpaths (including symlinks)
 * never escape `rootDir`.
 */
export function inspectSandboxTarget(
  rootDir: string,
  relative: SafeRelativePath
): SandboxStatResult {
  let canonicalRoot: string;
  try {
    canonicalRoot = fs.realpathSync(rootDir);
    if (!fs.statSync(canonicalRoot).isDirectory()) {
      return { status: "root-unavailable" };
    }
  } catch {
    return { status: "root-unavailable" };
  }

  const candidate = path.join(canonicalRoot, ...relative.segments);

  // Check if the candidate exists (following symlinks, matching Rust `candidate.exists()`).
  if (fs.existsSync(candidate)) {
    try {
      const canonicalCandidate = fs.realpathSync(candidate);
      if (!isWithinCanonicalRoot(canonicalRoot, canonicalCandidate)) {
        return { status: "escapes-root" };
      }
      const stat = fs.statSync(canonicalCandidate);
      return {
        status: "exists",
        resolvedPath: canonicalCandidate,
        isFile: stat.isFile(),
        isDirectory: stat.isDirectory(),
        parentExists: true,
        parentIsDirectory: true,
      };
    } catch {
      return { status: "missing", resolvedPath: candidate };
    }
  }

  // Target is missing: walk up to the nearest existing ancestor to detect symlink escapes.
  let existing = candidate;
  while (!fs.existsSync(existing)) {
    const parent = path.dirname(existing);
    if (parent === existing) {
      return { status: "escapes-root" };
    }
    existing = parent;
  }
  try {
    const canonicalAncestor = fs.realpathSync(existing);
    if (!isWithinCanonicalRoot(canonicalRoot, canonicalAncestor)) {
      return { status: "escapes-root" };
    }
  } catch {
    return { status: "escapes-root" };
  }

  // Check immediate parent directory state (important for `file.write`).
  const parentDir = path.dirname(candidate);
  let parentExists = false;
  let parentIsDirectory = false;
  if (fs.existsSync(parentDir)) {
    try {
      const canonicalParent = fs.realpathSync(parentDir);
      if (!isWithinCanonicalRoot(canonicalRoot, canonicalParent)) {
        return { status: "escapes-root" };
      }
      parentExists = true;
      parentIsDirectory = fs.statSync(canonicalParent).isDirectory();
    } catch {
      parentExists = false;
      parentIsDirectory = false;
    }
  }

  return {
    status: "missing",
    resolvedPath: candidate,
    parentExists,
    parentIsDirectory,
  };
}

export type LinkTargetClassification =
  | { readonly kind: "http-url"; readonly url: string }
  | { readonly kind: "invalid-url-scheme"; readonly scheme: string }
  | { readonly kind: "invalid-url-format" }
  | { readonly kind: "relative-path" };

/**
 * Classify a `widget.link` target matching `crates/service/widget/.../hyperlink/target.rs`.
 * Accepts `http://` / `https://` URLs with a valid host, rejects other URI schemes,
 * and delegates non-URL strings to `SafeRelativePath` validation.
 */
export function classifyLinkTarget(raw: string): LinkTargetClassification {
  const trimmed = raw.trim();
  // Exclude Windows drive prefixes (`C:\...`, `C:/...`) so they are reported as absolute paths.
  if (/^[A-Za-z]:(?:[\\/]|$)/.test(trimmed)) {
    return { kind: "relative-path" };
  }
  const schemeMatch = /^([A-Za-z][A-Za-z0-9+.-]*):(.*)$/.exec(trimmed);
  if (!schemeMatch) {
    return { kind: "relative-path" };
  }
  const scheme = schemeMatch[1].toLowerCase();
  const rest = schemeMatch[2];
  if (scheme !== "http" && scheme !== "https") {
    return { kind: "invalid-url-scheme", scheme };
  }
  if (!rest.startsWith("//")) {
    return { kind: "invalid-url-format" };
  }
  try {
    const parsed = new URL(trimmed);
    if ((parsed.protocol === "http:" || parsed.protocol === "https:") && parsed.hostname.length > 0) {
      return { kind: "http-url", url: parsed.toString() };
    }
    return { kind: "invalid-url-format" };
  } catch {
    return { kind: "invalid-url-format" };
  }
}
