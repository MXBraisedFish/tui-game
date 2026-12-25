//! Classify runtime namespaces for both the asset compiler and deployed language loader.

use NamespaceKind::{PlainText, UiRich};

/// The interpretation of translation values in a runtime namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NamespaceKind {
  /// UI text interpreted by the rich text renderer.
  UiRich,
  /// Log labels and templates written without markup processing.
  PlainText,
}

pub(crate) const RUNTIME_NAMESPACES: &[(&str, NamespaceKind)] = &[
  ("boot_loading", UiRich),
  ("home", UiRich),
  ("host_key", UiRich),
  ("settings", UiRich),
  ("key_bindings", UiRich),
  ("key_bindings_global", UiRich),
  ("key_bindings_game", UiRich),
  ("display_settings", UiRich),
  ("terminal", UiRich),
  ("language", UiRich),
  ("mods", UiRich),
  ("window_size", UiRich),
  ("language_warning", UiRich),
  ("language_loading", UiRich),
  ("export_loading", UiRich),
  ("copy_mode", UiRich),
  ("storage_management", UiRich),
  ("storage_management_view", UiRich),
  ("storage_management_clear", UiRich),
  ("storage_management_export", UiRich),
  ("clear_warning", UiRich),
  ("cover_continue", UiRich),
  ("log", PlainText),
  ("log_info", PlainText),
  ("export_settings", UiRich),
  ("security_settings", UiRich),
  ("game_pack", UiRich),
  ("game_list", UiRich),
  ("screensaver_list", UiRich),
  ("screensaver_pack", UiRich),
  ("toolbar", UiRich),
  ("toolbar_custom", UiRich),
  ("exit_warning", UiRich),
  ("game_warning", UiRich),
];
