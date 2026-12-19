//! Game package manager page state, user commands, and terminal-cell presentation.

use std::time::Duration;

#[cfg(test)]
use super::PackageManagerLayout;
use super::{
  PackageListRenderContext, PackageManagerCommand, PackageManagerCore, PackageManagerKind,
};
#[cfg(test)]
use crate::host_engine::services::I18nService;
use crate::host_engine::services::{
  ActionMapEntry, HitAreaService, LayoutService, PackageId, RuntimeObjectPool,
  RuntimeObjectPoolOwner, ScrollBoxService, TextInputService, UiEvent, UiObjectPool,
  UiObjectPoolOwner,
};

/// An application request produced by game package interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GamePackageCommand {
  /// A request to back.
  Back,
  /// A request to focus search.
  FocusSearch,
  /// A request to blur search.
  BlurSearch,
  /// A request to focus jump.
  FocusJump,
  /// A request to blur jump.
  BlurJump,
  /// The scroll info up setting for game package command.
  ScrollInfoUp,
  /// The scroll info down setting for game package command.
  ScrollInfoDown,
  /// The submit jump setting for game package command.
  SubmitJump(String),
  /// A request to toggle enabled for the selected game package.
  ToggleEnabled {
    /// The selected package identifier.
    package_id: PackageId,
    /// The target enabled state.
    enabled: bool,
  },
  /// A request to toggle debug mode for the selected game package.
  ToggleDebug {
    /// The selected package identifier.
    package_id: PackageId,
    /// The target debug state.
    debug: bool,
  },
}

impl From<PackageManagerCommand> for GamePackageCommand {
  fn from(command: PackageManagerCommand) -> Self {
    match command {
      PackageManagerCommand::Back => Self::Back,
      PackageManagerCommand::FocusSearch => Self::FocusSearch,
      PackageManagerCommand::BlurSearch => Self::BlurSearch,
      PackageManagerCommand::FocusJump => Self::FocusJump,
      PackageManagerCommand::BlurJump => Self::BlurJump,
      PackageManagerCommand::ScrollInfoUp => Self::ScrollInfoUp,
      PackageManagerCommand::ScrollInfoDown => Self::ScrollInfoDown,
      PackageManagerCommand::SubmitJump(value) => Self::SubmitJump(value),
      PackageManagerCommand::ToggleEnabled {
        package_id,
        enabled,
      } => Self::ToggleEnabled {
        package_id,
        enabled,
      },
      PackageManagerCommand::ToggleDebug { package_id, debug } => {
        Self::ToggleDebug { package_id, debug }
      }
    }
  }
}

/// Resolved geometry and positions used to display game package.
#[cfg(test)]
pub(crate) type GamePackageLayout = PackageManagerLayout;

/// The state and owned widgets of the game package view.
pub struct GamePackageUi {
  pub(super) core: PackageManagerCore,
}

impl UiObjectPoolOwner for GamePackageUi {
  fn objects(&self) -> &UiObjectPool {
    self.core.objects()
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    self.core.objects_mut()
  }
}

impl RuntimeObjectPoolOwner for GamePackageUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    self.core.runtime_objects()
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    self.core.runtime_objects_mut()
  }
}

impl GamePackageUi {
  /// Create the game view and allocate its owned UI objects.
  ///
  /// # Arguments
  ///
  /// * `hit_area` - The hit area.
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  ///
  /// # Panics
  ///
  /// Panic if an internal invariant is violated: `failed to create game info scroll box`.
  pub fn init(
    hit_area: &HitAreaService,
    text_input: &TextInputService,
    scroll_box: &ScrollBoxService,
  ) -> Self {
    Self {
      core: PackageManagerCore::init(PackageManagerKind::Game, hit_area, text_input, scroll_box),
    }
  }

  /// Return the shortcuts currently enabled by the game view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    PackageManagerCore::action_map(PackageManagerKind::Game)
  }

  /// Interpret a game UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<GamePackageCommand> {
    self.core.handle_event(event).map(Into::into)
  }

  /// Focus the list's search input and switch interaction to text editing.
  pub fn focus_search(&mut self, text_input: &mut TextInputService) {
    self.core.focus_search(text_input);
  }

  /// Release search-input focus and return interaction to list navigation.
  pub fn blur_search(&mut self, text_input: &mut TextInputService) {
    self.core.blur_search(text_input);
  }

  /// Focus the page-number input for a direct list jump.
  pub fn focus_jump(&mut self, text_input: &mut TextInputService) {
    self.core.focus_jump(text_input);
  }

  /// Release page-number input focus.
  pub fn blur_jump(&mut self, text_input: &mut TextInputService) {
    self.core.blur_jump(text_input);
  }

  /// Validate the entered page number and move the list to that page.
  pub fn submit_jump(&mut self, text_input: &mut TextInputService, value: String) {
    self.core.submit_jump(text_input, value);
  }

  /// Reflect a persisted enabled state update on the matching package entry.
  pub fn apply_entry_enabled(&mut self, package_id: &PackageId, enabled: bool) {
    self.core.apply_entry_enabled(package_id, enabled);
  }

  /// Reflect a persisted debug state update on the matching package entry.
  pub fn apply_entry_debug(&mut self, package_id: &PackageId, debug: bool) {
    self.core.apply_entry_debug(package_id, debug);
  }

  /// Scroll the selected entry's detail viewport by the requested row delta.
  ///
  /// # Arguments
  ///
  /// * `scroll_box` - The scroll box.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `lines` - The lines.
  pub fn scroll_info(&mut self, scroll_box: &ScrollBoxService, layout: &LayoutService, lines: i32) {
    self.core.scroll_info(scroll_box, layout, lines);
  }

  /// Advance the game view's transient state for this host frame.
  pub fn update(&mut self, dt: Duration) -> Option<GamePackageCommand> {
    let _ = dt;
    None
  }

  /// Draw the game view and register interaction regions in its assigned surfaces.
  pub fn render(&mut self, context: &mut PackageListRenderContext<'_>) -> Option<(u16, u16)> {
    self.core.render(context)
  }

  /// Resolve the game view's terminal-cell layout from its available dimensions.
  ///
  /// # Arguments
  ///
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `text_input` - The text input.
  #[cfg(test)]
  pub fn compute_positions(
    &self,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> GamePackageLayout {
    self.core.compute_positions(layout, i18n, text_input)
  }
}
