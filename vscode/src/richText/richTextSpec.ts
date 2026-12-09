/**
 * Rich-text syntax constants and color parser matching `format/RICH_TEXT.md`
 * and `crates/core/style/src/color.rs` + `crates/service/rich_text/src/parser.rs`.
 */

export interface TerminalColorSpec {
  name: string;
  label: string;
  previewHex: string;
}

/** All 21 terminal color names accepted by `parse_text_color` (case-sensitive). */
export const TERMINAL_COLORS: readonly TerminalColorSpec[] = [
  { name: "black", label: "黑色", previewHex: "#2e3436" },
  { name: "red", label: "红色", previewHex: "#cc0000" },
  { name: "green", label: "绿色", previewHex: "#4e9a06" },
  { name: "yellow", label: "黄色", previewHex: "#c4a000" },
  { name: "blue", label: "蓝色", previewHex: "#3465a4" },
  { name: "magenta", label: "品红色", previewHex: "#75507b" },
  { name: "cyan", label: "青色", previewHex: "#06989a" },
  { name: "bright_black", label: "暗灰色（亮黑）", previewHex: "#555753" },
  { name: "gray", label: "暗灰色（bright_black 别名）", previewHex: "#555753" },
  { name: "grey", label: "暗灰色（bright_black 别名）", previewHex: "#555753" },
  { name: "dark_white", label: "浅灰色（暗白）", previewHex: "#d3d7cf" },
  { name: "bright_gray", label: "浅灰色（dark_white 别名）", previewHex: "#d3d7cf" },
  { name: "bright_grey", label: "浅灰色（dark_white 别名）", previewHex: "#d3d7cf" },
  { name: "bright_red", label: "亮红色", previewHex: "#ef2929" },
  { name: "bright_green", label: "亮绿色", previewHex: "#8ae234" },
  { name: "bright_yellow", label: "亮黄色", previewHex: "#fce94f" },
  { name: "bright_blue", label: "亮蓝色", previewHex: "#729fcf" },
  { name: "bright_magenta", label: "亮品红色", previewHex: "#ad7fa8" },
  { name: "bright_cyan", label: "亮青色", previewHex: "#34e2e2" },
  { name: "white", label: "白色（亮白）", previewHex: "#eeeeec" },
  { name: "bright_white", label: "白色（亮白）", previewHex: "#eeeeec" },
];

const TERMINAL_COLOR_MAP = new Map<string, TerminalColorSpec>(
  TERMINAL_COLORS.map((c) => [c.name, c])
);

export interface ParsedRichColor {
  valid: boolean;
  previewHex?: string;
  isReverse?: boolean;
}

/**
 * Validate a `<fg:...>` / `<bg:...>` color expression (case-sensitive).
 */
export function parseRichTextColor(raw: string): ParsedRichColor {
  const value = raw.trim();
  if (value === "reverse") {
    return { valid: true, isReverse: true };
  }

  const named = TERMINAL_COLOR_MAP.get(value);
  if (named) {
    return { valid: true, previewHex: named.previewHex };
  }

  // Exact 6-digit `#RRGGBB`
  if (/^#[0-9a-fA-F]{6}$/.test(value)) {
    return { valid: true, previewHex: value.toLowerCase() };
  }

  // `rgb(r, g, b)` where each channel is 0..255
  const rgbMatch = /^rgb\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*\)$/.exec(value);
  if (rgbMatch) {
    const r = Number(rgbMatch[1]);
    const g = Number(rgbMatch[2]);
    const b = Number(rgbMatch[3]);
    if (r >= 0 && r <= 255 && g >= 0 && g <= 255 && b >= 0 && b <= 255) {
      const hex = `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}`;
      return { valid: true, previewHex: hex };
    }
  }

  return { valid: false };
}

export type StyleFlagName =
  | "bold"
  | "italic"
  | "underline"
  | "strike"
  | "blink"
  | "reverse"
  | "hidden"
  | "dim";

export interface StyleTagSpec {
  tag: string;
  shortTag?: string;
  flag: StyleFlagName;
  label: string;
}

export const STYLE_TAGS: readonly StyleTagSpec[] = [
  { tag: "bold", shortTag: "b", flag: "bold", label: "粗体" },
  { tag: "italic", shortTag: "i", flag: "italic", label: "斜体" },
  { tag: "underline", shortTag: "u", flag: "underline", label: "下划线" },
  { tag: "strike", shortTag: "s", flag: "strike", label: "删除线" },
  { tag: "blink", shortTag: "l", flag: "blink", label: "闪烁" },
  { tag: "reverse", shortTag: "r", flag: "reverse", label: "反色" },
  { tag: "hidden", shortTag: "h", flag: "hidden", label: "隐藏" },
  { tag: "dim", shortTag: "d", flag: "dim", label: "暗淡" },
];

const STYLE_NAME_TO_FLAG = new Map<string, StyleFlagName>();
for (const spec of STYLE_TAGS) {
  STYLE_NAME_TO_FLAG.set(spec.tag, spec.flag);
  if (spec.shortTag) {
    STYLE_NAME_TO_FLAG.set(spec.shortTag, spec.flag);
  }
}

export function resolveStyleFlag(tagName: string): StyleFlagName | undefined {
  return STYLE_NAME_TO_FLAG.get(tagName);
}

export const PLACEHOLDER_KINDS = [
  { kind: "value", label: "替换为 rich_params 中传递的动态值" },
  { kind: "key", label: "替换为玩家当前配置的动作按键" },
  { kind: "key_default", label: "替换为游戏默认配置的动作按键" },
] as const;

export const VALID_PLACEHOLDER_KIND_SET = new Set<string>(
  PLACEHOLDER_KINDS.map((item) => item.kind)
);
