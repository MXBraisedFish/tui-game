/**
 * Canonical physical key code strings defined in `dev_docs/zh_cn/format/KEY.md`.
 *
 * Matching is ASCII case-insensitive. Modifier aliases (`ctrl`, `shift`, `alt`, `meta`)
 * and platform extended codes (`key(<digits>)`) are also accepted per specification.
 */
const VALID_KEY_CODES = new Set<string>([
  // Control & navigation
  "esc",
  "enter",
  "tab",
  "backspace",
  "space",
  "up",
  "down",
  "left",
  "right",
  "home",
  "end",
  "pageup",
  "pagedown",
  "ins",
  "del",

  // Function keys F1-F12
  "f1",
  "f2",
  "f3",
  "f4",
  "f5",
  "f6",
  "f7",
  "f8",
  "f9",
  "f10",
  "f11",
  "f12",

  // Digits 0-9
  "0",
  "1",
  "2",
  "3",
  "4",
  "5",
  "6",
  "7",
  "8",
  "9",

  // Letters a-z
  "a",
  "b",
  "c",
  "d",
  "e",
  "f",
  "g",
  "h",
  "i",
  "j",
  "k",
  "l",
  "m",
  "n",
  "o",
  "p",
  "q",
  "r",
  "s",
  "t",
  "u",
  "v",
  "w",
  "x",
  "y",
  "z",

  // Modifiers (canonical + accepted aliases)
  "left_ctrl",
  "right_ctrl",
  "left_shift",
  "right_shift",
  "left_alt",
  "right_alt",
  "left_meta",
  "right_meta",
  "ctrl",
  "shift",
  "alt",
  "meta",

  // Lock & system keys
  "capslock",
  "numlock",
  "scrolllock",
  "printscreen",
  "pause",

  // Punctuation
  "`",
  "-",
  "=",
  "[",
  "]",
  "\\",
  ";",
  "'",
  ",",
  ".",
  "/",

  // Numpad
  "k0",
  "k1",
  "k2",
  "k3",
  "k4",
  "k5",
  "k6",
  "k7",
  "k8",
  "k9",
  "k+",
  "k-",
  "k*",
  "k/",
  "kenter",
  "kdel",
]);

/** Return true if `code` is a valid physical key code string per `format/KEY.md`. */
export function isValidPhysicalKeyCode(code: string): boolean {
  if (code.length === 0) {
    return false;
  }
  const lowered = code.toLowerCase();
  if (VALID_KEY_CODES.has(lowered)) {
    return true;
  }
  return /^key\(\d+\)$/.test(lowered);
}
