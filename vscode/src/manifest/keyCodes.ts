/**
 * Canonical physical key code strings defined in `dev_docs/zh_cn/format/KEY.md`.
 *
 * Matching is ASCII case-insensitive. Modifier aliases (`ctrl`, `shift`, `alt`, `meta`)
 * and platform extended codes (`key(<digits>)`) are also accepted per specification.
 */

export interface PhysicalKeyCodeInfo {
  readonly code: string;
  readonly group: string;
  readonly description: string;
}

export const PHYSICAL_KEY_CODES: readonly PhysicalKeyCodeInfo[] = [
  // Control & navigation
  { code: "esc", group: "控制与导航键", description: "Escape 退出键" },
  { code: "enter", group: "控制与导航键", description: "主键盘回车键" },
  { code: "tab", group: "控制与导航键", description: "Tab 制表键" },
  { code: "backspace", group: "控制与导航键", description: "退格键" },
  { code: "space", group: "控制与导航键", description: "空格键" },
  { code: "up", group: "控制与导航键", description: "方向键 ↑" },
  { code: "down", group: "控制与导航键", description: "方向键 ↓" },
  { code: "left", group: "控制与导航键", description: "方向键 ←" },
  { code: "right", group: "控制与导航键", description: "方向键 →" },
  { code: "home", group: "控制与导航键", description: "Home 键" },
  { code: "end", group: "控制与导航键", description: "End 键" },
  { code: "pageup", group: "控制与导航键", description: "PageUp 上翻页键" },
  { code: "pagedown", group: "控制与导航键", description: "PageDown 下翻页键" },
  { code: "ins", group: "控制与导航键", description: "Insert 插入键" },
  { code: "del", group: "控制与导航键", description: "Delete 删除键" },

  // Function keys F1-F12
  ...Array.from({ length: 12 }, (_, idx) => ({
    code: `f${idx + 1}`,
    group: "功能键",
    description: `功能键 F${idx + 1}`,
  })),

  // Digits 0-9
  ...Array.from({ length: 10 }, (_, idx) => ({
    code: String(idx),
    group: "主键盘数字键",
    description: `主键盘数字键 ${idx}`,
  })),

  // Letters a-z
  ...Array.from({ length: 26 }, (_, idx) => {
    const lower = String.fromCharCode(97 + idx);
    return {
      code: lower,
      group: "主键盘字母键",
      description: `字母键 ${lower.toUpperCase()}`,
    };
  }),

  // Modifiers (canonical + accepted aliases)
  { code: "left_ctrl", group: "修饰键", description: "左 Ctrl 键" },
  { code: "right_ctrl", group: "修饰键", description: "右 Ctrl 键" },
  { code: "left_shift", group: "修饰键", description: "左 Shift 键" },
  { code: "right_shift", group: "修饰键", description: "右 Shift 键" },
  { code: "left_alt", group: "修饰键", description: "左 Alt 键" },
  { code: "right_alt", group: "修饰键", description: "右 Alt 键" },
  { code: "left_meta", group: "修饰键", description: "左 Meta（Win / Command）键" },
  { code: "right_meta", group: "修饰键", description: "右 Meta（Win / Command）键" },
  { code: "ctrl", group: "修饰键别名", description: "任意 Ctrl 键（修饰键别名）" },
  { code: "shift", group: "修饰键别名", description: "任意 Shift 键（修饰键别名）" },
  { code: "alt", group: "修饰键别名", description: "任意 Alt 键（修饰键别名）" },
  { code: "meta", group: "修饰键别名", description: "任意 Meta 键（修饰键别名）" },

  // Lock & system keys
  { code: "capslock", group: "锁定与系统键", description: "CapsLock 大写锁定键" },
  { code: "numlock", group: "锁定与系统键", description: "NumLock 小键盘锁定键" },
  { code: "scrolllock", group: "锁定与系统键", description: "ScrollLock 滚动锁定键" },
  { code: "printscreen", group: "锁定与系统键", description: "PrintScreen 截屏键" },
  { code: "pause", group: "锁定与系统键", description: "Pause / Break 暂停键" },

  // Punctuation
  { code: "`", group: "标点符号键", description: "反引号 / 波浪键（` ~）" },
  { code: "-", group: "标点符号键", description: "减号 / 下划线键（- _）" },
  { code: "=", group: "标点符号键", description: "等号 / 加号键（= +）" },
  { code: "[", group: "标点符号键", description: "左方括号键（[ {）" },
  { code: "]", group: "标点符号键", description: "右方括号键（] }）" },
  { code: "\\", group: "标点符号键", description: "反斜杠键（\\ |）" },
  { code: ";", group: "标点符号键", description: "分号键（; :）" },
  { code: "'", group: "标点符号键", description: "单引号键（' \"）" },
  { code: ",", group: "标点符号键", description: "逗号键（, <）" },
  { code: ".", group: "标点符号键", description: "句号键（. >）" },
  { code: "/", group: "标点符号键", description: "斜杠键（/ ?）" },

  // Numpad
  ...Array.from({ length: 10 }, (_, idx) => ({
    code: `k${idx}`,
    group: "小键盘",
    description: `小键盘数字键 ${idx}`,
  })),
  { code: "k+", group: "小键盘", description: "小键盘加号键（+）" },
  { code: "k-", group: "小键盘", description: "小键盘减号键（-）" },
  { code: "k*", group: "小键盘", description: "小键盘乘号键（*）" },
  { code: "k/", group: "小键盘", description: "小键盘除号键（/）" },
  { code: "kenter", group: "小键盘", description: "小键盘回车键" },
  { code: "kdel", group: "小键盘", description: "小键盘删除 / 小数点键" },
];

const VALID_KEY_CODE_MAP = new Map<string, PhysicalKeyCodeInfo>(
  PHYSICAL_KEY_CODES.map((entry) => [entry.code, entry])
);

/** Look up documentation metadata for a physical key code (case-insensitive). */
export function getPhysicalKeyCodeInfo(code: string): PhysicalKeyCodeInfo | undefined {
  if (code.length === 0) {
    return undefined;
  }
  const lowered = code.toLowerCase();
  const known = VALID_KEY_CODE_MAP.get(lowered);
  if (known) {
    return known;
  }
  if (/^key\(\d+\)$/.test(lowered)) {
    return {
      code: lowered,
      group: "平台扩展键码",
      description: `平台原生扫描键码 \`${lowered}\``,
    };
  }
  return undefined;
}

/** Return true if `code` is a valid physical key code string per `format/KEY.md`. */
export function isValidPhysicalKeyCode(code: string): boolean {
  return getPhysicalKeyCodeInfo(code) !== undefined;
}
