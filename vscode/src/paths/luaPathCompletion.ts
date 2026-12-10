import * as fs from "node:fs";
import * as path from "node:path";
import { LuaPathApiRule } from "./luaPathSpec";
import { extractFileExtension, isWithinCanonicalRoot } from "./sandboxPath";

const MAX_COMPLETION_ENTRIES = 500;
const MAX_WALK_DEPTH = 16;

export interface LuaPathCompletionCandidate {
  /** Display label & inserted path (files include extension, directories end with `/`). */
  readonly label: string;
  readonly insertText: string;
  readonly kind: "file" | "directory";
  /** Relative display detail such as `scripts/helper.lua` or `assets/images/`. */
  readonly detail: string;
  readonly sortText: string;
}

function matchesRuleFile(rule: LuaPathApiRule, fileName: string): boolean {
  if (rule.completionMode === "directory-only") {
    return false;
  }
  if (!rule.allowedExtensions || rule.allowedExtensions.length === 0) {
    return true;
  }
  const ext = extractFileExtension(fileName);
  return ext !== undefined && rule.allowedExtensions.includes(ext.toLowerCase());
}

function normalizeAbsoluteForCompare(target: string): string {
  const resolved = path.resolve(target);
  return process.platform === "win32" ? resolved.toLowerCase() : resolved;
}

/**
 * Collect filesystem completion candidates under `<packageRoot>/<rule.root>/` for a Lua API
 * path string literal. Files always include their extension (e.g. `helper.lua`) and
 * directories end with `/` so both are clearly distinguished.
 */
export function collectLuaPathCompletionCandidates(
  packageRoot: string,
  rule: LuaPathApiRule,
  typedPrefix: string,
  currentFilePath?: string
): LuaPathCompletionCandidate[] {
  // Skip local asset completion if user is already typing an HTTP(S) URL in `widget.link.*`.
  if (rule.allowHttpUrl && /^https?:/i.test(typedPrefix.trim())) {
    return [];
  }

  const rootDir = path.join(packageRoot, rule.root);
  let canonicalRoot: string;
  try {
    canonicalRoot = fs.realpathSync(rootDir);
    if (!fs.statSync(canonicalRoot).isDirectory()) {
      return [];
    }
  } catch {
    return [];
  }

  const preserveDotSlash = typedPrefix.startsWith("./") || typedPrefix.startsWith(".\\");
  const normalizedPrefix = typedPrefix
    .replace(/\\/g, "/")
    .replace(/^(?:\.\/)+/, "")
    .toLowerCase();

  const currentFileNorm =
    rule.root === "scripts" && currentFilePath
      ? normalizeAbsoluteForCompare(currentFilePath)
      : undefined;

  const candidates: LuaPathCompletionCandidate[] = [];
  const visitedDirs = new Set<string>([normalizeAbsoluteForCompare(canonicalRoot)]);

  // Offer `.` for directory APIs that allow referencing the `assets/` root itself.
  if (rule.completionMode === "directory-only" && !rule.disallowRoot && normalizedPrefix.length === 0) {
    candidates.push({
      label: ".",
      insertText: ".",
      kind: "directory",
      detail: `${rule.root}/`,
      sortText: "0_.",
    });
  }

  const walk = (dirPath: string, relPrefix: string, depth: number): void => {
    if (depth > MAX_WALK_DEPTH || candidates.length >= MAX_COMPLETION_ENTRIES) {
      return;
    }
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(dirPath, { withFileTypes: true });
    } catch {
      return;
    }

    // Sort directories and files alphabetically for deterministic output.
    entries.sort((a, b) => a.name.localeCompare(b.name));

    for (const entry of entries) {
      if (candidates.length >= MAX_COMPLETION_ENTRIES) {
        return;
      }
      const fullPath = path.join(dirPath, entry.name);
      let canonicalEntry: string;
      let stat: fs.Stats;
      try {
        canonicalEntry = fs.realpathSync(fullPath);
        if (!isWithinCanonicalRoot(canonicalRoot, canonicalEntry)) {
          continue;
        }
        stat = fs.statSync(canonicalEntry);
      } catch {
        continue;
      }

      const relPath = relPrefix ? `${relPrefix}/${entry.name}` : entry.name;

      if (stat.isDirectory()) {
        const dirKey = normalizeAbsoluteForCompare(canonicalEntry);
        if (visitedDirs.has(dirKey)) {
          continue;
        }
        visitedDirs.add(dirKey);

        const dirLabel = `${relPath}/`;
        const formatted = preserveDotSlash ? `./${dirLabel}` : dirLabel;
        if (normalizedPrefix.length === 0 || dirLabel.toLowerCase().includes(normalizedPrefix)) {
          const priority = rule.completionMode === "directory-only" ? "0" : "2";
          candidates.push({
            label: formatted,
            insertText: formatted,
            kind: "directory",
            detail: `${rule.root}/${dirLabel}`,
            sortText: `${priority}_${String(depth).padStart(2, "0")}_${dirLabel.toLowerCase()}`,
          });
        }
        walk(canonicalEntry, relPath, depth + 1);
      } else if (stat.isFile()) {
        if (!matchesRuleFile(rule, entry.name)) {
          continue;
        }
        // Avoid suggesting the current script inside `loader.*` to prevent cyclic imports.
        if (currentFileNorm && normalizeAbsoluteForCompare(canonicalEntry) === currentFileNorm) {
          continue;
        }
        const formatted = preserveDotSlash ? `./${relPath}` : relPath;
        if (normalizedPrefix.length === 0 || relPath.toLowerCase().includes(normalizedPrefix)) {
          const priority =
            rule.completionMode === "lua-module" ||
            rule.completionMode === "image" ||
            rule.completionMode === "file-preferred"
              ? "1"
              : "1";
          candidates.push({
            label: formatted,
            insertText: formatted,
            kind: "file",
            detail: `${rule.root}/${relPath}`,
            sortText: `${priority}_${String(depth).padStart(2, "0")}_${relPath.toLowerCase()}`,
          });
        }
      }
    }
  };

  walk(canonicalRoot, "", 0);
  return candidates;
}
