import test from "node:test";
import assert from "node:assert/strict";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

import {
  inspectTuiGamePackageManifest,
  isTuiGameFolder,
  isTuiGamePackageManifest,
} from "../core/projectDetector";
import { formatMessage, resolveLocale } from "../i18n";
import {
  TUI_GAME_DISABLED_BUILTINS,
  mergeRuntimeBuiltin,
  mergeRuntimeSpecial,
  mergeWorkspaceLibrary,
  removeWorkspaceLibrary,
  toLuaLsPath,
} from "../lua/luaConfig";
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
} from "../lua/luaLexer";
import { validateApiVersionExpression } from "../manifest/apiVersionParser";
import { isValidPhysicalKeyCode } from "../manifest/keyCodes";
import {
  validateActionsJson,
  validateDisplayJson,
  validateGameJson,
  validateManifestFile,
  validatePackageJson,
  validateScreensaverJson,
} from "../manifest/validator";
import {
  NPM_EXCLUDE_GLOB,
  TUI_GAME_PACKAGE_LANGUAGE_ID,
  mergeFileAssociation,
  mergeNpmExclude,
  mergeStringArray,
  removeFileAssociation,
  removeFromStringArray,
  removeNpmExclude,
} from "../npm/npmConfig";

test("projectDetector recognizes TUI GAME manifests and package types", () => {
  assert.deepEqual(
    inspectTuiGamePackageManifest('{"package": "tui game", "type": "game"}'),
    { isTuiGame: true, packageType: "game" }
  );
  assert.deepEqual(
    inspectTuiGamePackageManifest('\uFEFF{"package": "tui game", "type": "screensaver"}'),
    { isTuiGame: true, packageType: "screensaver" }
  );
  assert.deepEqual(
    inspectTuiGamePackageManifest('{"package": "tui game", "type": "unknown"}'),
    { isTuiGame: true, packageType: undefined }
  );
  assert.equal(isTuiGamePackageManifest('{"name": "my-app", "version": "1.0.0"}'), false);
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
      JSON.stringify({ package: "tui game", type: "game" }),
      "utf8"
    );
    assert.equal(await isTuiGameFolder(tmpDir), true);
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("i18n resolves locales and formats messages", () => {
  assert.equal(resolveLocale("auto", "zh-cn"), "zh_cn");
  assert.equal(resolveLocale("auto", "en-us"), "en_us");
  assert.equal(resolveLocale("zh_cn", "en-us"), "zh_cn");
  assert.equal(resolveLocale("en_us", "zh-cn"), "en_us");
  assert.equal(
    formatMessage("zh_cn", "missingRequiredField", { field: "mod_id" }),
    '缺少必填字段 "mod_id"。'
  );
});

test("npmConfig merges and reverts settings non-destructively", () => {
  const ex1 = mergeNpmExclude(undefined);
  assert.equal(ex1.changed, true);
  assert.equal(ex1.value, NPM_EXCLUDE_GLOB);
  assert.equal(mergeNpmExclude(ex1.value).changed, false);

  const ex2 = mergeNpmExclude("sub/package.json");
  assert.deepEqual(ex2.value, ["sub/package.json", NPM_EXCLUDE_GLOB]);
  assert.deepEqual(removeNpmExclude(ex2.value).value, ["sub/package.json"]);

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
  assert.deepEqual(
    removeFileAssociation(assoc.value, "package.json", TUI_GAME_PACKAGE_LANGUAGE_ID).value,
    { "*.txt": "plaintext" }
  );
});

test("luaConfig disables native stdlibs and replaces stale versioned meta paths", () => {
  const builtin = mergeRuntimeBuiltin(undefined);
  assert.equal(builtin.changed, true);
  assert.equal(builtin.value.basic, "disable");
  assert.equal(builtin.value.builtin, "enable");
  assert.equal(Object.keys(builtin.value).length, Object.keys(TUI_GAME_DISABLED_BUILTINS).length);

  const special = mergeRuntimeSpecial({ "custom.req": "require" });
  assert.equal(special.value["loader.require"], "require");
  assert.equal(special.value["custom.req"], "require");

  const staleOldExtPath = "C:/Users/123/.vscode/extensions/tui-game.tui-game-vscode-0.1.2/lua-meta/library";
  const newPath = toLuaLsPath(path.join(os.tmpdir(), "tui-game.tui-game-vscode-0.2.0", "lua-meta", "zh_cn", "library"));

  const lib1 = mergeWorkspaceLibrary(["/user/lib", staleOldExtPath], newPath);
  assert.equal(lib1.changed, true);
  assert.deepEqual(lib1.value, ["/user/lib", newPath]);
  assert.equal(mergeWorkspaceLibrary(lib1.value, newPath).changed, false);

  const libRev = removeWorkspaceLibrary(lib1.value, [newPath]);
  assert.equal(libRev.changed, true);
  assert.deepEqual(libRev.value, ["/user/lib"]);
});

test("luaLexer highlights TUI GAME APIs, lifecycle callbacks, and removed native APIs", () => {
  const sample = [
    "-- print(io.open('ignored'))",
    'local msg = "require(\'ignored\')"',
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
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 2 &&
        t.tokenType === TOKEN_TYPE_FUNCTION &&
        t.tokenModifiers === (MOD_DECLARATION | MOD_DEFAULT_LIBRARY)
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
  assert.ok(
    tokens.some(
      (t) => t.line === 6 && t.length === "mouse".length && t.tokenType === TOKEN_TYPE_NAMESPACE
    )
  );
  assert.ok(
    tokens.some(
      (t) =>
        t.line === 7 &&
        t.startChar === 2 &&
        t.tokenType === TOKEN_TYPE_VARIABLE &&
        t.tokenModifiers === MOD_DEPRECATED
    )
  );
  assert.equal(tokens.filter((t) => t.line === 0).length, 0);
  assert.equal(tokens.filter((t) => t.line === 1).length, 0);
  assert.equal(tokens.filter((t) => t.line === 8).length, 0);
});

test("apiVersionParser matches all valid and invalid expressions from PACKAGE_GAME.md", () => {
  for (const valid of [
    "1.0",
    "=1.*",
    "!=1.0",
    "!=2.*",
    "*",
    "*.*",
    ">=1.0 <2.0",
    "^1.0 || >=2.0 <2.5",
    "^1.0 || (>=2.0 <2.5)",
    "1.* !=1.2",
    "(~2.2 ^2.5)",
  ]) {
    assert.equal(validateApiVersionExpression(valid).ok, true, `expected valid: ${valid}`);
  }

  for (const invalid of [
    "",
    ">= 1.0",
    "1.0.0",
    "1",
    ">1.*",
    "^1.*",
    "==1.0",
    "1.0 | 2.0",
    "(1.0",
    "1.0)",
    "1.0 ||",
  ]) {
    assert.equal(validateApiVersionExpression(invalid).ok, false, `expected invalid: ${invalid}`);
  }
});

test("keyCodes validates canonical KEY.md codes and rejects unknown ones", () => {
  for (const valid of ["w", "W", "left_ctrl", "ctrl", "f12", "kenter", "k+", "`", "\\", "key(123)"]) {
    assert.equal(isValidPhysicalKeyCode(valid), true, `expected valid key: ${valid}`);
  }
  for (const invalid of ["", "arrow_up", "spacebar", "key()", "key(abc)", "f13"]) {
    assert.equal(isValidPhysicalKeyCode(invalid), false, `expected invalid key: ${invalid}`);
  }
});

test("validator validates package.json (missing -> error, invalid -> error, unknown -> warning)", () => {
  const validGame = JSON.stringify({
    package: "tui game",
    mod_id: "example_game",
    manifest_version: [1],
    type: "game",
    version: "1.0.0",
    version_code: 1,
    api_version: "^1.0",
  });
  assert.deepEqual(validatePackageJson(validGame, "zh_cn"), []);

  const broken = JSON.stringify({
    package: "tui game",
    mod_id: "bad-id!",
    manifest_version: [],
    type: "unknown_type",
    version: { type: "i18n", key: "", callback: 123, extra_lang: true },
    api_version: ">= 1.0",
    unknown_top: 42,
  });
  const issues = validatePackageJson(broken, "zh_cn");
  const errors = issues.filter((i) => i.severity === "error");
  const warnings = issues.filter((i) => i.severity === "warning");

  assert.ok(errors.some((e) => e.message.includes("mod_id")));
  assert.ok(errors.some((e) => e.message.includes("manifest_version")));
  assert.ok(errors.some((e) => e.message.includes("type")));
  assert.ok(errors.some((e) => e.message.includes("version.key")));
  assert.ok(errors.some((e) => e.message.includes("version.callback")));
  assert.ok(errors.some((e) => e.message.includes("version_code")));
  assert.ok(errors.some((e) => e.message.includes("api_version")));
  assert.ok(warnings.some((w) => w.message.includes("unknown_top")));
  assert.ok(warnings.some((w) => w.message.includes("version.extra_lang")));
});

test("validator validates display.json, game.json, screensaver.json, and actions.json", () => {
  // display.json valid
  assert.deepEqual(
    validateDisplayJson(
      JSON.stringify({
        title: { type: "i18n", key: "display.title", callback: "Demo" },
        description: { type: "text", text: "Desc" },
        author: "Author",
        icon: { type: "image", path: "ui/icon.png", block: "mix_block" },
        banner: { type: "text", path: "ui/banner.txt" },
      }),
      "zh_cn"
    ),
    []
  );

  // display.json extension mismatch & unknown field
  const displayIssues = validateDisplayJson(
    JSON.stringify({
      title: "Demo",
      description: "Desc",
      author: "Author",
      icon: { type: "text", path: "ui/icon.png", block: "bad_block", extra: 1 },
    }),
    "zh_cn"
  );
  assert.equal(displayIssues.filter((i) => i.severity === "error").length, 2);
  assert.equal(displayIssues.filter((i) => i.severity === "warning").length, 1);

  // game.json valid & invalid
  assert.deepEqual(
    validateGameJson(
      JSON.stringify({
        name: "Tetris",
        detail: "Classic",
        command: "tg_tetris",
        entry: "main",
        min_width: 0,
        min_height: 20,
        mouse: false,
        truecolor: true,
        target_fps: 60,
        language: ["zh_cn", "en_us"],
        save_game: false,
        best_score: { enable: true, empty_text: "None" },
      }),
      "zh_cn"
    ),
    []
  );
  const gameIssues = validateGameJson(
    JSON.stringify({
      name: "Tetris",
      detail: "Classic",
      command: "tg_tetris",
      entry: "main",
      target_fps: 45,
      language: [],
      best_score: {},
      mystery: true,
    }),
    "zh_cn"
  );
  assert.equal(gameIssues.filter((i) => i.severity === "error").length, 2);
  assert.equal(gameIssues.filter((i) => i.severity === "warning").length, 1);

  // screensaver.json valid & type-dispatch isolation
  assert.deepEqual(
    validateScreensaverJson(
      JSON.stringify({
        name: "Matrix",
        command: "matrix",
        entry: "main",
        min_width: 40,
        min_height: 12,
        truecolor: true,
      }),
      "zh_cn"
    ),
    []
  );
  assert.equal(validateManifestFile("screensaver.json", "game", "{}", "zh_cn"), undefined);
  assert.equal(validateManifestFile("game.json", "screensaver", "{}", "zh_cn"), undefined);
  assert.equal(validateManifestFile("actions.json", "screensaver", "{}", "zh_cn"), undefined);
  assert.ok(Array.isArray(validateManifestFile("screensaver.json", "screensaver", "{}", "zh_cn")));

  // actions.json valid & invalid
  assert.deepEqual(
    validateActionsJson(
      JSON.stringify({
        move_up: {
          description: { type: "i18n", key: "actions.move_up", callback: "Move Up" },
          keys: [["w"], ["left_ctrl", "up"]],
          lock: false,
          priority: 10,
        },
        unbound: {
          description: "Unbound",
          keys: [],
        },
      }),
      "zh_cn"
    ),
    []
  );

  const actionIssues = validateActionsJson(
    JSON.stringify({
      bad_action: {
        description: "Bad",
        keys: [["w"], ["up"], ["not_a_key", "a", "b"]],
        priority: 1.5,
        extra_opt: 1,
      },
    }),
    "zh_cn"
  );
  assert.ok(actionIssues.filter((i) => i.severity === "error").length >= 4);
  assert.equal(actionIssues.filter((i) => i.severity === "warning").length, 1);
});
