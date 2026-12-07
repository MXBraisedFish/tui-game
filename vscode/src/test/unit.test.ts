import test from "node:test";
import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

import { isTuiGameFolder, isTuiGamePackageManifest } from "../projectDetector";
import {
  NPM_EXCLUDE_GLOB,
  TUI_GAME_PACKAGE_LANGUAGE_ID,
  mergeFileAssociation,
  mergeNpmExclude,
  mergeStringArray,
  removeFileAssociation,
  removeFromStringArray,
  removeNpmExclude,
} from "../npmConfig";
import {
  TUI_GAME_DISABLED_BUILTINS,
  mergeRuntimeBuiltin,
  mergeRuntimeSpecial,
  mergeWorkspaceLibrary,
  removeWorkspaceLibrary,
  toLuaLsPath,
} from "../luaConfig";
import {
  MOD_DECLARATION,
  MOD_DEFAULT_LIBRARY,
  MOD_DEPRECATED,
  MOD_READONLY,
  TOKEN_TYPE_ENUM_MEMBER,
  TOKEN_TYPE_FUNCTION,
  TOKEN_TYPE_NAMESPACE,
  TOKEN_TYPE_VARIABLE,
  tokenizeTuiGameLua,
} from "../luaLexer";

test("projectDetector recognizes exact \"package\": \"tui game\" manifests", () => {
  assert.equal(
    isTuiGamePackageManifest('{"package": "tui game", "mod_id": "demo"}'),
    true
  );
  // UTF-8 BOM tolerance
  assert.equal(
    isTuiGamePackageManifest('\uFEFF{"package": "tui game"}'),
    true
  );
  // Standard npm package.json must NOT match
  assert.equal(
    isTuiGamePackageManifest('{"name": "my-app", "version": "1.0.0"}'),
    false
  );
  assert.equal(isTuiGamePackageManifest('{"package": "other"}'), false);
  assert.equal(isTuiGamePackageManifest('["tui game"]'), false);
  assert.equal(isTuiGamePackageManifest("not json"), false);
});

test("projectDetector detects temporary TUI GAME and non-TUI-GAME folders", async () => {
  const tmpDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tg-ide-test-"));
  try {
    assert.equal(await isTuiGameFolder(tmpDir), false);

    await fs.promises.writeFile(
      path.join(tmpDir, "package.json"),
      JSON.stringify({ name: "normal-node-pkg", version: "1.0.0" }),
      "utf8"
    );
    assert.equal(await isTuiGameFolder(tmpDir), false);

    await fs.promises.writeFile(
      path.join(tmpDir, "package.json"),
      JSON.stringify({ package: "tui game", mod_id: "sample" }),
      "utf8"
    );
    assert.equal(await isTuiGameFolder(tmpDir), true);
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("npmConfig merges and reverts settings non-destructively", () => {
  const ex1 = mergeNpmExclude(undefined);
  assert.equal(ex1.changed, true);
  assert.equal(ex1.value, NPM_EXCLUDE_GLOB);
  assert.equal(mergeNpmExclude(ex1.value).changed, false);

  const ex2 = mergeNpmExclude("sub/package.json");
  assert.deepEqual(ex2.value, ["sub/package.json", NPM_EXCLUDE_GLOB]);
  const rev2 = removeNpmExclude(ex2.value);
  assert.deepEqual(rev2.value, ["sub/package.json"]);

  const arr = mergeStringArray(["a"], NPM_EXCLUDE_GLOB);
  assert.deepEqual(arr.value, ["a", NPM_EXCLUDE_GLOB]);
  assert.deepEqual(removeFromStringArray(arr.value, NPM_EXCLUDE_GLOB).value, ["a"]);

  const assoc = mergeFileAssociation(
    { "*.txt": "plaintext" },
    "package.json",
    TUI_GAME_PACKAGE_LANGUAGE_ID
  );
  assert.deepEqual(assoc.value, {
    "*.txt": "plaintext",
    "package.json": TUI_GAME_PACKAGE_LANGUAGE_ID,
  });
  const assocRev = removeFileAssociation(
    assoc.value,
    "package.json",
    TUI_GAME_PACKAGE_LANGUAGE_ID
  );
  assert.deepEqual(assocRev.value, { "*.txt": "plaintext" });
});

test("luaConfig disables native stdlibs, keeps builtin types, and manages library paths", () => {
  const builtin = mergeRuntimeBuiltin(undefined);
  assert.equal(builtin.changed, true);
  assert.equal(builtin.value.basic, "disable");
  assert.equal(builtin.value.io, "disable");
  assert.equal(builtin.value.string, "disable");
  assert.equal(builtin.value.builtin, "enable");
  assert.equal(
    Object.keys(builtin.value).length,
    Object.keys(TUI_GAME_DISABLED_BUILTINS).length
  );

  const special = mergeRuntimeSpecial({ "custom.req": "require" });
  assert.equal(special.value["loader.require"], "require");
  assert.equal(special.value["loader.dofile"], "dofile");
  assert.equal(special.value["loader.loadfile"], "loadfile");
  assert.equal(special.value["custom.req"], "require");

  const oldPath = toLuaLsPath(path.join(os.tmpdir(), "old-ext", "lua-meta", "library"));
  const newPath = toLuaLsPath(path.join(os.tmpdir(), "new-ext", "lua-meta", "library"));

  const lib1 = mergeWorkspaceLibrary(["/user/lib", oldPath], newPath, oldPath);
  assert.equal(lib1.changed, true);
  assert.deepEqual(lib1.value, ["/user/lib", newPath]);
  assert.equal(mergeWorkspaceLibrary(lib1.value, newPath).changed, false);

  const libRev = removeWorkspaceLibrary(lib1.value, [newPath]);
  assert.equal(libRev.changed, true);
  assert.deepEqual(libRev.value, ["/user/lib"]);
});

test("luaLexer highlights TUI GAME APIs, lifecycle callbacks, and removed native APIs accurately", () => {
  const sample = [
    "-- print(io.open('ignored'))",
    "local msg = \"require('ignored')\"",
    "function Init(ctx)",
    "  draw.text(0, 0, msg, { fg = color.BRIGHT_RED })",
    "  local tb = widget.table.create({ { 'A' } }, {})",
    "  local mode = widget.input.SINGLELINE",
    "  mouse.enable_mouse_event()",
    "  print(math.pi)",
    "  local opts = { print = 1 }",
    "  local _ = string.len(tb .. mode)",
    "end",
  ].join("\n");

  const tokens = tokenizeTuiGameLua(sample);

  // Lifecycle declaration on line 2 (`Init`)
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 2 &&
        t.length === 4 &&
        t.tokenType === TOKEN_TYPE_FUNCTION &&
        t.tokenModifiers === (MOD_DECLARATION | MOD_DEFAULT_LIBRARY)
    )
  );

  // `draw` namespace and `color.BRIGHT_RED` constant on line 3
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 3 &&
        t.startChar === 2 &&
        t.tokenType === TOKEN_TYPE_NAMESPACE &&
        t.tokenModifiers === MOD_DEFAULT_LIBRARY
    )
  );
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 3 &&
        t.length === "BRIGHT_RED".length &&
        t.tokenType === TOKEN_TYPE_ENUM_MEMBER &&
        t.tokenModifiers === (MOD_READONLY | MOD_DEFAULT_LIBRARY)
    )
  );

  // `widget.table` sub-namespace on line 4 and `widget.input.SINGLELINE` constant on line 5
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 4 &&
        t.length === "table".length &&
        t.tokenType === TOKEN_TYPE_NAMESPACE
    )
  );
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 5 &&
        t.length === "SINGLELINE".length &&
        t.tokenType === TOKEN_TYPE_ENUM_MEMBER
    )
  );

  // `mouse` namespace on line 6
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 6 &&
        t.startChar === 2 &&
        t.length === "mouse".length &&
        t.tokenType === TOKEN_TYPE_NAMESPACE &&
        t.tokenModifiers === MOD_DEFAULT_LIBRARY
    )
  );

  // `print` and `math.pi` on line 7 flagged as deprecated; `string.len` on line 9 flagged
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 7 &&
        t.startChar === 2 &&
        t.tokenType === TOKEN_TYPE_VARIABLE &&
        t.tokenModifiers === MOD_DEPRECATED
    )
  );
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 7 &&
        t.length === 2 &&
        t.tokenType === TOKEN_TYPE_VARIABLE &&
        t.tokenModifiers === MOD_DEPRECATED
    )
  );
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 9 &&
        t.length === 3 &&
        t.tokenType === TOKEN_TYPE_VARIABLE &&
        t.tokenModifiers === MOD_DEPRECATED
    )
  );

  // Comments (line 0), strings (line 1), and table key `{ print = 1 }` (line 8) must NOT produce tokens
  assert.equal(tokens.filter((t) => t.line === 0).length, 0);
  assert.equal(tokens.filter((t) => t.line === 1).length, 0);
  assert.equal(tokens.filter((t) => t.line === 8).length, 0);
});
