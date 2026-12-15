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
  findLuaI18nCompletionContext,
  loadLuaI18nIndex,
  resolveLuaI18nHover,
  resolveLuaI18nLinks,
  scanLuaI18nCalls,
  validateLuaI18nCalls,
} from "../i18n/luaI18nIndex";
import {
  collectFieldsForEventTypes,
  computeActiveEventNarrowing,
  findEventDataCompletionContext,
  findEventTypeComparisonIssues,
  resolveEventDataHover,
} from "../lua/luaEventContext";
import { getEventSchemasForPackage } from "../lua/luaEventDataSpec";
import {
  analyzeLuaCallContext,
  formatLuaTableKey,
} from "../lua/luaCallContext";
import {
  TUI_GAME_DISABLED_BUILTINS,
  TUI_GAME_REQUIRE_SEPARATOR,
  TUI_GAME_RUNTIME_PATH,
  TUI_GAME_RUNTIME_SPECIAL,
  mergeDiagnosticsDisable,
  mergeDofileRoots,
  mergeRuntimeBuiltin,
  mergeRuntimePath,
  mergeRuntimePlugin,
  mergeRuntimeSpecial,
  mergeWorkspaceLibrary,
  removeRuntimePlugin,
  removeWorkspaceLibrary,
  toLuaLsPath,
} from "../lua/luaConfig";
import { collectLuaPathCompletionCandidates } from "../paths/luaPathCompletion";
import {
  decodeLuaShortString,
  findPathCompletionContextAtOffset,
  scanLuaPathReferences,
} from "../paths/luaPathScanner";
import { getLuaPathApiRule } from "../paths/luaPathSpec";
import {
  resolveLuaPathTarget,
  validateLuaDocumentPaths,
} from "../paths/luaPathValidator";
import {
  classifyLinkTarget,
  parseSafeRelativePath,
  withSafePathExtension,
} from "../paths/sandboxPath";
import {
  ApiIndex,
  formatWritableValuesHint,
  resolveWritableValues,
} from "../lua/luaApiIndex";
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
import { analyzeLuaLifecycle } from "../lua/luaLifecycleAnalyzer";
import { scanLuaPatternHighlights } from "../lua/luaPatternHighlighter";
import { validateApiVersionExpression } from "../manifest/apiVersionParser";
import { getPhysicalKeyCodeInfo, isValidPhysicalKeyCode } from "../manifest/keyCodes";
import {
  analyzeJsonCursorContext,
  extractActionSummaries,
  getManifestCompletions,
  resolveManifestHover,
} from "../manifest/manifestIntellisense";
import {
  formatColorLiteral,
  scanJsonColorLiterals,
  scanLuaColorLiterals,
} from "../theme/colorLiteralScanner";
import {
  inspectEntryScriptCallbacks,
  validateEntryScriptCallbacks,
} from "../manifest/entryScriptValidator";
import {
  checkRequiredPackageItems,
  resolveConfiguredEntryScriptPath,
} from "../manifest/requiredFilesChecker";
import {
  loadDeclaredActionIds,
  resolveSafeSubpath,
  validateManifestResources,
} from "../manifest/resourceValidator";
import {
  validateActionsJson,
  validateDisplayJson,
  validateGameJson,
  validateManifestFile,
  validatePackageJson,
  validateScreensaverJson,
} from "../manifest/validator";
import {
  analyzeRichTextCursor,
  parseRichTextLiteral,
  scanJsonStringLiterals,
  scanLuaStringLiterals,
} from "../richText/richTextParser";
import { parseRichTextColor } from "../richText/richTextSpec";
import {
  DEFAULT_STYLE_CONFIG,
  formatHtmlQuoteCallout,
  resolveStyleConfig,
} from "../theme/styleSchema";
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

test("luaCallContext parses call arguments, options table keys, and value positions", () => {
  assert.equal(formatLuaTableKey("repeat"), '["repeat"]');
  assert.equal(formatLuaTableKey("drag_event"), "drag_event");

  const ctx1 = analyzeLuaCallContext("widget.hitbox.create(12, 20, {");
  assert.ok(ctx1);
  assert.equal(ctx1.callee, "widget.hitbox.create");
  assert.equal(ctx1.argIndex, 2);
  assert.equal(ctx1.insideOptionsTable, true);
  assert.equal(ctx1.tablePhase, "key");
  assert.equal(ctx1.usedKeys.size, 0);

  const ctx2 = analyzeLuaCallContext("widget.hitbox.create(12, 20, { drag_event = ");
  assert.ok(ctx2);
  assert.equal(ctx2.tablePhase, "value");
  assert.equal(ctx2.currentKey, "drag_event");

  const ctx3 = analyzeLuaCallContext(
    'draw.text(0, 0, "a, b", { fg = color.RED, bold = true, '
  );
  assert.ok(ctx3);
  assert.equal(ctx3.callee, "draw.text");
  assert.equal(ctx3.argIndex, 3);
  assert.equal(ctx3.tablePhase, "key");
  assert.deepEqual([...ctx3.usedKeys].sort(), ["bold", "fg"]);

  const ctx4 = analyzeLuaCallContext(
    'animation.create(1.0, { { x = 0 }, { x = 10 } }, { ["repeat"] = '
  );
  assert.ok(ctx4);
  assert.equal(ctx4.callee, "animation.create");
  assert.equal(ctx4.argIndex, 2);
  assert.equal(ctx4.tablePhase, "value");
  assert.equal(ctx4.currentKey, "repeat");

  // Closed call or cursor inside string/comment should return undefined
  assert.equal(analyzeLuaCallContext("widget.hitbox.create(12, 20, {})"), undefined);
  assert.equal(analyzeLuaCallContext('draw.text(0, 0, "inside {'), undefined);
});

test("generated api-index.json resolves writable values for boolean and const-* options", () => {
  const indexPath = path.resolve(__dirname, "..", "..", "lua-meta", "zh_cn", "api-index.json");
  const index = JSON.parse(fs.readFileSync(indexPath, "utf8")) as ApiIndex;

  const hitboxCreate = index.methods["widget.hitbox.create"];
  assert.ok(hitboxCreate);
  assert.equal(hitboxCreate.required.length, 2);
  const dragOpt = hitboxCreate.optional.find((o) => o.name === "drag_event");
  assert.ok(dragOpt);
  const dragVals = resolveWritableValues(dragOpt, index);
  assert.deepEqual(
    dragVals.map((v) => v.symbol),
    ["true", "false"]
  );
  assert.equal(formatWritableValuesHint(dragVals), "`true` / `false`");

  const animCreate = index.methods["animation.create"];
  assert.ok(animCreate);
  const dirOpt = animCreate.optional.find((o) => o.name === "direction");
  assert.ok(dirOpt);
  const dirVals = resolveWritableValues(dirOpt, index);
  assert.ok(dirVals.some((v) => v.symbol === "animation.NORMAL"));
  assert.ok(!dirVals.some((v) => v.symbol === "animation.LINEAR"));

  const revEasingOpt = animCreate.optional.find((o) => o.name === "reverse_easing");
  assert.ok(revEasingOpt);
  const revVals = resolveWritableValues(revEasingOpt, index);
  assert.ok(revVals.some((v) => v.symbol === "animation.LINEAR"));
});

test("theme styleSchema sanitizes overrides and formats light-green quote bar", () => {
  const defaults = resolveStyleConfig();
  assert.equal(defaults.quoteBarColor, DEFAULT_STYLE_CONFIG.quoteBarColor);
  assert.equal(defaults.richText.enableInlineStylePreview, true);

  const custom = resolveStyleConfig({
    quoteBarColor: "#99ff99",
    richText: { prefixColor: "javascript:alert(1)", enableInlineStylePreview: false },
  });
  assert.equal(custom.quoteBarColor, "#99ff99");
  assert.equal(custom.richText.prefixColor, DEFAULT_STYLE_CONFIG.richText.prefixColor);
  assert.equal(custom.richText.enableInlineStylePreview, false);
  assert.equal(
    formatHtmlQuoteCallout("提示文本", "#8fd694"),
    '<span style="color:#8fd694;">▌</span> 提示文本'
  );
});

test("resourceValidator checks file paths and i18n key existence across package languages", async () => {
  const tmpDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tg-res-test-"));
  try {
    await fs.promises.mkdir(path.join(tmpDir, "scripts"), { recursive: true });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "ui"), { recursive: true });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "language", "zh_cn", "package"), {
      recursive: true,
    });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "language", "en_us", "package"), {
      recursive: true,
    });

    await fs.promises.writeFile(
      path.join(tmpDir, "scripts", "main.lua"),
      [
        "function Init(ctx) end",
        "function HandleEvent(event) end",
        "function Update(dt) end",
        "function UpdateFrame(dt, alpha) end",
        "function Render() end",
      ].join("\n"),
      "utf8"
    );
    await fs.promises.writeFile(path.join(tmpDir, "assets", "ui", "icon.png"), "png", "utf8");
    await fs.promises.writeFile(
      path.join(tmpDir, "assets", "language", "zh_cn", "package", "game.json"),
      JSON.stringify({ "game.name": "示例" }),
      "utf8"
    );
    await fs.promises.writeFile(
      path.join(tmpDir, "assets", "language", "en_us", "package", "game.json"),
      JSON.stringify({}),
      "utf8"
    );
    await fs.promises.writeFile(
      path.join(tmpDir, "actions.json"),
      JSON.stringify({ jump: { description: "Jump", keys: [["space"]] } }),
      "utf8"
    );

    assert.equal(resolveSafeSubpath(tmpDir, "../outside.txt"), undefined);
    assert.deepEqual(loadDeclaredActionIds(tmpDir), ["jump"]);

    // display.json: existing icon passes, missing banner fails with error
    const displayText = JSON.stringify({
      title: "Demo",
      description: "Desc",
      author: "Author",
      icon: { type: "image", path: "ui/icon.png" },
      banner: { type: "text", path: "ui/missing.txt" },
    });
    const displayRes = validateManifestResources(tmpDir, "display.json", "game", displayText, "zh_cn");
    assert.equal(displayRes.length, 1);
    assert.equal(displayRes[0].severity, "error");
    assert.equal(displayRes[0].code, "asset-not-found");

    // game.json: entry "main" resolves to scripts/main.lua; missing i18n key in en_us warns
    const gameText = JSON.stringify({
      name: { type: "i18n", key: "game.name", callback: "Demo" },
      detail: "Detail",
      command: "demo",
      entry: "main",
      language: ["zh_cn", "en_us", "ja_jp"],
    });
    const gameRes = validateManifestResources(tmpDir, "game.json", "game", gameText, "zh_cn");
    assert.ok(gameRes.some((i) => i.code === "language-dir-not-found" && i.severity === "warning"));
    assert.ok(
      gameRes.some(
        (i) => i.code === "i18n-missing-key" && i.severity === "warning" && i.message.includes("en_us")
      )
    );
    assert.ok(!gameRes.some((i) => i.code === "entry-not-found"));

    // game.json with missing entry script produces error
    const badEntryText = JSON.stringify({
      name: "Demo",
      detail: "Detail",
      command: "demo",
      entry: "nonexistent",
      language: [],
    });
    const badEntryRes = validateManifestResources(tmpDir, "game.json", "game", badEntryText, "zh_cn");
    assert.ok(badEntryRes.some((i) => i.code === "entry-not-found" && i.severity === "error"));
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("richTextParser scans Lua (\"\", '', [[]]) and JSON strings, validates tags/colors/actions, and computes completion context", () => {
  assert.equal(parseRichTextColor("bright_green").valid, true);
  assert.equal(parseRichTextColor("reverse").valid, true);
  assert.equal(parseRichTextColor("#ff8800").valid, true);
  assert.equal(parseRichTextColor("rgb(85, 87, 83)").valid, true);
  assert.equal(parseRichTextColor("#fff").valid, false);
  assert.equal(parseRichTextColor("rgb(300,0,0)").valid, false);
  assert.equal(parseRichTextColor("RED").valid, false);

  const luaSrc = [
    'local a = "f%<fg:bright_green><b>OK</b></fg> {value:score} {key:jump}"',
    "local b = 'f%<bg:#102030>Hi<reset>'",
    "local c = [[f%<fg:bad_color><Bold>{bad:x}{key:missing_act}]]",
    "local plain = [[\\f%not rich text]]",
  ].join("\n");

  const lits = scanLuaStringLiterals(luaSrc);
  assert.equal(lits.length, 4);

  const actions = new Set(["jump"]);
  const p0 = parseRichTextLiteral(lits[0], "zh_cn", actions);
  assert.equal(p0.isRichText, true);
  assert.deepEqual(p0.issues, []);

  const p1 = parseRichTextLiteral(lits[1], "zh_cn", actions);
  assert.equal(p1.isRichText, true);
  assert.deepEqual(p1.issues, []);

  const p2 = parseRichTextLiteral(lits[2], "zh_cn", actions);
  assert.equal(p2.isRichText, true);
  assert.ok(p2.issues.some((i) => i.code === "rich-text-invalid-color" && i.severity === "error"));
  assert.ok(p2.issues.some((i) => i.code === "rich-text-unknown-tag" && i.severity === "error"));
  assert.ok(p2.issues.some((i) => i.code === "rich-text-invalid-placeholder" && i.severity === "error"));
  assert.ok(p2.issues.some((i) => i.code === "rich-text-unknown-action" && i.severity === "warning"));

  // `\f%` escaped string must NOT be treated as rich text
  const p3 = parseRichTextLiteral(lits[3], "zh_cn", actions);
  assert.equal(p3.isRichText, false);

  // Cursor completion contexts
  const compSrc1 = 'local s = "f%<fg:red><b>hi</"';
  const [lit1] = scanLuaStringLiterals(compSrc1);
  const c1 = analyzeRichTextCursor(lit1, compSrc1.length - 1);
  assert.deepEqual(c1, { kind: "tag-close", openTags: ["b", "fg"] });

  const compSrc2 = 'local s = "f%<fg:"';
  const [lit2] = scanLuaStringLiterals(compSrc2);
  assert.deepEqual(analyzeRichTextCursor(lit2, compSrc2.length - 1), { kind: "color", target: "fg" });

  const compSrc3 = "local s = [[f%{key:]]";
  const [lit3] = scanLuaStringLiterals(compSrc3);
  assert.deepEqual(analyzeRichTextCursor(lit3, compSrc3.length - 2), {
    kind: "placeholder-action",
    namespace: "key",
  });

  // JSON value string scanning skips keys and parses `f%` values
  const jsonSrc = '{"detail": "f%<fg:red>Hi</fg>"}';
  const jsonLits = scanJsonStringLiterals(jsonSrc);
  assert.equal(jsonLits.length, 1);
  const jp = parseRichTextLiteral(jsonLits[0], "zh_cn");
  assert.equal(jp.isRichText, true);
  assert.deepEqual(jp.issues, []);
});

test("entryScriptValidator verifies required lifecycle callbacks and conditional SaveGame/SaveBest", () => {
  const span = { start: 0, end: 6 };

  // Valid game with all 5 required callbacks + SaveGame + SaveBest (mixing declaration styles)
  const validGameLua = [
    "-- function Ignored() end",
    "local t = { Init = 123 }",
    "function Init(ctx) end",
    "HandleEvent = function(event) end",
    "Update = mod.update",
    "function UpdateFrame(dt, alpha) end",
    "function Render() end",
    "function SaveGame() return {} end",
    "function SaveBest() return { best_string = 'ok' } end",
  ].join("\n");

  const inspected = inspectEntryScriptCallbacks(validGameLua);
  assert.equal(inspected.globalFunctions.has("Init"), true);
  assert.equal(inspected.globalFunctions.has("HandleEvent"), true);
  assert.equal(inspected.globalFunctions.has("Update"), true);
  assert.equal(inspected.globalFunctions.has("UpdateFrame"), true);
  assert.equal(inspected.globalFunctions.has("Render"), true);
  assert.equal(inspected.globalFunctions.has("SaveGame"), true);
  assert.equal(inspected.globalFunctions.has("SaveBest"), true);

  assert.deepEqual(
    validateEntryScriptCallbacks(validGameLua, {
      packageType: "game",
      saveGame: true,
      bestScoreEnable: true,
      entryDisplayPath: "scripts/main.lua",
      entrySpan: span,
      locale: "zh_cn",
    }),
    []
  );

  // When save_game & best_score.enable are false, defining SaveGame/SaveBest yields warnings
  const unusedIssues = validateEntryScriptCallbacks(validGameLua, {
    packageType: "game",
    saveGame: false,
    bestScoreEnable: false,
    entryDisplayPath: "scripts/main.lua",
    entrySpan: span,
    locale: "zh_cn",
  });
  assert.ok(unusedIssues.some((i) => i.code === "entry-unused-save-game" && i.severity === "warning"));
  assert.ok(unusedIssues.some((i) => i.code === "entry-unused-save-best" && i.severity === "warning"));

  // Screensaver defining SaveGame/SaveBest yields warning
  const ssIssues = validateEntryScriptCallbacks(validGameLua, {
    packageType: "screensaver",
    saveGame: false,
    bestScoreEnable: false,
    entryDisplayPath: "scripts/main.lua",
    entrySpan: span,
    locale: "zh_cn",
  });
  assert.ok(
    ssIssues.some((i) => i.code === "entry-screensaver-disallowed-save" && i.severity === "warning")
  );

  // Missing required, local-only, non-function, and missing conditional SaveGame/SaveBest
  const brokenLua = [
    "local function Init(ctx) end",
    "HandleEvent = 123",
    "local t = { Render = function() end }",
    "-- function Update(dt) end",
  ].join("\n");

  const brokenIssues = validateEntryScriptCallbacks(brokenLua, {
    packageType: "game",
    saveGame: true,
    bestScoreEnable: true,
    entryDisplayPath: "scripts/main.lua",
    entrySpan: span,
    locale: "zh_cn",
  });
  assert.ok(
    brokenIssues.some(
      (i) =>
        i.code === "entry-missing-callbacks" &&
        i.severity === "error" &&
        i.message.includes("Update") &&
        i.message.includes("UpdateFrame") &&
        i.message.includes("Render")
    )
  );
  assert.ok(
    brokenIssues.some(
      (i) => i.code === "entry-local-callbacks" && i.severity === "error" && i.message.includes("Init")
    )
  );
  assert.ok(
    brokenIssues.some(
      (i) =>
        i.code === "entry-non-function-callbacks" &&
        i.severity === "error" &&
        i.message.includes("HandleEvent")
    )
  );
  assert.ok(
    brokenIssues.some((i) => i.code === "entry-missing-save-game" && i.severity === "error")
  );
  assert.ok(
    brokenIssues.some((i) => i.code === "entry-missing-save-best" && i.severity === "error")
  );
});

test("luaConfig migrates runtime.path, manages runtime.plugin, and configures loader mappings", () => {
  assert.equal(TUI_GAME_REQUIRE_SEPARATOR, "/");
  assert.equal(TUI_GAME_RUNTIME_SPECIAL["loader.require"], "require");
  assert.equal(TUI_GAME_RUNTIME_SPECIAL["loader.dofile"], "require");
  assert.equal(TUI_GAME_RUNTIME_SPECIAL["loader.loadfile"], "loadfile");

  // Legacy v0.3.x runtime.path migrates cleanly to scripts-only paths
  const migrated = mergeRuntimePath([
    "scripts/?.lua",
    "scripts/?/init.lua",
    "?.lua",
    "?/init.lua",
  ]);
  assert.equal(migrated.changed, true);
  assert.deepEqual(migrated.value, [...TUI_GAME_RUNTIME_PATH]);

  // Custom user paths are preserved while ensuring required entries exist
  const custom = mergeRuntimePath(["custom/?.lua"]);
  assert.equal(custom.changed, true);
  assert.deepEqual(custom.value, ["custom/?.lua", "scripts/?.lua", "scripts/?"]);

  // dofileRoots includes scripts
  const roots = mergeDofileRoots([]);
  assert.equal(roots.changed, true);
  assert.deepEqual(roots.value, ["scripts"]);

  // diagnostics.disable includes different-requires while preserving existing entries
  const diags = mergeDiagnosticsDisable(["unused-local"]);
  assert.equal(diags.changed, true);
  assert.deepEqual(diags.value, ["unused-local", "different-requires"]);

  // runtime.plugin replaces stale managed paths and preserves user plugins
  const pluginNew = "E:/ext/tui-game-vscode-0.4.0/lua-meta/plugin/tui_game_loader.lua";
  const pluginOld = "E:/ext/tui-game-vscode-0.3.1/lua-meta/plugin/tui_game_loader.lua";
  const mergedSingle = mergeRuntimePlugin(pluginOld, pluginNew);
  assert.equal(mergedSingle.changed, true);
  assert.equal(mergedSingle.value, toLuaLsPath(pluginNew));

  const mergedMulti = mergeRuntimePlugin(["E:/user/my_plugin.lua", pluginOld], pluginNew);
  assert.equal(mergedMulti.changed, true);
  assert.deepEqual(mergedMulti.value, ["E:/user/my_plugin.lua", toLuaLsPath(pluginNew)]);

  const removed = removeRuntimePlugin(mergedMulti.value, [pluginNew]);
  assert.equal(removed.changed, true);
  assert.equal(removed.value, "E:/user/my_plugin.lua");
});

test("sandboxPath matches Rust SafeRelativePath and hyperlink URL rules", () => {
  const ok1 = parseSafeRelativePath("./images/./icon.png");
  assert.equal(ok1.ok, true);
  if (ok1.ok) {
    assert.equal(ok1.value.virtualPath, "images/icon.png");
    assert.equal(ok1.value.extension, "png");
    assert.equal(withSafePathExtension(ok1.value, "jpg").virtualPath, "images/icon.jpg");
  }

  const ok2 = parseSafeRelativePath("sub\\helper");
  assert.equal(ok2.ok, true);
  if (ok2.ok) {
    assert.equal(ok2.value.virtualPath, "sub/helper");
    assert.equal(ok2.value.extension, undefined);
    assert.equal(withSafePathExtension(ok2.value, "lua").virtualPath, "sub/helper.lua");
  }

  const okRoot = parseSafeRelativePath(".");
  assert.equal(okRoot.ok, true);
  if (okRoot.ok) {
    assert.equal(okRoot.value.isRoot, true);
    assert.equal(okRoot.value.virtualPath, ".");
  }

  assert.deepEqual(parseSafeRelativePath(""), { ok: false, error: "empty" });
  assert.deepEqual(parseSafeRelativePath("a".repeat(8193)), { ok: false, error: "too-long" });
  assert.deepEqual(parseSafeRelativePath("a\0b"), { ok: false, error: "contains-nul" });
  assert.deepEqual(parseSafeRelativePath("/etc/passwd"), { ok: false, error: "absolute" });
  assert.deepEqual(parseSafeRelativePath("C:\\Windows\\win.ini"), { ok: false, error: "absolute" });
  assert.deepEqual(parseSafeRelativePath("\\\\server\\share\\a"), { ok: false, error: "absolute" });
  assert.deepEqual(parseSafeRelativePath("../secret.lua"), { ok: false, error: "parent-traversal" });
  assert.deepEqual(parseSafeRelativePath("sub/../secret.lua"), { ok: false, error: "parent-traversal" });
  assert.deepEqual(parseSafeRelativePath("file:stream"), { ok: false, error: "invalid-segment" });
  assert.deepEqual(parseSafeRelativePath("CON"), { ok: false, error: "invalid-segment" });
  assert.deepEqual(parseSafeRelativePath("sub/com1.txt"), { ok: false, error: "invalid-segment" });
  assert.deepEqual(parseSafeRelativePath("file. "), { ok: false, error: "invalid-segment" });

  assert.equal(classifyLinkTarget("https://example.com/docs").kind, "http-url");
  assert.equal(classifyLinkTarget("http://localhost:8080/a").kind, "http-url");
  assert.deepEqual(classifyLinkTarget("file:///etc/passwd"), {
    kind: "invalid-url-scheme",
    scheme: "file",
  });
  assert.deepEqual(classifyLinkTarget("javascript:alert(1)"), {
    kind: "invalid-url-scheme",
    scheme: "javascript",
  });
  assert.equal(classifyLinkTarget("http://").kind, "invalid-url-format");
  assert.equal(classifyLinkTarget("./docs/readme.md").kind, "relative-path");
});

test("luaPathScanner extracts static path literals and cursor completion contexts", () => {
  assert.equal(decodeLuaShortString("sub\\\\helper.lua"), "sub\\helper.lua");
  assert.equal(decodeLuaShortString("a\\0b"), "a\0b");

  const luaSrc = [
    '-- loader.require("commented_out")',
    'local a = loader.require("helper")',
    "local b = loader.dofile './sub/mod.lua'",
    "local c = loader.loadfile([[nested/util]])",
    'local d = loader.require("dyn/" .. name)',
    'local img = image.load("ui/logo")',
    'local l1 = widget.link.create("Docs", "./readme.md")',
    'widget.link.set(l1, { fg = color.RED, link = "https://example.com" })',
    'widget.link.set(l1, { ["link"] = "missing.txt" })',
  ].join("\n");

  const refs = scanLuaPathReferences(luaSrc);
  assert.deepEqual(
    refs.map((r) => [r.rule.callee, r.value]),
    [
      ["loader.require", "helper"],
      ["loader.dofile", "./sub/mod.lua"],
      ["loader.loadfile", "nested/util"],
      ["image.load", "ui/logo"],
      ["widget.link.create", "./readme.md"],
      ["widget.link.set", "https://example.com"],
      ["widget.link.set", "missing.txt"],
    ]
  );

  // Completion context inside unclosed and closed path strings
  const typing1 = 'local x = loader.require("./sub/';
  const ctx1 = findPathCompletionContextAtOffset(typing1, typing1.length);
  assert.ok(ctx1);
  assert.equal(ctx1.rule.callee, "loader.require");
  assert.equal(ctx1.prefix, "./sub/");

  const typing2 = 'widget.link.set(id, { link = "docs/" })';
  const cursor2 = typing2.indexOf("docs/") + 5;
  const ctx2 = findPathCompletionContextAtOffset(typing2, cursor2);
  assert.ok(ctx2);
  assert.equal(ctx2.rule.callee, "widget.link.set");
  assert.equal(ctx2.prefix, "docs/");
});

test("luaPathValidator and luaPathCompletion verify existence, format, safety, and candidates", async () => {
  const tmpDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tg-lua-path-test-"));
  try {
    await fs.promises.mkdir(path.join(tmpDir, "scripts", "sub"), { recursive: true });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "ui"), { recursive: true });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "docs"), { recursive: true });

    await fs.promises.writeFile(path.join(tmpDir, "scripts", "main.lua"), "return {}", "utf8");
    await fs.promises.writeFile(path.join(tmpDir, "scripts", "helper.lua"), "return { A = 12 }", "utf8");
    await fs.promises.writeFile(path.join(tmpDir, "scripts", "sub", "mod.lua"), "return {}", "utf8");
    await fs.promises.writeFile(
      path.join(tmpDir, "scripts", "compiled.lua"),
      Buffer.from([0x1b, 0x4c, 0x75, 0x61])
    );
    await fs.promises.writeFile(path.join(tmpDir, "assets", "ui", "logo.png"), "png", "utf8");
    await fs.promises.writeFile(path.join(tmpDir, "assets", "docs", "readme.md"), "# Hi", "utf8");

    // 1. All valid calls produce zero diagnostics
    const validLua = [
      'local h1 = loader.require("helper")',
      'local h2 = loader.require("helper.lua")',
      'local h3 = loader.require("./sub/mod")',
      'local h4 = loader.dofile("./sub/mod.lua")',
      'local h5 = loader.loadfile("sub\\\\mod")',
      'image.load("ui/logo")',
      'image.load("ui/logo.png")',
      'file.read("docs/readme.md")',
      'file.write("docs/new_save.json", "{}")',
      'file.list_dir(".")',
      'file.list_dir("docs")',
      'file.create_dir("nested/new_dir")',
      'file.exists("never_created.txt")',
      'file.remove("docs/readme.md")',
      'widget.link.create("Web", "https://github.com/MXBraisedFish/tui-game")',
      'widget.link.create("Doc", "./docs/readme.md")',
      'widget.link.set(id, { link = "docs" })',
    ].join("\n");
    assert.deepEqual(validateLuaDocumentPaths(tmpDir, validLua, "zh_cn"), []);

    // 2. Invalid path / format / existence cases with expected severities
    const invalidLua = [
      'loader.require("../escape")',
      'loader.require("helper.txt")',
      'loader.require("missing_mod")',
      'loader.require("compiled.lua")',
      'image.load("ui/logo.gif")',
      'image.load("ui/missing_pic")',
      'file.read("docs/not_yet.txt")',
      'file.read("docs")',
      'file.write("missing_parent/save.txt", "x")',
      'file.write("docs", "x")',
      'file.list_dir("docs/readme.md")',
      'file.list_dir("no_such_dir")',
      'file.create_dir("docs/readme.md")',
      'file.remove(".")',
      'file.remove("no_such_file.txt")',
      'widget.link.create("Bad", "file:///etc/passwd")',
      'widget.link.create("Missing", "./docs/none.md")',
    ].join("\n");

    const issues = validateLuaDocumentPaths(tmpDir, invalidLua, "zh_cn");
    const byCode = new Map(issues.map((i) => [i.code, i]));

    assert.equal(byCode.get("lua-path-parent-traversal")?.severity, "error");
    assert.equal(byCode.get("lua-path-invalid-extension")?.severity, "error");
    assert.equal(byCode.get("lua-module-not-found")?.severity, "error");
    assert.equal(byCode.get("lua-module-bytecode")?.severity, "error");
    assert.equal(byCode.get("lua-image-not-found")?.severity, "error");
    assert.equal(byCode.get("lua-asset-not-found")?.severity, "warning");
    assert.equal(byCode.get("lua-path-not-file")?.severity, "error");
    assert.equal(byCode.get("lua-path-parent-missing")?.severity, "warning");
    assert.equal(byCode.get("lua-path-not-directory")?.severity, "error");
    assert.equal(byCode.get("lua-dir-not-found")?.severity, "warning");
    assert.equal(byCode.get("lua-path-root-disallowed")?.severity, "error");
    assert.equal(byCode.get("lua-path-invalid-url-scheme")?.severity, "error");

    // 3. Ctrl+Click target resolution supports omitted extensions
    const loaderRule = getLuaPathApiRule("loader.loadfile")!;
    const resolvedMod = resolveLuaPathTarget(tmpDir, loaderRule, "./sub/mod");
    assert.equal(resolvedMod?.kind, "file");
    assert.equal(resolvedMod?.displayPath, "scripts/sub/mod.lua");

    const imageRule = getLuaPathApiRule("image.load")!;
    const resolvedImg = resolveLuaPathTarget(tmpDir, imageRule, "ui/logo");
    assert.equal(resolvedImg?.kind, "file");
    assert.equal(resolvedImg?.displayPath, "assets/ui/logo.png");

    // 4. Completion candidates include `.lua` suffix for files, `/` for dirs, and exclude current file
    const loaderCandidates = collectLuaPathCompletionCandidates(
      tmpDir,
      getLuaPathApiRule("loader.require")!,
      "",
      path.join(tmpDir, "scripts", "main.lua")
    );
    const loaderLabels = loaderCandidates.map((c) => c.label);
    assert.ok(loaderLabels.includes("helper.lua"));
    assert.ok(loaderLabels.includes("sub/"));
    assert.ok(loaderLabels.includes("sub/mod.lua"));
    assert.ok(!loaderLabels.includes("main.lua"));

    const dotSlashCandidates = collectLuaPathCompletionCandidates(
      tmpDir,
      getLuaPathApiRule("loader.require")!,
      "./",
      path.join(tmpDir, "scripts", "main.lua")
    );
    assert.ok(dotSlashCandidates.some((c) => c.label === "./helper.lua"));
    assert.ok(dotSlashCandidates.some((c) => c.label === "./sub/"));

    const imageCandidates = collectLuaPathCompletionCandidates(
      tmpDir,
      imageRule,
      ""
    );
    assert.ok(imageCandidates.some((c) => c.label === "ui/logo.png"));
    assert.ok(!imageCandidates.some((c) => c.label.endsWith(".md")));
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("luaLifecycleAnalyzer validates callback params, returns, manual calls, draw placement, and phase restrictions", () => {
  // 1. Clean valid entry script produces zero issues
  const cleanEntry = [
    "local link_id",
    "local function draw_hud()",
    '  draw.text(1, 1, "HUD")',
    "end",
    "function Init(ctx)",
    '  link_id = widget.link.create("Docs", "./readme.md")',
    "  local cb = function() return 42 end",
    "  local on_quit = function() game.exit_game() end",
    "  if not ctx then return end",
    "end",
    "function HandleEvent(event)",
    '  if event.type == "action" then game.exit_game() end',
    "end",
    "function Update(dt)",
    "  widget.link.set(link_id, { fg = color.RED })",
    "end",
    "function UpdateFrame(dt, alpha)",
    "end",
    "function Render()",
    "  draw_hud()",
    "  widget.link.draw(link_id, 0, 0)",
    "  effect.apply(eff, 0, 0)",
    "end",
    "function SaveGame()",
    "  return { score = 100 }",
    "end",
    "function SaveBest()",
    "  return {",
    '    best_string = { type = "i18n", key = "best", callback = "Best: {value:s}" },',
    "    value = { s = tostring(100) },",
    "    score = 100,",
    "  }",
    "end",
  ].join("\n");

  assert.deepEqual(
    analyzeLuaLifecycle(cleanEntry, {
      isEntryScript: true,
      packageType: "game",
      locale: "zh_cn",
    }),
    []
  );

  // 2. Helper module without lifecycle callbacks (like official_tetris/scripts/view.lua) never false-positives
  const viewModule = [
    "local view = {}",
    "function view.render()",
    '  draw.text(0, 0, "ok")',
    "end",
    "return view",
  ].join("\n");
  assert.deepEqual(
    analyzeLuaLifecycle(viewModule, {
      isEntryScript: false,
      packageType: "game",
      locale: "zh_cn",
    }),
    []
  );

  // 3. Params (missing/extra/vararg), ignored returns, SaveGame/SaveBest errors, manual calls, draw outside Render, forbidden game.*
  const brokenEntry = [
    'draw.text(0, 0, "top")',
    "local function bad_helper()",
    "  slice.draw(s, 0, 0)",
    "end",
    "function Init()",
    "  game.exit_game()",
    "  widget.hitbox.draw(h, 0, 0)",
    "  return 123",
    "end",
    "function HandleEvent(event, extra)",
    "  Init(event)",
    "end",
    "function Update(...)",
    "  bad_helper()",
    "  effect.effect(0, 0, 10, 5)",
    "end",
    "function UpdateFrame(dt)",
    "end",
    "function Render(unused)",
    "end",
    "function SaveGame()",
    "  game.save_game()",
    "  return nil, 2",
    "end",
    "function SaveBest()",
    "  game.exit_game()",
    '  return { score = 10, value = { score = 10 } }',
    "end",
  ].join("\n");

  const issues = analyzeLuaLifecycle(brokenEntry, {
    isEntryScript: true,
    packageType: "game",
    locale: "zh_cn",
  });

  const missingInit = issues.find(
    (i) => i.code === "lifecycle-param-missing" && i.quickFix?.callbackName === "Init"
  );
  assert.equal(missingInit?.severity, "warning");
  assert.equal(missingInit?.quickFix?.replacement, "(ctx)");

  const missingUf = issues.find(
    (i) => i.code === "lifecycle-param-missing" && i.quickFix?.callbackName === "UpdateFrame"
  );
  assert.equal(missingUf?.quickFix?.replacement, "(dt, alpha)");

  const extraHe = issues.find(
    (i) => i.code === "lifecycle-param-extra" && i.quickFix?.callbackName === "HandleEvent"
  );
  assert.equal(extraHe?.quickFix?.replacement, "(event)");

  const extraRender = issues.find(
    (i) => i.code === "lifecycle-param-extra" && i.quickFix?.callbackName === "Render"
  );
  assert.equal(extraRender?.quickFix?.replacement, "()");

  assert.ok(issues.some((i) => i.code === "lifecycle-param-vararg" && i.severity === "warning"));
  assert.ok(issues.some((i) => i.code === "lifecycle-return-ignored" && i.severity === "warning"));
  assert.ok(issues.some((i) => i.code === "lifecycle-manual-call" && i.severity === "warning"));
  assert.ok(issues.some((i) => i.code === "lifecycle-draw-top-level" && i.severity === "warning"));
  assert.ok(
    issues.filter((i) => i.code === "lifecycle-draw-outside-render" && i.severity === "warning")
      .length >= 3
  );
  assert.ok(
    issues.filter((i) => i.code === "lifecycle-forbidden-call-in-phase" && i.severity === "error")
      .length === 3
  );
  assert.ok(
    issues.some((i) => i.code === "lifecycle-savegame-invalid-return" && i.severity === "error")
  );
  assert.ok(
    issues.some((i) => i.code === "lifecycle-return-extra-values" && i.severity === "warning")
  );
  assert.ok(
    issues.some((i) => i.code === "lifecycle-savebest-missing-best-string" && i.severity === "error")
  );
  assert.ok(
    issues.some((i) => i.code === "lifecycle-savebest-invalid-value" && i.severity === "error")
  );

  // 4. Local shadowing prevents false-positive manual callback warning; screensaver forbids all game-only APIs
  const screensaverSrc = [
    "local function Init() end",
    "Init()",
    "function Update(dt)",
    "  game.exit_game()",
    "  events.skip_actions()",
    "  keyboard.enable_key_event()",
    "  mouse.enable_mouse_event()",
    '  ime.write_clipboard("hi")',
    '  file.write("a.txt", "x")',
    '  file.create_dir("d")',
    '  file.remove("a.txt")',
    '  file.list_dir(".")',
    '  file.read("ok.txt")',
    '  file.exists("ok.txt")',
    "end",
  ].join("\n");
  const ssIssues = analyzeLuaLifecycle(screensaverSrc, {
    isEntryScript: false,
    packageType: "screensaver",
    locale: "zh_cn",
  });
  assert.ok(!ssIssues.some((i) => i.code === "lifecycle-manual-call"));
  // 9 game-only API calls flagged (file.read & file.exists are allowed in screensavers)
  assert.equal(
    ssIssues.filter((i) => i.code === "lifecycle-game-api-in-screensaver" && i.severity === "error")
      .length,
    9
  );

  // 5. All forbidden `game.*` calls in Init / SaveGame / SaveBest emit Error
  const allForbiddenSrc = [
    "function Init(ctx) game.exit_game() end",
    "function SaveGame() game.exit_game(); game.save_game(); return {} end",
    'function SaveBest() game.exit_game(); game.save_best(); return { best_string = "ok" } end',
  ].join("\n");
  const forbiddenIssues = analyzeLuaLifecycle(allForbiddenSrc, {
    isEntryScript: true,
    packageType: "game",
    locale: "zh_cn",
  }).filter((i) => i.code === "lifecycle-forbidden-call-in-phase" && i.severity === "error");
  assert.equal(forbiddenIssues.length, 5);
});

test("generated zh_cn meta includes new debug metrics APIs and official doc reference format", () => {
  const metaRoot = path.resolve(__dirname, "..", "..", "lua-meta", "zh_cn");
  const index = JSON.parse(
    fs.readFileSync(path.join(metaRoot, "api-index.json"), "utf8")
  ) as ApiIndex;

  const expectedDebugApis: Array<[string, string]> = [
    ["debug.get_memory_used", "integer"],
    ["debug.get_memory_available", "integer"],
    ["debug.get_memory_limit", "integer"],
    ["debug.get_callback_time", "number"],
    ["debug.get_callback_time_limit", "number"],
    ["debug.get_callback_instructions", "integer"],
    ["debug.get_callback_instruction_limit", "integer"],
  ];
  for (const [methodName, expectedRet] of expectedDebugApis) {
    const meta = index.methods[methodName];
    assert.ok(meta, `missing ${methodName} in api-index.json`);
    assert.deepEqual(meta.returns, [expectedRet]);
  }

  const lifecycleMeta = fs.readFileSync(path.join(metaRoot, "library", "lifecycle.lua"), "utf8");
  assert.ok(lifecycleMeta.includes("使用细节见文档⌊官方文档-脚本的生命周期循环与回调函数⌉"));
  assert.ok(!lifecycleMeta.includes("../format/LIFECYCLE.md"));

  // Verify `frame` library exists with all 5 methods and clean popup formatting
  const expectedFrameApis: Array<[string, string[]]> = [
    ["frame.set_target_fps", []],
    ["frame.reset_target_fps", []],
    ["frame.get_target_fps", ["integer|tg.const.math|nil"]],
    ["frame.get_effective_fps_limit", ["integer|tg.const.math"]],
    ["frame.get_fps", ["number"]],
  ];
  for (const [methodName, expectedRets] of expectedFrameApis) {
    const meta = index.methods[methodName];
    assert.ok(meta, `missing ${methodName} in api-index.json`);
    assert.deepEqual(meta.returns, expectedRets);
  }
  const frameMeta = fs.readFileSync(path.join(metaRoot, "library", "frame.lua"), "utf8");
  assert.ok(!frameMeta.includes("$[1, 240]$"));
  assert.ok(frameMeta.includes("`[1, 240]`"));
  assert.ok(!frameMeta.includes("**输出：**"));

  // `frame` is highlighted as a TUI GAME library namespace
  const frameTokens = tokenizeTuiGameLua("frame.set_target_fps(60)");
  assert.ok(
    frameTokens.some(
      (t) =>
        t.line === 0 &&
        t.startChar === 0 &&
        t.length === 5 &&
        t.tokenType === TOKEN_TYPE_NAMESPACE
    )
  );
});

test("luaLifecycleAnalyzer enforces callback-phase limits for debug.get_callback_* and frame.*", () => {
  const topLevelSrc = [
    "local m1 = debug.get_memory_used()",
    "local m2 = debug.get_memory_available()",
    "local m3 = debug.get_memory_limit()",
    "local t1 = debug.get_callback_time()",
    "local t2 = debug.get_callback_time_limit()",
    "local i1 = debug.get_callback_instructions()",
    "local i2 = debug.get_callback_instruction_limit()",
    "frame.set_target_fps(60)",
    "frame.reset_target_fps()",
    "local f1 = frame.get_target_fps()",
    "local f2 = frame.get_effective_fps_limit()",
    "local f3 = frame.get_fps()",
  ].join("\n");
  const topIssues = analyzeLuaLifecycle(topLevelSrc, {
    isEntryScript: false,
    packageType: "game",
    locale: "zh_cn",
  });
  // Exactly the 4 debug.get_callback_* + 5 frame.* = 9 top-level errors; debug.get_memory_* allowed
  const reqCbIssues = topIssues.filter(
    (i) => i.code === "lifecycle-requires-active-callback" && i.severity === "error"
  );
  assert.equal(reqCbIssues.length, 9);

  // Inside callbacks: SaveGame/SaveBest/effect shader forbid set_target_fps & reset_target_fps,
  // while get_* and debug.get_callback_* are allowed.
  const cbSrc = [
    "function Init(ctx)",
    "  frame.set_target_fps(60)",
    "  frame.reset_target_fps()",
    "  local _ = debug.get_callback_time() + frame.get_fps()",
    "end",
    "function Render()",
    "  effect.effect(0, 0, 10, 5, {",
    "    process = function(cell)",
    "      frame.set_target_fps(30)",
    "      frame.reset_target_fps()",
    "      local _ = frame.get_fps() + debug.get_callback_instructions()",
    "      return cell",
    "    end,",
    "  })",
    "end",
    "function SaveGame()",
    "  frame.set_target_fps(30)",
    "  local _ = frame.get_target_fps()",
    "  return { ok = true }",
    "end",
    "function SaveBest()",
    "  frame.reset_target_fps()",
    "  local _ = frame.get_effective_fps_limit()",
    '  return { best_string = "ok" }',
    "end",
  ].join("\n");
  const cbIssues = analyzeLuaLifecycle(cbSrc, {
    isEntryScript: true,
    packageType: "game",
    locale: "zh_cn",
  });
  assert.equal(
    cbIssues.filter((i) => i.code === "lifecycle-forbidden-call-in-phase" && i.severity === "error")
      .length,
    2
  );
  assert.equal(
    cbIssues.filter((i) => i.code === "lifecycle-forbidden-call-in-effect" && i.severity === "error")
      .length,
    2
  );
  assert.equal(
    cbIssues.filter((i) => i.code === "lifecycle-requires-active-callback").length,
    0
  );
});

test("validateScreensaverJson accepts target_fps (30 | 60 | 120) and rejects invalid values", () => {
  const validSs = JSON.stringify({
    name: "Clock",
    command: "clock",
    entry: "main",
    target_fps: 60,
  });
  assert.deepEqual(validateScreensaverJson(validSs, "zh_cn"), []);

  const invalidSs = JSON.stringify({
    name: "Clock",
    command: "clock",
    entry: "main",
    target_fps: 45,
  });
  const issues = validateScreensaverJson(invalidSs, "zh_cn");
  assert.equal(issues.length, 1);
  assert.equal(issues[0].severity, "error");
  assert.equal(issues[0].code, "invalid-value");
});

test("scanLuaPatternHighlights colors binary, regex, Lua pattern, and format strings accurately", () => {
  const src = [
    'local b = serialization.binary_pack("<I4 c16 f x ?", 1, "hi", 1.5)',
    'local f = string.format("Pi=%.2f %04X %% %z", 3.14, 15)',
    'local r1 = string.regex_find(s, "^(?P<word>\\\\w+)[0-9]{1,3}$")',
    "local r2 = string.regex_split(s, [[\\s*[,;]\\s*]])",
    'local p1 = string.match(s, "^(%a+)=(%d+)$")',
    'local p2 = string.find(s, "a+b", { plain = true })',
  ].join("\n");

  const spans = scanLuaPatternHighlights(src);
  const textOf = (span: { start: number; end: number }) => src.slice(span.start, span.end);

  // Binary pack: `<` anchor, `I`/`c`/`f` specifier, `4`/`16` quantifier, `x` escape, `?` invalid
  const binSpans = spans.filter((sp) => sp.kind === "binary");
  assert.ok(binSpans.some((sp) => sp.category === "anchor" && textOf(sp) === "<"));
  assert.ok(binSpans.some((sp) => sp.category === "specifier" && textOf(sp) === "I"));
  assert.ok(binSpans.some((sp) => sp.category === "quantifier" && textOf(sp) === "4"));
  assert.ok(binSpans.some((sp) => sp.category === "specifier" && textOf(sp) === "c"));
  assert.ok(binSpans.some((sp) => sp.category === "quantifier" && textOf(sp) === "16"));
  assert.ok(binSpans.some((sp) => sp.category === "escape" && textOf(sp) === "x"));
  assert.ok(binSpans.some((sp) => sp.category === "invalid" && textOf(sp) === "?"));

  // Format string: `%.2` quantifier + `f` specifier, `%%` escape, `%z` invalid
  const fmtSpans = spans.filter((sp) => sp.kind === "format");
  assert.ok(fmtSpans.some((sp) => sp.category === "quantifier" && textOf(sp) === "%.2"));
  assert.ok(fmtSpans.some((sp) => sp.category === "specifier" && textOf(sp) === "f"));
  assert.ok(fmtSpans.some((sp) => sp.category === "escape" && textOf(sp) === "%%"));
  assert.ok(fmtSpans.some((sp) => sp.category === "invalid" && textOf(sp) === "%z"));

  // Regex in quoted string (escaped `\\w`) and long string (`\s`)
  const rxSpans = spans.filter((sp) => sp.kind === "regex");
  assert.ok(rxSpans.some((sp) => sp.category === "group" && textOf(sp) === "(?P<word>"));
  assert.ok(rxSpans.some((sp) => sp.category === "escape" && textOf(sp) === "\\\\w"));
  assert.ok(rxSpans.some((sp) => sp.category === "charClass" && textOf(sp) === "[0-9]"));
  assert.ok(rxSpans.some((sp) => sp.category === "quantifier" && textOf(sp) === "{1,3}"));
  assert.ok(rxSpans.some((sp) => sp.category === "escape" && textOf(sp) === "\\s"));
  assert.ok(rxSpans.some((sp) => sp.category === "charClass" && textOf(sp) === "[,;]"));

  // Lua pattern: `string.match` highlighted, `string.find(..., { plain = true })` skipped
  const patSpans = spans.filter((sp) => sp.kind === "lua-pattern");
  assert.ok(patSpans.some((sp) => sp.category === "anchor" && textOf(sp) === "^"));
  assert.ok(patSpans.some((sp) => sp.category === "escape" && textOf(sp) === "%a"));
  assert.ok(patSpans.some((sp) => sp.category === "group" && textOf(sp) === "("));
  const plainStart = src.indexOf('"a+b"');
  assert.ok(!patSpans.some((sp) => sp.start >= plainStart));
});

test("requiredFilesChecker detects missing required configs/scripts dir and resolves entry script", async () => {
  const tmpDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tg-req-files-"));
  try {
    const emptyGame = checkRequiredPackageItems(tmpDir, "game");
    assert.deepEqual(emptyGame.missingConfigFiles, ["display.json", "game.json"]);
    assert.deepEqual(emptyGame.missingDirs, ["scripts/"]);
    assert.deepEqual(emptyGame.allMissing, ["display.json", "game.json", "scripts/"]);

    const emptyScreensaver = checkRequiredPackageItems(tmpDir, "screensaver");
    assert.deepEqual(emptyScreensaver.allMissing, ["display.json", "screensaver.json", "scripts/"]);

    await fs.promises.writeFile(path.join(tmpDir, "display.json"), "{}", "utf8");
    await fs.promises.writeFile(
      path.join(tmpDir, "game.json"),
      JSON.stringify({ entry: "core/main" }),
      "utf8"
    );
    await fs.promises.mkdir(path.join(tmpDir, "scripts", "core"), { recursive: true });

    const completeGame = checkRequiredPackageItems(tmpDir, "game");
    assert.deepEqual(completeGame.allMissing, []);
    assert.equal(completeGame.signature, "");

    const resolvedEntry = resolveConfiguredEntryScriptPath(tmpDir, "game");
    assert.equal(resolvedEntry, path.resolve(tmpDir, "scripts", "core", "main.lua"));
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("manifestIntellisense provides field/enum/path/key completions and hover for all 5 config files", async () => {
  const tmpDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tg-manifest-intelli-"));
  try {
    await fs.promises.mkdir(path.join(tmpDir, "scripts", "sub"), { recursive: true });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "img"), { recursive: true });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "language", "zh_cn", "package"), {
      recursive: true,
    });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "language", "en_us", "package"), {
      recursive: true,
    });
    await fs.promises.writeFile(path.join(tmpDir, "scripts", "main.lua"), "", "utf8");
    await fs.promises.writeFile(path.join(tmpDir, "scripts", "sub", "boot.lua"), "", "utf8");
    await fs.promises.writeFile(path.join(tmpDir, "assets", "img", "icon.png"), "png", "utf8");
    await fs.promises.writeFile(path.join(tmpDir, "assets", "img", "logo.txt"), "ascii", "utf8");
    await fs.promises.writeFile(
      path.join(tmpDir, "assets", "language", "zh_cn", "package", "display.json"),
      JSON.stringify({ game_title: "俄罗斯方块" }),
      "utf8"
    );

    // 1. Root field completion excludes already-existing keys
    const gamePartial = '{\n  "name": "Demo",\n  \n}';
    const keyOffset = gamePartial.indexOf("  \n}") + 2;
    const gameFields = getManifestCompletions("game.json", gamePartial, keyOffset, tmpDir);
    const fieldLabels = gameFields.map((c) => c.label);
    assert.ok(!fieldLabels.includes("name"));
    assert.ok(fieldLabels.includes("target_fps"));
    assert.ok(fieldLabels.includes("entry"));
    assert.ok(fieldLabels.includes("best_score"));

    // 2. target_fps enum completion
    const fpsText = '{\n  "target_fps": \n}';
    const fpsItems = getManifestCompletions(
      "screensaver.json",
      fpsText,
      fpsText.indexOf(": ") + 2,
      tmpDir
    );
    assert.deepEqual(
      fpsItems.map((c) => c.label),
      ["30", "60", "120"]
    );

    // 3. entry script completion lists scripts/*.lua
    const entryText = '{\n  "entry": ""\n}';
    const entryItems = getManifestCompletions(
      "game.json",
      entryText,
      entryText.indexOf('""') + 1,
      tmpDir
    );
    assert.deepEqual(
      entryItems.map((c) => c.label),
      ["main.lua", "sub/boot.lua"]
    );

    // 4. display.json icon.path filters by sibling `type`
    const iconImgText = '{\n  "icon": {\n    "type": "image",\n    "path": ""\n  }\n}';
    const iconImgItems = getManifestCompletions(
      "display.json",
      iconImgText,
      iconImgText.indexOf('"path": ""') + 9,
      tmpDir
    );
    assert.deepEqual(
      iconImgItems.map((c) => c.label),
      ["img/icon.png"]
    );

    // 5. display.json i18n key completion reads assets/language/*/package/display.json
    const dispI18n = '{\n  "title": {\n    "type": "i18n",\n    "key": ""\n  }\n}';
    const i18nKeyItems = getManifestCompletions(
      "display.json",
      dispI18n,
      dispI18n.indexOf('"key": ""') + 8,
      tmpDir
    );
    assert.ok(i18nKeyItems.some((c) => c.label === "game_title" && c.detail === "俄罗斯方块"));

    // 6. actions.json physical key code completion + hover + action summary extraction
    const actionsText = JSON.stringify(
      {
        move_left: {
          description: "向左移动",
          keys: [["a"], ["left"]],
        },
      },
      null,
      2
    );
    const keyCursor = actionsText.indexOf('"left"') + 3;
    const ctx = analyzeJsonCursorContext(actionsText, keyCursor);
    assert.equal(ctx.mode, "arrayItem");
    assert.deepEqual(ctx.path, ["move_left", "keys", 1, 0]);
    const keyItems = getManifestCompletions("actions.json", actionsText, keyCursor, tmpDir);
    assert.ok(keyItems.some((c) => c.label === "space"));
    assert.ok(keyItems.some((c) => c.label === "left_ctrl"));

    const keyHover = resolveManifestHover("actions.json", actionsText, keyCursor);
    assert.ok(keyHover?.markdown.includes("方向键 ←"));
    assert.ok(getPhysicalKeyCodeInfo("KENTER")?.description.includes("小键盘回车"));

    const summaries = extractActionSummaries(actionsText);
    assert.deepEqual(summaries, [
      { id: "move_left", description: "向左移动", keysPreview: "a / left" },
    ]);

    // 7. Hover on manifest property key and enum value
    const pkgText = '{\n  "package": "tui game",\n  "type": "screensaver"\n}';
    const typeKeyHover = resolveManifestHover("package.json", pkgText, pkgText.indexOf('"type"') + 2);
    assert.ok(typeKeyHover?.markdown.includes("模组包类型"));
    const typeValHover = resolveManifestHover(
      "package.json",
      pkgText,
      pkgText.indexOf('"screensaver"') + 3
    );
    assert.ok(typeValHover?.markdown.includes("屏保包"));
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("luaI18nIndex supports i18n.get_value completion, validation, hover preview, and exact-line links", async () => {
  const tmpDir = await fs.promises.mkdtemp(path.join(os.tmpdir(), "tg-lua-i18n-"));
  try {
    await fs.promises.mkdir(path.join(tmpDir, "assets", "language", "zh_cn", "package"), {
      recursive: true,
    });
    await fs.promises.mkdir(path.join(tmpDir, "assets", "language", "en_us"), {
      recursive: true,
    });
    await fs.promises.writeFile(
      path.join(tmpDir, "assets", "language", "zh_cn", "ui.json"),
      '{\n  "title": "主菜单",\n  "start": "开始游戏"\n}\n',
      "utf8"
    );
    await fs.promises.writeFile(
      path.join(tmpDir, "assets", "language", "en_us", "ui.json"),
      '{\n  "title": "Main Menu"\n}\n',
      "utf8"
    );
    // Manifest package file should NOT be indexed as a Lua script namespace
    await fs.promises.writeFile(
      path.join(tmpDir, "assets", "language", "zh_cn", "package", "game.json"),
      '{"name":"X"}',
      "utf8"
    );

    const index = loadLuaI18nIndex(tmpDir, "game");
    assert.deepEqual([...index.namespaces.keys()], ["ui"]);
    assert.equal(index.namespaces.get("ui")?.get("zh_cn")?.keys.get("start")?.line, 2);

    const luaSrc = [
      'local t1 = i18n.get_value("ui", "title")',
      'local t2 = i18n.get_value("ui", "start")',
      'local t3 = i18n.get_value("missing_ns", "foo")',
    ].join("\n");

    assert.equal(scanLuaI18nCalls(luaSrc).length, 3);

    // Validation catches missing key in en_us and unknown namespace
    const issues = validateLuaI18nCalls(luaSrc, index, "zh_cn");
    assert.equal(issues.length, 2);
    assert.equal(issues[0].code, "lua-i18n-missing-key");
    assert.ok(issues[0].message.includes("en_us"));
    assert.equal(issues[1].code, "lua-i18n-unknown-namespace");

    // Hover on key shows multi-language preview
    const hoverPos = luaSrc.indexOf('"title"') + 2;
    const hover = resolveLuaI18nHover(luaSrc, hoverPos, index);
    assert.ok(hover?.markdown.includes("主菜单"));
    assert.ok(hover?.markdown.includes("Main Menu"));

    // DocumentLink jumps to exact line 2 for "start"
    const links = resolveLuaI18nLinks(luaSrc, index, "zh_cn");
    const startLink = links.find((l) => l.line === 2);
    assert.ok(startLink);
    assert.ok(startLink.filePath.endsWith(path.join("zh_cn", "ui.json")));

    // Completion context for arg 0 and arg 1
    const typingNs = 'i18n.get_value("u")';
    const nsCtx = findLuaI18nCompletionContext(typingNs, typingNs.indexOf('"u"') + 2);
    assert.equal(nsCtx?.argIndex, 0);

    const typingKey = 'i18n.get_value("ui", "st")';
    const keyCtx = findLuaI18nCompletionContext(typingKey, typingKey.indexOf("st") + 2);
    assert.equal(keyCtx?.argIndex, 1);
    assert.equal(keyCtx?.namespaceValue, "ui");
  } finally {
    await fs.promises.rm(tmpDir, { recursive: true, force: true });
  }
});

test("colorLiteralScanner detects #RRGGBB and rgb(r,g,b) in Lua and JSON rich-text and formats presentations", () => {
  const luaSrc = [
    '-- "#112233" comment should be ignored',
    'local c1 = "#ff8000"',
    "local c2 = '#AABBCC'",
    'draw.text(0, 0, "hi", { fg = "rgb(10, 20, 30)", bg = "rgb(300, 0, 0)" })',
    'local rt = "f%<fg:#00ff88>Hello <bg:rgb(1,2,3)>World</bg></fg>"',
    'local plain = "<fg:#00ff88> not rich text"',
  ].join("\n");

  const luaColors = scanLuaColorLiterals(luaSrc);
  assert.equal(luaColors.length, 5);
  assert.deepEqual(
    luaColors.map((c) => [luaSrc.slice(c.start, c.end), c.red, c.green, c.blue, c.format]),
    [
      ["#ff8000", 255, 128, 0, "hex-lower"],
      ["#AABBCC", 170, 187, 204, "hex-upper"],
      ["rgb(10, 20, 30)", 10, 20, 30, "rgb"],
      ["#00ff88", 0, 255, 136, "hex-lower"],
      ["rgb(1,2,3)", 1, 2, 3, "rgb"],
    ]
  );

  const jsonSrc = JSON.stringify({
    msg: "f%<fg:#123456>Hi</fg>",
    raw: "#123456",
  });
  const jsonColors = scanJsonColorLiterals(jsonSrc);
  assert.equal(jsonColors.length, 1);
  assert.equal(jsonSrc.slice(jsonColors[0].start, jsonColors[0].end), "#123456");

  assert.equal(formatColorLiteral(255, 128, 0, "hex-lower"), "#ff8000");
  assert.equal(formatColorLiteral(255, 128, 0, "hex-upper"), "#FF8000");
  assert.equal(formatColorLiteral(255, 128, 0, "rgb"), "rgb(255, 128, 0)");
});

test("luaEventContext narrows event.data fields & values across if/elseif/and/or/early-return/alias", () => {
  // 1. Standard if / elseif branches
  const src1 = [
    "function HandleEvent(ev)",
    '  if ev.type == "mouse" then',
    "    local k = ev.data.",
    '  elseif ev.type == "action" then',
    '    if ev.data.action == "" then end',
    "  end",
    "end",
  ].join("\n");

  const mousePos = src1.indexOf("ev.data.") + "ev.data.".length;
  const mouseCtx = findEventDataCompletionContext(src1, mousePos);
  assert.equal(mouseCtx?.kind, "field");
  assert.deepEqual(mouseCtx?.eventTypes, ["mouse"]);
  const mouseFieldNames = collectFieldsForEventTypes(mouseCtx!.eventTypes).map((e) => e.field.name);
  assert.ok(mouseFieldNames.includes("relative_x"));
  assert.ok(mouseFieldNames.includes("slice_id"));
  assert.ok(mouseFieldNames.includes("button"));

  const actionValPos = src1.indexOf('ev.data.action == ""') + 'ev.data.action == "'.length;
  const actionCtx = findEventDataCompletionContext(src1, actionValPos);
  assert.equal(actionCtx?.kind, "fieldValue");
  assert.equal(actionCtx?.fieldName, "action");
  assert.deepEqual(actionCtx?.eventTypes, ["action"]);

  // 2. Inline `and` condition + early-return guard + local `data` alias
  const src2 = [
    "function HandleEvent(event)",
    '  if event.type == "key" and event.data.key == "space" then',
    "    return",
    "  end",
    '  if event.type ~= "timer" then return end',
    "  local d = event.data",
    '  if d.kind == "finished" then',
    "    local c = d.executed_count",
    "  end",
    "end",
  ].join("\n");

  const keyHoverPos = src2.indexOf('"space"') + 2;
  const keyHover = resolveEventDataHover(src2, keyHoverPos);
  assert.ok(keyHover?.markdown.includes("空格键"));

  const guardNarrow = computeActiveEventNarrowing(src2, src2.indexOf("d.executed_count"));
  assert.deepEqual(guardNarrow.eventVars.get("event"), ["timer"]);
  assert.equal(guardNarrow.dataAliases.get("d"), "event");

  const fieldHoverPos = src2.indexOf("executed_count") + 2;
  const fieldHover = resolveEventDataHover(src2, fieldHoverPos);
  assert.ok(fieldHover?.markdown.includes("累计已触发次数"));
  assert.ok(fieldHover?.markdown.includes('"timer"'));

  // 3. Hover on action ID string resolves actions.json metadata
  const src3 = 'if event.type == "action" then\n  if event.data.action == "drop" then end\nend';
  const actHover = resolveEventDataHover(src3, src3.indexOf('"drop"') + 2, [
    { id: "drop", description: "硬降到底", keysPreview: "space" },
  ]);
  assert.ok(actHover?.markdown.includes("硬降到底"));
  assert.ok(actHover?.markdown.includes("space"));
});

test("generated LuaLS meta files include structured return-table classes", () => {
  const metaDir = path.resolve(__dirname, "..", "..", "lua-meta", "zh_cn", "library");
  const sliceMeta = fs.readFileSync(path.join(metaDir, "slice.lua"), "utf8");
  assert.ok(sliceMeta.includes("---@class tg.SliceInfo"));
  assert.ok(sliceMeta.includes("---@field width integer"));
  assert.ok(sliceMeta.includes("---@class tg.SliceList"));
  assert.ok(sliceMeta.includes("---@return tg.SliceInfo"));
  assert.ok(sliceMeta.includes("---@return tg.SliceList"));

  const dateMeta = fs.readFileSync(path.join(metaDir, "date.lua"), "utf8");
  assert.ok(dateMeta.includes("---@class tg.DateTime"));
  assert.ok(dateMeta.includes("---@return integer|tg.DateTime"));
  assert.ok(dateMeta.includes("---@return tg.DateTime"));

  const effectMeta = fs.readFileSync(path.join(metaDir, "effect.lua"), "utf8");
  assert.ok(effectMeta.includes("---@class tg.EffectCellsItem"));
  assert.ok(effectMeta.includes("---@class tg.EffectCellsList"));

  const lifecycleMeta = fs.readFileSync(path.join(metaDir, "lifecycle.lua"), "utf8");
  assert.ok(lifecycleMeta.includes("---@alias tg.ScreensaverEventType"));
  assert.ok(lifecycleMeta.includes("---@class tg.ScreensaverEvent"));
  assert.ok(lifecycleMeta.includes("---@class tg.ScreensaverInitContext"));
});

test("screensaver event filtering restricts available events, suppresses unreachable event.data completion, and emits warnings", () => {
  const ssEvents = getEventSchemasForPackage("screensaver")
    .map((s) => s.type)
    .sort();
  assert.deepEqual(ssEvents, ["error", "file", "focus", "i18n", "image", "resize", "timer"]);
  assert.equal(getEventSchemasForPackage("game").length, 17);

  const src = [
    "function HandleEvent(event)",
    '  if event.type == "resize" then',
    "    local w = event.data.",
    '  elseif event.type == "mouse" then',
    "    local b = event.data.",
    '  elseif "action" == event.type then',
    "    return",
    '  elseif event.type == "timer" then',
    "    return",
    "  end",
    "end",
  ].join("\n");

  // Screensaver warns on game-only events ("mouse", "action") but NOT on "resize" or "timer"
  const ssIssues = findEventTypeComparisonIssues(src, "screensaver", "zh_cn");
  assert.deepEqual(
    ssIssues.map((i) => i.eventType),
    ["mouse", "action"]
  );
  assert.equal(findEventTypeComparisonIssues(src, "game", "zh_cn").length, 0);

  // Screensaver allows `event.data.` completion inside `resize`, suppresses it inside `mouse`
  const resizePos = src.indexOf("local w = event.data.") + "local w = event.data.".length;
  const mousePos = src.indexOf("local b = event.data.") + "local b = event.data.".length;
  assert.deepEqual(findEventDataCompletionContext(src, resizePos, "screensaver")?.eventTypes, [
    "resize",
  ]);
  assert.equal(findEventDataCompletionContext(src, mousePos, "screensaver"), undefined);
  assert.deepEqual(findEventDataCompletionContext(src, mousePos, "game")?.eventTypes, ["mouse"]);

  // Hover on `"mouse"` in screensaver clearly notes game-only session restriction
  const mouseHover = resolveEventDataHover(src, src.indexOf('"mouse"') + 2, undefined, "screensaver");
  assert.ok(mouseHover?.markdown.includes("仅游戏会话"));
  assert.ok(mouseHover?.markdown.includes("当前为屏保包"));
});
