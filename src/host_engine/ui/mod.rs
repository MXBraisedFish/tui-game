//! Ui page state, user commands, and terminal-cell presentation.

mod boot_loading;
mod exit;
mod home;
mod overlay;
mod terminal_check;

pub use boot_loading::{BootLoadingUi, BootProgress, BootStage};
pub use exit::{ExitWarningCommand, ExitWarningMode, ExitWarningUi};
pub(crate) use home::GameListRenderContext;
pub(crate) use home::PackageListRenderContext;
pub use home::{
  AboutUi, DisplaySettingsCommand, DisplaySettingsUi, GameKeyBindingsCommand, GameKeyBindingsUi,
  GameListCommand, GameListUi, GamePackageCommand, GamePackageUi, GlobalKeyBindingsCommand,
  GlobalKeyBindingsUi, HomeUi, HomeUiCommand, KeyBindingsCommand, KeyBindingsUi,
  LanguageSelectCommand, LanguageSelectUi, ModsCommand, ModsUi, ScreensaverListCommand,
  ScreensaverListUi, ScreensaverPackageCommand, ScreensaverPackageUi, SecuritySettingsCommand,
  SecuritySettingsUi, SettingsUi, SettingsUiCommand, StorageManagementClearCommand,
  StorageManagementClearUi, StorageManagementCommand, StorageManagementExportCommand,
  StorageManagementExportUi, StorageManagementUi, StorageManagementViewCommand,
  StorageManagementViewUi, ToolbarCustomCommand, ToolbarCustomUi,
};
pub use overlay::{
  ClearWarningCommand, ClearWarningTarget, ClearWarningUi, CopyModeCommand, CopyModeUi,
  CoverContinueCommand, CoverContinueUi, ExportFormat, ExportLoadingUi, ExportSettingsCommand,
  ExportSettingsUi, ExportType, GameWarningCommand, GameWarningUi, LanguageLoadingUi,
  ScreensaverOverlayUi, WindowSizeWarningCommand, WindowSizeWarningUi,
};
pub(crate) use terminal_check::TerminalCheckLayout;
pub use terminal_check::{TerminalCheckCommand, TerminalCheckUi};
