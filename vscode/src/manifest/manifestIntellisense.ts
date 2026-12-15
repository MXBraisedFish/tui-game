import * as fs from "node:fs";
import * as path from "node:path";
import { JsonNode, JsonProperty, parseJsonAst } from "./jsonAst";
import { PHYSICAL_KEY_CODES, getPhysicalKeyCodeInfo } from "./keyCodes";
import { ManifestFileKind } from "./validator";

export interface ManifestFieldEnumOption {
  readonly value: string | number | boolean;
  readonly label: string;
  readonly description: string;
}

export interface ManifestFieldSpec {
  readonly name: string;
  readonly type: string;
  readonly required: boolean;
  readonly defaultValue?: string;
  readonly summary: string;
  readonly detail: string;
  readonly valueSnippet: string;
  readonly valueKind?:
    | "enum"
    | "boolean"
    | "langTable"
    | "entryScript"
    | "assetPath"
    | "languageArray"
    | "i18nKey"
    | "actionKeys";
  readonly enumOptions?: readonly ManifestFieldEnumOption[];
}

export interface JsonCursorContext {
  /** Path from root object to the current property or array slot. */
  readonly path: readonly (string | number)[];
  readonly mode: "propertyKey" | "propertyValue" | "arrayItem" | "none";
  readonly inString: boolean;
  /** Offset of opening quote if `inString`, else start of word/cursor. */
  readonly tokenStart: number;
  /** Offset right after closing quote if `inString` and closed, else cursor. */
  readonly tokenEnd: number;
  /** True when in `propertyKey` mode and a `:` already follows the key token. */
  readonly hasColonAfterKey: boolean;
  /** Keys already defined on the current enclosing object. */
  readonly siblingKeys: ReadonlySet<string>;
  /** Known string property values on the current enclosing object (e.g. `type: "image"`). */
  readonly siblingStringValues: ReadonlyMap<string, string>;
}

export interface ManifestCompletionCandidate {
  readonly label: string;
  readonly kind: "property" | "value" | "enum" | "snippet" | "file" | "keyword";
  readonly detail: string;
  readonly documentation: string;
  readonly insertText: string;
  readonly isSnippet: boolean;
  readonly replaceStart: number;
  readonly replaceEnd: number;
  readonly sortText: string;
}

export interface ManifestHoverResult {
  readonly markdown: string;
  readonly start: number;
  readonly end: number;
}

const LANG_TABLE_FIELDS: readonly ManifestFieldSpec[] = [
  {
    name: "type",
    type: '"text" | "i18n"',
    required: true,
    summary: "语言配置表类型。",
    detail: "指定使用直接文本（`\"text\"`）还是国际化键引用（`\"i18n\"`）。",
    valueSnippet: '"${1|text,i18n|}"',
    valueKind: "enum",
    enumOptions: [
      { value: "text", label: "text", description: "直接内联文本模式（搭配 `text` 字段使用）" },
      { value: "i18n", label: "i18n", description: "多语言翻译键模式（搭配 `key` 与 `callback` 字段使用）" },
    ],
  },
  {
    name: "text",
    type: "string",
    required: true,
    summary: "直接展示的文本内容（`type = \"text\"` 时必填）。",
    detail: "支持普通字符串或 `f%` 富文本格式。",
    valueSnippet: '"$1"',
  },
  {
    name: "key",
    type: "string",
    required: true,
    summary: "多语言翻译键（`type = \"i18n\"` 时必填）。",
    detail: "对应 `assets/language/<lang>/package/<config>.json` 中的翻译键名。",
    valueSnippet: '"$1"',
    valueKind: "i18nKey",
  },
  {
    name: "callback",
    type: "string",
    required: true,
    summary: "翻译缺失时的回退展示文本（`type = \"i18n\"` 时必填）。",
    detail: "当目标语言文件不存在或缺失 `key` 时回退显示该文本。",
    valueSnippet: '"$1"',
  },
];

const VISUAL_ASSET_FIELDS: readonly ManifestFieldSpec[] = [
  {
    name: "type",
    type: '"image" | "text"',
    required: true,
    summary: "视觉资源类型。",
    detail: "支持图片资源（`\"image\"`）或纯文本字符画资源（`\"text\"`）。",
    valueSnippet: '"${1|image,text|}"',
    valueKind: "enum",
    enumOptions: [
      { value: "image", label: "image", description: "图片资源（`.png` / `.jpg` / `.jpeg`）" },
      { value: "text", label: "text", description: "纯文本字符画资源（`.txt`）" },
    ],
  },
  {
    name: "path",
    type: "string",
    required: true,
    summary: "相对于 `assets/` 目录的资源文件路径。",
    detail: "`type = \"image\"` 时仅支持 `.png`、`.jpg`、`.jpeg`；`type = \"text\"` 时仅支持 `.txt`。",
    valueSnippet: '"$1"',
    valueKind: "assetPath",
  },
  {
    name: "block",
    type: '"half_block" | "mix_block"',
    required: false,
    defaultValue: '"half_block"',
    summary: "图片转换时的块字符渲染模式。",
    detail: "仅对图片展示生效，控制半块或混合块渲染风格。",
    valueSnippet: '"${1|half_block,mix_block|}"',
    valueKind: "enum",
    enumOptions: [
      { value: "half_block", label: "half_block", description: "半块字符渲染模式（默认）" },
      { value: "mix_block", label: "mix_block", description: "混合块字符渲染模式" },
    ],
  },
];

const BEST_SCORE_FIELDS: readonly ManifestFieldSpec[] = [
  {
    name: "enable",
    type: "boolean",
    required: true,
    summary: "是否启用最佳记录功能。",
    detail: "启用后入口脚本应定义 `SaveBest()` 回调以返回最佳记录。",
    valueSnippet: "${1|true,false|}",
    valueKind: "boolean",
  },
  {
    name: "empty_text",
    type: "string | LanguageConfigTable",
    required: false,
    summary: "尚无最佳记录时的占位展示文本。",
    detail: "可填写字符串，或填写 `text` / `i18n` 语言配置表对象。",
    valueSnippet: '"$1"',
    valueKind: "langTable",
  },
];

const ACTION_ITEM_FIELDS: readonly ManifestFieldSpec[] = [
  {
    name: "description",
    type: "string | LanguageConfigTable",
    required: true,
    summary: "动作的展示说明文字。",
    detail: "将在设置与按键绑定界面展示，支持字符串或语言配置表。",
    valueSnippet: '"$1"',
    valueKind: "langTable",
  },
  {
    name: "keys",
    type: "string[][]",
    required: true,
    summary: "动作绑定的物理按键列表（最多 2 组，每组 1–2 个键码）。",
    detail: "键码须遵循 `KEY.md` 规范，例如 `[[\"a\"], [\"left\"]]` 或 `[[\"left_ctrl\", \"r\"]`]。",
    valueSnippet: '[["$1"]]',
    valueKind: "actionKeys",
  },
  {
    name: "lock",
    type: "boolean",
    required: false,
    defaultValue: "false",
    summary: "是否锁定该按键绑定，禁止玩家在设置中修改。",
    detail: "设为 `true` 时玩家无法自定义覆盖此动作按键。",
    valueSnippet: "${1|false,true|}",
    valueKind: "boolean",
  },
  {
    name: "priority",
    type: "integer",
    required: false,
    defaultValue: "0",
    summary: "动作冲突时的触发优先级。",
    detail: "数值越小优先级越高（整数）。",
    valueSnippet: "${1:0}",
  },
];

const ROOT_SCHEMAS: Readonly<Record<ManifestFileKind, readonly ManifestFieldSpec[]>> = {
  "package.json": [
    {
      name: "package",
      type: '"tui game"',
      required: false,
      summary: "TUI GAME 模组包标识字段。",
      detail: "用于向 IDE 与工具链声明当前目录为 TUI GAME 模组包，固定值 `\"tui game\"`。",
      valueSnippet: '"tui game"',
      valueKind: "enum",
      enumOptions: [{ value: "tui game", label: "tui game", description: "TUI GAME 模组包标识" }],
    },
    {
      name: "mod_id",
      type: "string",
      required: true,
      summary: "模组包全局唯一标识符。",
      detail: "仅允许 ASCII 字母、数字和下划线（`^[A-Za-z0-9_]+$`）。",
      valueSnippet: '"${1:my_package}"',
    },
    {
      name: "manifest_version",
      type: "integer[]",
      required: true,
      summary: "支持的清单协议版本号数组。",
      detail: "非空正整数数组，当前版本填写 `[1]`。",
      valueSnippet: "[1]",
    },
    {
      name: "type",
      type: '"game" | "screensaver"',
      required: true,
      summary: "模组包类型。",
      detail: "决定当前包是交互式游戏（`\"game\"`）还是屏保（`\"screensaver\"`）。",
      valueSnippet: '"${1|game,screensaver|}"',
      valueKind: "enum",
      enumOptions: [
        { value: "game", label: "game", description: "游戏包（需配备 `game.json` 与 `actions.json`）" },
        { value: "screensaver", label: "screensaver", description: "屏保包（需配备 `screensaver.json`）" },
      ],
    },
    {
      name: "version",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "模组包展示版本号。",
      detail: "可填写字符串（如 `\"1.0.0\"`），或填写 `text` / `i18n` 语言配置表。",
      valueSnippet: '"${1:1.0.0}"',
      valueKind: "langTable",
    },
    {
      name: "version_code",
      type: "integer",
      required: true,
      summary: "用于版本比较的非负整数版本码。",
      detail: "必须为大于等于 `0` 的整数，每次发布升级建议递增。",
      valueSnippet: "${1:1}",
    },
    {
      name: "api_version",
      type: "string",
      required: true,
      summary: "兼容的 TUI GAME Lua API 版本范围表达式。",
      detail: "支持精确值、通配符或区间语法，例如 `\"1.*\"`、`\">=1.0, <2.0\"`。",
      valueSnippet: '"${1:1.*}"',
    },
  ],

  "display.json": [
    {
      name: "title",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "模组包展示标题。",
      detail: "用于商店或菜单列表展示，支持普通字符串或语言配置表。",
      valueSnippet: '"$1"',
      valueKind: "langTable",
    },
    {
      name: "description",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "模组包简介文本。",
      detail: "支持普通字符串、富文本或语言配置表。",
      valueSnippet: '"$1"',
      valueKind: "langTable",
    },
    {
      name: "author",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "作者名称。",
      detail: "支持普通字符串或语言配置表。",
      valueSnippet: '"$1"',
      valueKind: "langTable",
    },
    {
      name: "icon",
      type: "VisualAsset",
      required: false,
      summary: "模组包图标配置对象。",
      detail: "包含 `type`（`\"image\"` | `\"text\"`）、`path`（相对于 `assets/`）与可选 `block`。",
      valueSnippet: '{\n  "type": "${1|image,text|}",\n  "path": "$2"\n}',
    },
    {
      name: "banner",
      type: "VisualAsset",
      required: false,
      summary: "模组包横幅配置对象。",
      detail: "包含 `type`（`\"image\"` | `\"text\"`）、`path`（相对于 `assets/`）与可选 `block`。",
      valueSnippet: '{\n  "type": "${1|image,text|}",\n  "path": "$2"\n}',
    },
  ],

  "game.json": [
    {
      name: "name",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "游戏显示名称。",
      detail: "支持普通字符串或语言配置表。",
      valueSnippet: '"$1"',
      valueKind: "langTable",
    },
    {
      name: "detail",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "游戏详细说明。",
      detail: "用于详情页展示，支持普通字符串、富文本或语言配置表。",
      valueSnippet: '"$1"',
      valueKind: "langTable",
    },
    {
      name: "command",
      type: "string",
      required: true,
      summary: "通过命令行快速启动此游戏的命令名。",
      detail: "非空字符串，例如 `\"tetris\"`。",
      valueSnippet: '"$1"',
    },
    {
      name: "entry",
      type: "string",
      required: true,
      summary: "入口 Lua 脚本路径（相对于 `scripts/` 目录）。",
      detail: "例如 `\"main.lua\"` 或 `\"main\"`；该脚本须定义完整生命周期回调。",
      valueSnippet: '"${1:main.lua}"',
      valueKind: "entryScript",
    },
    {
      name: "min_width",
      type: "integer",
      required: false,
      defaultValue: "0",
      summary: "游戏运行所需的最小终端宽度（列数）。",
      detail: "非负整数，终端小于该宽度时引擎会提示调整窗口。",
      valueSnippet: "${1:80}",
    },
    {
      name: "min_height",
      type: "integer",
      required: false,
      defaultValue: "0",
      summary: "游戏运行所需的最小终端高度（行数）。",
      detail: "非负整数，终端小于该高度时引擎会提示调整窗口。",
      valueSnippet: "${1:24}",
    },
    {
      name: "mouse",
      type: "boolean",
      required: false,
      defaultValue: "false",
      summary: "是否启用鼠标事件捕获。",
      detail: "启用后可在 `HandleEvent` 中接收 `mouse` 及组件交互事件。",
      valueSnippet: "${1|true,false|}",
      valueKind: "boolean",
    },
    {
      name: "truecolor",
      type: "boolean",
      required: false,
      defaultValue: "false",
      summary: "是否要求终端支持 24-bit 真彩色。",
      detail: "设为 `true` 时将声明此游戏依赖真彩色终端。",
      valueSnippet: "${1|true,false|}",
      valueKind: "boolean",
    },
    {
      name: "target_fps",
      type: "30 | 60 | 120",
      required: false,
      defaultValue: "60",
      summary: "目标渲染帧率。",
      detail: "仅允许 `30`、`60` 或 `120`。",
      valueSnippet: "${1|60,30,120|}",
      valueKind: "enum",
      enumOptions: [
        { value: 30, label: "30", description: "30 FPS（低功耗 / 慢节奏游戏）" },
        { value: 60, label: "60", description: "60 FPS（默认推荐帧率）" },
        { value: 120, label: "120", description: "120 FPS（高刷动画）" },
      ],
    },
    {
      name: "language",
      type: "string[]",
      required: true,
      summary: "游戏支持的语言代码列表。",
      detail: "每项对应 `assets/language/<lang>/` 下的语言目录，例如 `[\"zh_cn\", \"en_us\"]`。",
      valueSnippet: '["${1:zh_cn}"]',
      valueKind: "languageArray",
    },
    {
      name: "save_game",
      type: "boolean",
      required: false,
      defaultValue: "false",
      summary: "是否支持存档与继续游戏。",
      detail: "设为 `true` 时入口脚本应实现 `SaveGame()` 回调。",
      valueSnippet: "${1|true,false|}",
      valueKind: "boolean",
    },
    {
      name: "best_score",
      type: "BestScoreConfig",
      required: false,
      summary: "最佳记录配置对象。",
      detail: "包含必填 `enable`（boolean）及可选 `empty_text`（语言配置表）。",
      valueSnippet: '{\n  "enable": ${1|true,false|}\n}',
    },
  ],

  "screensaver.json": [
    {
      name: "name",
      type: "string | LanguageConfigTable",
      required: true,
      summary: "屏保显示名称。",
      detail: "支持普通字符串或语言配置表。",
      valueSnippet: '"$1"',
      valueKind: "langTable",
    },
    {
      name: "command",
      type: "string",
      required: true,
      summary: "通过命令行快速启动此屏保的命令名。",
      detail: "非空字符串。",
      valueSnippet: '"$1"',
    },
    {
      name: "entry",
      type: "string",
      required: true,
      summary: "入口 Lua 脚本路径（相对于 `scripts/` 目录）。",
      detail: "例如 `\"main.lua\"` 或 `\"main\"`。",
      valueSnippet: '"${1:main.lua}"',
      valueKind: "entryScript",
    },
    {
      name: "min_width",
      type: "integer",
      required: false,
      defaultValue: "0",
      summary: "屏保运行所需的最小终端宽度（列数）。",
      detail: "非负整数。",
      valueSnippet: "${1:40}",
    },
    {
      name: "min_height",
      type: "integer",
      required: false,
      defaultValue: "0",
      summary: "屏保运行所需的最小终端高度（行数）。",
      detail: "非负整数。",
      valueSnippet: "${1:12}",
    },
    {
      name: "truecolor",
      type: "boolean",
      required: false,
      defaultValue: "false",
      summary: "是否要求终端支持 24-bit 真彩色。",
      detail: "布尔值。",
      valueSnippet: "${1|true,false|}",
      valueKind: "boolean",
    },
    {
      name: "target_fps",
      type: "30 | 60 | 120",
      required: false,
      defaultValue: "60",
      summary: "屏保目标渲染帧率。",
      detail: "仅允许 `30`、`60` 或 `120`。",
      valueSnippet: "${1|60,30,120|}",
      valueKind: "enum",
      enumOptions: [
        { value: 30, label: "30", description: "30 FPS（省电屏保）" },
        { value: 60, label: "60", description: "60 FPS（默认推荐帧率）" },
        { value: 120, label: "120", description: "120 FPS（高刷动画）" },
      ],
    },
  ],

  "actions.json": [],
};

const COMMON_LOCALE_HINTS: readonly { code: string; desc: string }[] = [
  { code: "zh_cn", desc: "简体中文" },
  { code: "en_us", desc: "English (US)" },
  { code: "zh_tw", desc: "繁體中文" },
  { code: "ja_jp", desc: "日本語" },
  { code: "ko_kr", desc: "한국어" },
];

type Frame =
  | {
      kind: "object";
      currentKey?: string;
      awaitingValue: boolean;
      expectKeyOrClose: boolean;
      seenKeys: Set<string>;
      stringValues: Map<string, string>;
    }
  | {
      kind: "array";
      index: number;
    };

function isWhitespace(ch: string): boolean {
  return ch === " " || ch === "\t" || ch === "\r" || ch === "\n";
}

function findNextNonWhitespace(text: string, from: number): number {
  let i = from;
  while (i < text.length && isWhitespace(text[i])) {
    i += 1;
  }
  return i;
}

/**
 * Tolerant JSON cursor context analyzer that works on incomplete JSON while typing.
 */
export function analyzeJsonCursorContext(text: string, offset: number): JsonCursorContext {
  const clamped = Math.max(0, Math.min(offset, text.length));
  const stack: Frame[] = [];

  let i = 0;
  let inString = false;
  let strStart = 0;
  let strBuf = "";

  const pushPathFromStack = (): (string | number)[] => {
    const out: (string | number)[] = [];
    for (const frame of stack) {
      if (frame.kind === "object") {
        if (frame.awaitingValue && frame.currentKey !== undefined) {
          out.push(frame.currentKey);
        }
      } else {
        out.push(frame.index);
      }
    }
    return out;
  };

  while (i < clamped) {
    const ch = text[i];

    if (inString) {
      if (ch === "\\" && i + 1 < clamped) {
        strBuf += text[i + 1];
        i += 2;
        continue;
      }
      if (ch === '"') {
        // String ended strictly before `clamped`
        inString = false;
        const top = stack[stack.length - 1];
        if (top && top.kind === "object") {
          if (top.awaitingValue) {
            if (top.currentKey !== undefined) {
              top.stringValues.set(top.currentKey, strBuf);
            }
          } else {
            top.currentKey = strBuf;
            top.seenKeys.add(strBuf);
            top.expectKeyOrClose = false;
          }
        }
        strBuf = "";
        i += 1;
        continue;
      }
      strBuf += ch;
      i += 1;
      continue;
    }

    // Skip single-line / block comments (for jsonc)
    if (ch === "/" && i + 1 < clamped && text[i + 1] === "/") {
      i += 2;
      while (i < clamped && text[i] !== "\n") {
        i += 1;
      }
      continue;
    }
    if (ch === "/" && i + 1 < clamped && text[i + 1] === "*") {
      i += 2;
      while (i + 1 < clamped && !(text[i] === "*" && text[i + 1] === "/")) {
        i += 1;
      }
      i = Math.min(clamped, i + 2);
      continue;
    }

    if (ch === '"') {
      inString = true;
      strStart = i;
      strBuf = "";
      i += 1;
      continue;
    }

    if (ch === "{") {
      stack.push({
        kind: "object",
        awaitingValue: false,
        expectKeyOrClose: true,
        seenKeys: new Set<string>(),
        stringValues: new Map<string, string>(),
      });
      i += 1;
      continue;
    }

    if (ch === "[") {
      stack.push({ kind: "array", index: 0 });
      i += 1;
      continue;
    }

    if (ch === "}" || ch === "]") {
      if (stack.length > 0) {
        stack.pop();
      }
      i += 1;
      continue;
    }

    if (ch === ":") {
      const top = stack[stack.length - 1];
      if (top && top.kind === "object") {
        top.awaitingValue = true;
      }
      i += 1;
      continue;
    }

    if (ch === ",") {
      const top = stack[stack.length - 1];
      if (top && top.kind === "object") {
        top.currentKey = undefined;
        top.awaitingValue = false;
        top.expectKeyOrClose = true;
      } else if (top && top.kind === "array") {
        top.index += 1;
      }
      i += 1;
      continue;
    }

    i += 1;
  }

  // If we ended inside a string, find its closing quote (on the same line)
  let tokenStart = clamped;
  let tokenEnd = clamped;
  if (inString) {
    tokenStart = strStart;
    let j = clamped;
    while (j < text.length && text[j] !== "\n" && text[j] !== "\r") {
      if (text[j] === "\\" && j + 1 < text.length) {
        j += 2;
        continue;
      }
      if (text[j] === '"') {
        tokenEnd = j + 1;
        break;
      }
      j += 1;
    }
    if (tokenEnd === clamped) {
      tokenEnd = clamped;
    }
  } else {
    // Expand bare identifier / number token around cursor
    while (tokenStart > 0 && /[A-Za-z0-9_.-]/.test(text[tokenStart - 1])) {
      tokenStart -= 1;
    }
    while (tokenEnd < text.length && /[A-Za-z0-9_.-]/.test(text[tokenEnd])) {
      tokenEnd += 1;
    }
  }

  const top = stack[stack.length - 1];
  if (!top) {
    return {
      path: [],
      mode: "none",
      inString,
      tokenStart,
      tokenEnd,
      hasColonAfterKey: false,
      siblingKeys: new Set<string>(),
      siblingStringValues: new Map<string, string>(),
    };
  }

  // Also scan forward within the same object (best-effort) to know sibling keys after cursor
  const siblingKeys = top.kind === "object" ? new Set<string>(top.seenKeys) : new Set<string>();
  const siblingStringValues =
    top.kind === "object" ? new Map<string, string>(top.stringValues) : new Map<string, string>();
  if (top.kind === "object") {
    collectTrailingObjectSiblings(text, tokenEnd, siblingKeys, siblingStringValues);
  }

  if (top.kind === "array") {
    return {
      path: pushPathFromStack(),
      mode: "arrayItem",
      inString,
      tokenStart,
      tokenEnd,
      hasColonAfterKey: false,
      siblingKeys,
      siblingStringValues,
    };
  }

  if (top.awaitingValue) {
    return {
      path: pushPathFromStack(),
      mode: "propertyValue",
      inString,
      tokenStart,
      tokenEnd,
      hasColonAfterKey: false,
      siblingKeys,
      siblingStringValues,
    };
  }

  const nextAfterToken = findNextNonWhitespace(text, tokenEnd);
  const hasColonAfterKey = nextAfterToken < text.length && text[nextAfterToken] === ":";

  return {
    path: pushPathFromStack(),
    mode: "propertyKey",
    inString,
    tokenStart,
    tokenEnd,
    hasColonAfterKey,
    siblingKeys,
    siblingStringValues,
  };
}

function collectTrailingObjectSiblings(
  text: string,
  from: number,
  seenKeys: Set<string>,
  stringValues: Map<string, string>
): void {
  let depth = 0;
  let i = from;
  let inStr = false;
  let currentKey: string | undefined;
  let afterColon = false;
  let buf = "";

  while (i < text.length) {
    const ch = text[i];
    if (inStr) {
      if (ch === "\\" && i + 1 < text.length) {
        buf += text[i + 1];
        i += 2;
        continue;
      }
      if (ch === '"') {
        inStr = false;
        if (depth === 0) {
          if (!afterColon) {
            currentKey = buf;
          } else if (currentKey !== undefined && !stringValues.has(currentKey)) {
            stringValues.set(currentKey, buf);
          }
        }
        buf = "";
        i += 1;
        continue;
      }
      buf += ch;
      i += 1;
      continue;
    }

    if (ch === '"') {
      inStr = true;
      buf = "";
      i += 1;
      continue;
    }
    if (ch === "{" || ch === "[") {
      depth += 1;
    } else if (ch === "}" || ch === "]") {
      if (depth === 0) {
        return;
      }
      depth -= 1;
    } else if (depth === 0 && ch === ":") {
      if (currentKey !== undefined) {
        seenKeys.add(currentKey);
      }
      afterColon = true;
    } else if (depth === 0 && ch === ",") {
      currentKey = undefined;
      afterColon = false;
    }
    i += 1;
  }
}

function isLanguageTablePath(fileKind: ManifestFileKind, objPath: readonly (string | number)[]): boolean {
  if (objPath.length === 1 && typeof objPath[0] === "string") {
    const k = objPath[0];
    if (fileKind === "package.json") return k === "version";
    if (fileKind === "display.json") return k === "title" || k === "description" || k === "author";
    if (fileKind === "game.json") return k === "name" || k === "detail";
    if (fileKind === "screensaver.json") return k === "name";
  }
  if (
    fileKind === "game.json" &&
    objPath.length === 2 &&
    objPath[0] === "best_score" &&
    objPath[1] === "empty_text"
  ) {
    return true;
  }
  if (fileKind === "actions.json" && objPath.length === 2 && objPath[1] === "description") {
    return true;
  }
  return false;
}

/** Resolve the list of schema fields applicable to an object at `objPath`. */
export function resolveObjectFieldSpecs(
  fileKind: ManifestFileKind,
  objPath: readonly (string | number)[],
  siblingStringValues?: ReadonlyMap<string, string>
): readonly ManifestFieldSpec[] {
  if (objPath.length === 0) {
    return ROOT_SCHEMAS[fileKind];
  }
  if (isLanguageTablePath(fileKind, objPath)) {
    const typeVal = siblingStringValues?.get("type");
    if (typeVal === "text") {
      return LANG_TABLE_FIELDS.filter((f) => f.name === "type" || f.name === "text");
    }
    if (typeVal === "i18n") {
      return LANG_TABLE_FIELDS.filter(
        (f) => f.name === "type" || f.name === "key" || f.name === "callback"
      );
    }
    return LANG_TABLE_FIELDS;
  }
  if (
    fileKind === "display.json" &&
    objPath.length === 1 &&
    (objPath[0] === "icon" || objPath[0] === "banner")
  ) {
    return VISUAL_ASSET_FIELDS;
  }
  if (fileKind === "game.json" && objPath.length === 1 && objPath[0] === "best_score") {
    return BEST_SCORE_FIELDS;
  }
  if (fileKind === "actions.json" && objPath.length === 1) {
    return ACTION_ITEM_FIELDS;
  }
  return [];
}

/** Resolve the field spec for a full property path (e.g. `["icon", "type"]`). */
export function resolveFieldSpecAtPath(
  fileKind: ManifestFileKind,
  fullPath: readonly (string | number)[]
): ManifestFieldSpec | undefined {
  if (fullPath.length === 0) {
    return undefined;
  }
  const last = fullPath[fullPath.length - 1];
  if (typeof last !== "string") {
    return undefined;
  }
  const parentPath = fullPath.slice(0, -1);
  const fields = resolveObjectFieldSpecs(fileKind, parentPath);
  return fields.find((f) => f.name === last);
}

function listFilesRecursive(rootDir: string, extensions: readonly string[]): string[] {
  const results: string[] = [];
  const extSet = new Set(extensions.map((e) => e.toLowerCase()));
  const walk = (dir: string, relPrefix: string): void => {
    let entries: fs.Dirent[];
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      if (entry.name.startsWith(".")) {
        continue;
      }
      const nextRel = relPrefix ? `${relPrefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) {
        walk(path.join(dir, entry.name), nextRel);
      } else if (entry.isFile()) {
        const ext = path.extname(entry.name).toLowerCase();
        if (extSet.has(ext)) {
          results.push(nextRel);
        }
      }
    }
  };
  walk(rootDir, "");
  return results.sort();
}

function listLanguageDirs(packageRoot: string): string[] {
  const langRoot = path.join(packageRoot, "assets", "language");
  try {
    return fs
      .readdirSync(langRoot, { withFileTypes: true })
      .filter((e) => e.isDirectory() && !e.name.startsWith("."))
      .map((e) => e.name)
      .sort();
  } catch {
    return [];
  }
}

function collectPackageI18nKeys(
  packageRoot: string,
  fileKind: ManifestFileKind
): Map<string, Map<string, string>> {
  const keyToLangValues = new Map<string, Map<string, string>>();
  const langs = listLanguageDirs(packageRoot);
  for (const lang of langs) {
    const filePath = path.join(packageRoot, "assets", "language", lang, "package", fileKind);
    try {
      const raw = fs.readFileSync(filePath, "utf8");
      const normalized = raw.charCodeAt(0) === 0xfeff ? raw.slice(1) : raw;
      const parsed: unknown = JSON.parse(normalized);
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
        continue;
      }
      for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
        if (typeof v !== "string") {
          continue;
        }
        let langMap = keyToLangValues.get(k);
        if (!langMap) {
          langMap = new Map<string, string>();
          keyToLangValues.set(k, langMap);
        }
        langMap.set(lang, v);
      }
    } catch {
      // ignore missing or malformed translation file
    }
  }
  return keyToLangValues;
}

function formatFieldMarkdown(spec: ManifestFieldSpec): string {
  const reqTag = spec.required ? "必填" : "可选";
  const defaultPart = spec.defaultValue ? `，默认 \`${spec.defaultValue}\`` : "";
  const lines: string[] = [
    `**\`${spec.name}\`** (\`${spec.type}\` · ${reqTag}${defaultPart})`,
    "",
    spec.summary,
  ];
  if (spec.detail && spec.detail !== spec.summary) {
    lines.push("", spec.detail);
  }
  if (spec.enumOptions && spec.enumOptions.length > 0) {
    lines.push("", "**可选值：**");
    for (const opt of spec.enumOptions) {
      lines.push(`- \`${JSON.stringify(opt.value)}\` — ${opt.description}`);
    }
  }
  return lines.join("\n");
}

function valueReplaceSpan(ctx: JsonCursorContext): { start: number; end: number; wrapQuotes: boolean } {
  if (ctx.inString) {
    // Replace only inner text inside quotes so surrounding `"..."` stay balanced.
    const innerStart = ctx.tokenStart + 1;
    const hasClosingQuote =
      ctx.tokenEnd > ctx.tokenStart + 1 && ctx.tokenEnd > innerStart;
    const innerEnd = hasClosingQuote ? ctx.tokenEnd - 1 : ctx.tokenEnd;
    return { start: innerStart, end: Math.max(innerStart, innerEnd), wrapQuotes: false };
  }
  return { start: ctx.tokenStart, end: ctx.tokenEnd, wrapQuotes: true };
}

/**
 * Compute completion candidates for a TUI GAME root manifest JSON document at `offset`.
 */
export function getManifestCompletions(
  fileKind: ManifestFileKind,
  text: string,
  offset: number,
  packageRoot?: string
): ManifestCompletionCandidate[] {
  const ctx = analyzeJsonCursorContext(text, offset);
  const candidates: ManifestCompletionCandidate[] = [];

  if (ctx.mode === "propertyKey") {
    // Special case: top-level of `actions.json` offers an action template snippet
    if (fileKind === "actions.json" && ctx.path.length === 0) {
      if (!ctx.inString) {
        candidates.push({
          label: '"action_id": { ... }',
          kind: "snippet",
          detail: "新建游戏动作配置模板",
          documentation: "插入一个完整的动作定义，包含 `description` 与 `keys`。",
          insertText:
            '"${1:action_id}": {\n  "description": "${2:动作说明}",\n  "keys": [["${3:space}"]]\n}',
          isSnippet: true,
          replaceStart: ctx.tokenStart,
          replaceEnd: ctx.tokenEnd,
          sortText: "0_action_template",
        });
      }
      return candidates;
    }

    const specs = resolveObjectFieldSpecs(fileKind, ctx.path, ctx.siblingStringValues);
    for (let idx = 0; idx < specs.length; idx += 1) {
      const spec = specs[idx];
      if (ctx.siblingKeys.has(spec.name)) {
        continue;
      }
      const insertText = ctx.hasColonAfterKey
        ? `"${spec.name}"`
        : `"${spec.name}": ${spec.valueSnippet}`;
      candidates.push({
        label: spec.name,
        kind: "property",
        detail: `${spec.type} (${spec.required ? "必填" : "可选"})`,
        documentation: formatFieldMarkdown(spec),
        insertText,
        isSnippet: !ctx.hasColonAfterKey,
        replaceStart: ctx.tokenStart,
        replaceEnd: ctx.tokenEnd,
        sortText: `${spec.required ? "0" : "1"}_${String(idx).padStart(2, "0")}_${spec.name}`,
      });
    }
    return candidates;
  }

  if (ctx.mode === "propertyValue") {
    const spec = resolveFieldSpecAtPath(fileKind, ctx.path);
    if (!spec) {
      return [];
    }
    const span = valueReplaceSpan(ctx);

    if (spec.valueKind === "enum" && spec.enumOptions) {
      for (let idx = 0; idx < spec.enumOptions.length; idx += 1) {
        const opt = spec.enumOptions[idx];
        const isStr = typeof opt.value === "string";
        const insertText = isStr
          ? span.wrapQuotes
            ? `"${opt.value}"`
            : String(opt.value)
          : String(opt.value);
        candidates.push({
          label: isStr ? `"${opt.value}"` : String(opt.value),
          kind: "enum",
          detail: opt.description,
          documentation: `**\`${JSON.stringify(opt.value)}\`**\n\n${opt.description}`,
          insertText,
          isSnippet: false,
          replaceStart: isStr ? span.start : ctx.tokenStart,
          replaceEnd: isStr ? span.end : ctx.tokenEnd,
          sortText: `0_${String(idx).padStart(2, "0")}_${opt.label}`,
        });
      }
      return candidates;
    }

    if (spec.valueKind === "boolean" && !ctx.inString) {
      for (const val of [true, false]) {
        candidates.push({
          label: String(val),
          kind: "keyword",
          detail: "boolean",
          documentation: `${spec.summary}`,
          insertText: String(val),
          isSnippet: false,
          replaceStart: ctx.tokenStart,
          replaceEnd: ctx.tokenEnd,
          sortText: val ? "0_true" : "1_false",
        });
      }
      return candidates;
    }

    if (spec.valueKind === "langTable" && !ctx.inString) {
      candidates.push(
        {
          label: '{ "type": "i18n", ... }',
          kind: "snippet",
          detail: "语言配置表（国际化键引用）",
          documentation: "使用 `assets/language/<lang>/package/` 下的翻译键，并提供缺失回退文本。",
          insertText: '{\n  "type": "i18n",\n  "key": "${1:key}",\n  "callback": "${2:默认文本}"\n}',
          isSnippet: true,
          replaceStart: ctx.tokenStart,
          replaceEnd: ctx.tokenEnd,
          sortText: "0_lang_i18n",
        },
        {
          label: '{ "type": "text", ... }',
          kind: "snippet",
          detail: "语言配置表（直接文本对象）",
          documentation: "直接内联展示文本对象。",
          insertText: '{\n  "type": "text",\n  "text": "${1:文本内容}"\n}',
          isSnippet: true,
          replaceStart: ctx.tokenStart,
          replaceEnd: ctx.tokenEnd,
          sortText: "1_lang_text",
        }
      );
      return candidates;
    }

    if (spec.valueKind === "entryScript" && packageRoot) {
      const scripts = listFilesRecursive(path.join(packageRoot, "scripts"), [".lua"]);
      for (let idx = 0; idx < scripts.length; idx += 1) {
        const rel = scripts[idx];
        candidates.push({
          label: rel,
          kind: "file",
          detail: `scripts/${rel}`,
          documentation: `入口脚本文件 \`scripts/${rel}\``,
          insertText: span.wrapQuotes ? `"${rel}"` : rel,
          isSnippet: false,
          replaceStart: span.start,
          replaceEnd: span.end,
          sortText: `0_${String(idx).padStart(3, "0")}_${rel}`,
        });
      }
      return candidates;
    }

    if (spec.valueKind === "assetPath" && packageRoot) {
      const assetType = ctx.siblingStringValues.get("type");
      const exts =
        assetType === "text"
          ? [".txt"]
          : assetType === "image"
            ? [".png", ".jpg", ".jpeg"]
            : [".png", ".jpg", ".jpeg", ".txt"];
      const files = listFilesRecursive(path.join(packageRoot, "assets"), exts);
      for (let idx = 0; idx < files.length; idx += 1) {
        const rel = files[idx];
        candidates.push({
          label: rel,
          kind: "file",
          detail: `assets/${rel}`,
          documentation: `资源文件 \`assets/${rel}\``,
          insertText: span.wrapQuotes ? `"${rel}"` : rel,
          isSnippet: false,
          replaceStart: span.start,
          replaceEnd: span.end,
          sortText: `0_${String(idx).padStart(3, "0")}_${rel}`,
        });
      }
      return candidates;
    }

    if (spec.valueKind === "i18nKey" && packageRoot) {
      const keyMap = collectPackageI18nKeys(packageRoot, fileKind);
      let idx = 0;
      for (const [k, langVals] of keyMap.entries()) {
        const previewLines: string[] = [];
        for (const [lang, val] of langVals.entries()) {
          previewLines.push(`- \`${lang}\`: ${val}`);
        }
        candidates.push({
          label: k,
          kind: "value",
          detail: [...langVals.values()][0] ?? "i18n key",
          documentation: `**翻译键 \`${k}\`**（\`package/${fileKind}\`）\n\n${previewLines.join("\n")}`,
          insertText: span.wrapQuotes ? `"${k}"` : k,
          isSnippet: false,
          replaceStart: span.start,
          replaceEnd: span.end,
          sortText: `0_${String(idx).padStart(3, "0")}_${k}`,
        });
        idx += 1;
      }
      return candidates;
    }
  }

  if (ctx.mode === "arrayItem") {
    const span = valueReplaceSpan(ctx);

    // `game.json` -> `language`: [ "..." ]
    if (fileKind === "game.json" && ctx.path.length === 2 && ctx.path[0] === "language") {
      const seen = new Set<string>();
      const existing = packageRoot ? listLanguageDirs(packageRoot) : [];
      let idx = 0;
      for (const lang of existing) {
        seen.add(lang);
        candidates.push({
          label: lang,
          kind: "file",
          detail: `assets/language/${lang}/`,
          documentation: `已存在的语言目录 \`assets/language/${lang}/\``,
          insertText: span.wrapQuotes ? `"${lang}"` : lang,
          isSnippet: false,
          replaceStart: span.start,
          replaceEnd: span.end,
          sortText: `0_${String(idx).padStart(2, "0")}_${lang}`,
        });
        idx += 1;
      }
      for (const hint of COMMON_LOCALE_HINTS) {
        if (seen.has(hint.code)) continue;
        candidates.push({
          label: hint.code,
          kind: "value",
          detail: hint.desc,
          documentation: `常用语言代码 \`${hint.code}\`（${hint.desc}）`,
          insertText: span.wrapQuotes ? `"${hint.code}"` : hint.code,
          isSnippet: false,
          replaceStart: span.start,
          replaceEnd: span.end,
          sortText: `1_${String(idx).padStart(2, "0")}_${hint.code}`,
        });
        idx += 1;
      }
      return candidates;
    }

    // `actions.json` -> `<actionId>.keys[i][j]`
    if (
      fileKind === "actions.json" &&
      ctx.path.length === 4 &&
      ctx.path[1] === "keys" &&
      typeof ctx.path[2] === "number" &&
      typeof ctx.path[3] === "number"
    ) {
      for (let idx = 0; idx < PHYSICAL_KEY_CODES.length; idx += 1) {
        const info = PHYSICAL_KEY_CODES[idx];
        candidates.push({
          label: info.code,
          kind: "enum",
          detail: `${info.group} — ${info.description}`,
          documentation: `**物理键码 \`${info.code}\`**（${info.group}）\n\n${info.description}`,
          insertText: span.wrapQuotes ? `"${info.code}"` : info.code,
          isSnippet: false,
          replaceStart: span.start,
          replaceEnd: span.end,
          sortText: `0_${String(idx).padStart(3, "0")}_${info.code}`,
        });
      }
      return candidates;
    }
  }

  return candidates;
}

function findNodeHover(
  fileKind: ManifestFileKind,
  node: JsonNode,
  offset: number,
  currentPath: readonly (string | number)[]
): ManifestHoverResult | undefined {
  if (offset < node.start || offset > node.end) {
    return undefined;
  }

  if (node.kind === "object") {
    for (const prop of node.properties) {
      const nextPath = [...currentPath, prop.key];
      if (offset >= prop.keySpan.start && offset <= prop.keySpan.end) {
        const spec = resolveFieldSpecAtPath(fileKind, nextPath);
        if (spec) {
          return {
            markdown: formatFieldMarkdown(spec),
            start: prop.keySpan.start,
            end: prop.keySpan.end,
          };
        }
        if (fileKind === "actions.json" && currentPath.length === 0) {
          return {
            markdown: `**动作 ID \`${prop.key}\`**\n\n在 Lua 中可通过 \`event.type == "action"\` 且 \`event.data.action == "${prop.key}"\` 响应此动作。`,
            start: prop.keySpan.start,
            end: prop.keySpan.end,
          };
        }
        return undefined;
      }
      if (offset >= prop.value.start && offset <= prop.value.end) {
        return findNodeHover(fileKind, prop.value, offset, nextPath);
      }
    }
    return undefined;
  }

  if (node.kind === "array") {
    for (let idx = 0; idx < node.elements.length; idx += 1) {
      const elem = node.elements[idx];
      if (offset >= elem.start && offset <= elem.end) {
        return findNodeHover(fileKind, elem, offset, [...currentPath, idx]);
      }
    }
    return undefined;
  }

  // Leaf scalar value hover (enum values & physical key codes)
  if (
    fileKind === "actions.json" &&
    currentPath.length === 4 &&
    currentPath[1] === "keys" &&
    node.kind === "string"
  ) {
    const keyInfo = getPhysicalKeyCodeInfo(node.value);
    if (keyInfo) {
      return {
        markdown: `**物理键码 \`${keyInfo.code}\`**（${keyInfo.group}）\n\n${keyInfo.description}`,
        start: node.start,
        end: node.end,
      };
    }
  }

  const spec = resolveFieldSpecAtPath(fileKind, currentPath);
  if (spec?.enumOptions) {
    const val =
      node.kind === "string"
        ? node.value
        : node.kind === "number"
          ? node.value
          : node.kind === "boolean"
            ? node.value
            : undefined;
    const matched = spec.enumOptions.find((opt) => opt.value === val);
    if (matched) {
      return {
        markdown: `**\`${spec.name} = ${JSON.stringify(matched.value)}\`**\n\n${matched.description}`,
        start: node.start,
        end: node.end,
      };
    }
  }

  return undefined;
}

/**
 * Resolve hover documentation at `offset` in a TUI GAME root manifest JSON file.
 */
export function resolveManifestHover(
  fileKind: ManifestFileKind,
  text: string,
  offset: number
): ManifestHoverResult | undefined {
  const parsed = parseJsonAst(text);
  if (!parsed.root) {
    return undefined;
  }
  return findNodeHover(fileKind, parsed.root, offset, []);
}

/**
 * Extract all declared action IDs and their description text from an `actions.json` file.
 * Used by Lua `event.data.action` completion when `event.type == "action"`.
 */
export interface ActionSummary {
  readonly id: string;
  readonly description: string;
  readonly keysPreview: string;
}

export function extractActionSummaries(text: string): ActionSummary[] {
  const parsed = parseJsonAst(text);
  if (!parsed.root || parsed.root.kind !== "object") {
    return [];
  }
  const results: ActionSummary[] = [];
  for (const prop of parsed.root.properties) {
    if (prop.value.kind !== "object") {
      continue;
    }
    const subMap = new Map<string, JsonProperty>(prop.value.properties.map((p) => [p.key, p]));
    let description = "";
    const descNode = subMap.get("description")?.value;
    if (descNode?.kind === "string") {
      description = descNode.value;
    } else if (descNode?.kind === "object") {
      const dm = new Map<string, JsonProperty>(descNode.properties.map((p) => [p.key, p]));
      const t = dm.get("text")?.value;
      const cb = dm.get("callback")?.value;
      const k = dm.get("key")?.value;
      if (t?.kind === "string") description = t.value;
      else if (cb?.kind === "string") description = cb.value;
      else if (k?.kind === "string") description = `i18n:${k.value}`;
    }

    const bindings: string[] = [];
    const keysNode = subMap.get("keys")?.value;
    if (keysNode?.kind === "array") {
      for (const b of keysNode.elements) {
        if (b.kind === "array") {
          const combo = b.elements
            .filter((e): e is Extract<JsonNode, { kind: "string" }> => e.kind === "string")
            .map((e) => e.value);
          if (combo.length > 0) {
            bindings.push(combo.join("+"));
          }
        }
      }
    }

    results.push({
      id: prop.key,
      description,
      keysPreview: bindings.join(" / "),
    });
  }
  return results;
}
