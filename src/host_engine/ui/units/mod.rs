//! Host units sharing the AppShell lifecycle and drawing access.

mod boot_loading;
mod confirm;
mod copy_mode;
// TODO(remove-debug-route-picker): Remove temporary F9 debug route picker module.
mod debug_route_picker;
mod display_settings;
mod exit_warning;
mod export_settings;
mod game_list;
mod game_warning;
mod home;
pub(crate) mod home_logo;
mod key_bindings;
mod language_select;
mod loading_overlay;
mod mods;
mod page;
mod popup;
mod screensaver;
mod screensaver_list;
mod security_settings;
mod settings;
mod storage_management;
mod system_hotkeys;
mod terminal_check;
mod toolbar_custom;
mod top_bar;
mod window_size_warning;

pub(crate) use boot_loading::BootLoadingUnit;
pub(crate) use confirm::ConfirmUnit;
pub(crate) use copy_mode::CopyModeUnit;
// TODO(remove-debug-route-picker): Remove temporary F9 debug route picker exports.
pub(crate) use debug_route_picker::{DebugPickerState, DebugRoutePickerUnit, DebugScreenTarget};
pub(crate) use display_settings::DisplaySettingsUnit;
pub(crate) use exit_warning::ExitWarningUnit;
pub(crate) use export_settings::ExportSettingsUnit;
pub(crate) use game_list::GameListUnit;
pub(crate) use game_warning::GameWarningUnit;
pub(crate) use home::HomeUnit;
pub(crate) use key_bindings::KeyBindingsUnit;
pub(crate) use language_select::LanguageSelectUnit;
pub(crate) use loading_overlay::LoadingOverlayUnit;
pub(crate) use mods::ModsUnit;
pub(crate) use page::host_key_rich_params;
pub(crate) use popup::PopupUnit;
pub(crate) use screensaver::ScreensaverUnit;
pub(crate) use screensaver_list::ScreensaverListUnit;
pub(crate) use security_settings::SecuritySettingsUnit;
pub(crate) use settings::SettingsUnit;
pub(crate) use storage_management::StorageManagementUnit;
pub(crate) use system_hotkeys::SystemHotkeyUnit;
pub(crate) use terminal_check::TerminalCheckUnit;
pub(crate) use toolbar_custom::ToolbarCustomUnit;
pub(crate) use top_bar::TopBarUnit;
pub(crate) use window_size_warning::WindowSizeWarningUnit;
