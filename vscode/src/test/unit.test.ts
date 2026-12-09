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
  analyzeLuaCallContext,
  formatLuaTableKey,
} from "../lua/luaCallContext";
import {
  TUI_GAME_DISABLED_BUILTINS,
  mergeRuntimeBuiltin,
  mergeRuntimeSpecial,
  mergeWorkspaceLibrary,
  removeWorkspaceLibrary,
  toLuaLsPath,
} from "../lua/luaConfig";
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
import { validateApiVersionExpression } from "../manifest/apiVersionParser";
import { isValidPhysicalKeyCode } from "../manifest/keyCodes";
import {
  inspectEntryScriptCallbacks,
  validateEntryScriptCallbacks,
} from "../manifest/entryScriptValidator";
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
