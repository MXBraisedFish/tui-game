//! Cell templates and layout dimensions for the home logo.

pub(super) const LOGO_LINES: &[&str] = &[
  "████████╗██╗   ██╗██╗     ██████╗  █████╗ ███╗   ███╗███████╗",
  "╚══██╔══╝██║   ██║██║    ██╔════╝ ██╔══██╗████╗ ████║██╔════╝",
  "   ██║   ██║   ██║██║    ██║  ███╗███████║██╔████╔██║█████╗  ",
  "   ██║   ██║   ██║██║    ██║   ██║██╔══██║██║╚██╔╝██║██╔══╝  ",
  "   ██║   ╚██████╔╝██║    ╚██████╔╝██║  ██║██║ ╚═╝ ██║███████╗",
  "   ╚═╝    ╚═════╝ ╚═╝     ╚═════╝ ╚═╝  ╚═╝╚═╝     ╚═╝╚══════╝",
];

pub(super) const DYNAMIC_TEMPLATE: [&str; 5] = [
  "   ████████  ██    ██  ██     ██████    █████   ███    ███  ███████   ",
  "      ██     ██    ██  ██    ██        ██   ██  ████  ████  ██        ",
  "      ██     ██    ██  ██    ██   ███  ███████  ██ ████ ██  █████     ",
  "      ██     ██    ██  ██    ██    ██  ██   ██  ██  ██  ██  ██        ",
  "      ██      ██████   ██     ██████   ██   ██  ██      ██  ███████   ",
];

/// The padded template used by this module.
pub(super) const PADDED_TEMPLATE: [&str; 7] = [
  "                                                                      ",
  DYNAMIC_TEMPLATE[0],
  DYNAMIC_TEMPLATE[1],
  DYNAMIC_TEMPLATE[2],
  DYNAMIC_TEMPLATE[3],
  DYNAMIC_TEMPLATE[4],
  "                                                                      ",
];

/// The select template used by this module.
pub(super) const SELECT_TEMPLATE: [&str; 7] = [
  "▟                                                                    ▙",
  DYNAMIC_TEMPLATE[0],
  DYNAMIC_TEMPLATE[1],
  DYNAMIC_TEMPLATE[2],
  DYNAMIC_TEMPLATE[3],
  DYNAMIC_TEMPLATE[4],
  "▜                                                                    ▛",
];

/// The glitch template used by this module.
pub(super) const GLITCH_TEMPLATE: [&str; 5] = [
  "  ██████████ ████  ████ ████     ████████   ███████  █████  █████ █████████  ",
  "     ████    ████  ████ ████    ████       ████ ████ ████████████ ████       ",
  "     ████    ████  ████ ████    ████ █████ █████████ ████████████ ███████    ",
  "     ████    ████  ████ ████    ████  ████ ████ ████ ████████████ ████       ",
  "     ████     ████████  ████     ████████  ████ ████ ████    ████ █████████  ",
];
