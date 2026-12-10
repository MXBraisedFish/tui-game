import { MAX_CREATE_DIR_DEPTH } from "./sandboxPath";

export type PathApiRoot = "scripts" | "assets";

export type PathTargetKind =
  | "file"
  | "directory"
  | "any"
  | "writable-file"
  | "writable-directory"
  | "removable";

export type MissingSeverity = "error" | "warning" | "none";

export type PathCompletionMode =
  | "lua-module"
  | "image"
  | "file-preferred"
  | "directory-only"
  | "any-asset";

/** Declarative path validation and completion rule for a TUI GAME Lua API method. */
export interface LuaPathApiRule {
  /** Dotted API callee name, e.g. `"loader.require"` or `"widget.link.create"`. */
  readonly callee: string;
  /** 0-based positional argument index (for direct path arguments). */
  readonly argIndex?: number;
  /** 0-based argument index of the options table containing `optionKey`. */
  readonly optionTableArgIndex?: number;
  /** Field name inside the options table (e.g. `"link"` for `widget.link.set`). */
  readonly optionKey?: string;
  /** Sandbox root directory (`scripts/` or `assets/`). */
  readonly root: PathApiRoot;
  /** Required filesystem target kind. */
  readonly targetKind: PathTargetKind;
  /** Diagnostic severity when the target (or parent directory for `writable-file`) is missing. */
  readonly missingSeverity: MissingSeverity;
  /** Allowed lowercase file extensions without leading dot. Omit to allow any extension. */
  readonly allowedExtensions?: readonly string[];
  /** Extensions tried in order when the path omits an extension. */
  readonly autoExtensions?: readonly string[];
  /** Disallow paths that normalize to the sandbox root itself (`.` / `./`). */
  readonly disallowRoot?: boolean;
  /** Enforce Lua module content rules (no `0x1b` bytecode, valid UTF-8, `<= 1 MiB`). */
  readonly validateLuaModuleContent?: boolean;
  /** Maximum nested directory segment count (for `file.create_dir`). */
  readonly maxDepth?: number;
  /** Permit `http://` and `https://` URLs in addition to relative paths under `assets/`. */
  readonly allowHttpUrl?: boolean;
  /** Candidate filtering strategy for string path completion. */
  readonly completionMode: PathCompletionMode;
}

/**
 * Complete registry of TUI GAME Lua APIs that accept filesystem paths or link targets.
 * To support a future path-taking API, append one entry here.
 */
export const LUA_PATH_API_RULES: readonly LuaPathApiRule[] = Object.freeze([
  {
    callee: "loader.require",
    argIndex: 0,
    root: "scripts",
    targetKind: "file",
    missingSeverity: "error",
    allowedExtensions: ["lua"],
    autoExtensions: ["lua"],
    disallowRoot: true,
    validateLuaModuleContent: true,
    completionMode: "lua-module",
  },
  {
    callee: "loader.dofile",
    argIndex: 0,
    root: "scripts",
    targetKind: "file",
    missingSeverity: "error",
    allowedExtensions: ["lua"],
    autoExtensions: ["lua"],
    disallowRoot: true,
    validateLuaModuleContent: true,
    completionMode: "lua-module",
  },
  {
    callee: "loader.loadfile",
    argIndex: 0,
    root: "scripts",
    targetKind: "file",
    missingSeverity: "error",
    allowedExtensions: ["lua"],
    autoExtensions: ["lua"],
    disallowRoot: true,
    validateLuaModuleContent: true,
    completionMode: "lua-module",
  },
  {
    callee: "image.load",
    argIndex: 0,
    root: "assets",
    targetKind: "file",
    missingSeverity: "error",
    allowedExtensions: ["png", "jpg", "jpeg"],
    autoExtensions: ["png", "jpg", "jpeg"],
    disallowRoot: true,
    completionMode: "image",
  },
  {
    callee: "file.read",
    argIndex: 0,
    root: "assets",
    targetKind: "file",
    missingSeverity: "warning",
    disallowRoot: true,
    completionMode: "file-preferred",
  },
  {
    callee: "file.write",
    argIndex: 0,
    root: "assets",
    targetKind: "writable-file",
    missingSeverity: "warning",
    disallowRoot: true,
    completionMode: "file-preferred",
  },
  {
    callee: "file.list_dir",
    argIndex: 0,
    root: "assets",
    targetKind: "directory",
    missingSeverity: "warning",
    disallowRoot: false,
    completionMode: "directory-only",
  },
  {
    callee: "file.create_dir",
    argIndex: 0,
    root: "assets",
    targetKind: "writable-directory",
    missingSeverity: "none",
    disallowRoot: false,
    maxDepth: MAX_CREATE_DIR_DEPTH,
    completionMode: "directory-only",
  },
  {
    callee: "file.remove",
    argIndex: 0,
    root: "assets",
    targetKind: "removable",
    missingSeverity: "warning",
    disallowRoot: true,
    completionMode: "any-asset",
  },
  {
    callee: "file.exists",
    argIndex: 0,
    root: "assets",
    targetKind: "any",
    missingSeverity: "none",
    disallowRoot: false,
    completionMode: "any-asset",
  },
  {
    callee: "widget.link.create",
    argIndex: 1,
    root: "assets",
    targetKind: "any",
    missingSeverity: "warning",
    disallowRoot: false,
    allowHttpUrl: true,
    completionMode: "any-asset",
  },
  {
    callee: "widget.link.set",
    optionTableArgIndex: 1,
    optionKey: "link",
    root: "assets",
    targetKind: "any",
    missingSeverity: "warning",
    disallowRoot: false,
    allowHttpUrl: true,
    completionMode: "any-asset",
  },
]);

const RULES_BY_CALLEE = new Map<string, LuaPathApiRule>();
for (const rule of LUA_PATH_API_RULES) {
  RULES_BY_CALLEE.set(rule.callee, rule);
}

/** Look up a path API rule by dotted callee name. */
export function getLuaPathApiRule(callee: string): LuaPathApiRule | undefined {
  return RULES_BY_CALLEE.get(callee);
}
