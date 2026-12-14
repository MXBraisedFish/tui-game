//! Overlay priority, transition tracking, and terminal-size warning state.

/// Overlay entries and transitions ordered by fixed category priority and display recency.
///
/// # Fields
///
/// * `stack` - The ordered stack retained by this owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayStackState {
  /// The ordered stack retained by this owner.
  pub stack: Vec<OverlayState>,
  transitions: Vec<OverlayStackTransition>,
}

/// A change in coverage of the main page or the screensaver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayStackTransition {
  /// The first overlay has appeared above the active page.
  Started,
  /// The last overlay has been removed, uncovering the active page.
  Stopped,
  /// A higher layer covered a screensaver.
  ScreensaverCovered,
  /// A higher layer yielded control to the screensaver.
  ScreensaverUncovered,
}

/// The retained state of overlay.
///
/// # Fields
///
/// * `kind` - The overlay kind carried by this overlay state.
/// * `logic` - Retained overlay interaction state.
/// * `render` - The overlay rendering snapshot, including physical terminal requirements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayState {
  /// The overlay kind carried by this overlay state.
  pub kind: OverlayKind,
  /// Retained overlay interaction state.
  pub logic: OverlayLogicState,
  /// The overlay rendering snapshot, including physical terminal requirements.
  pub render: OverlayRenderState,
}

/// The overlay category used to resolve priority and input ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
  /// The confirmation shown before continuing a covered game.
  CoverContinue,
  /// The confirmation shown before clearing stored data.
  ClearWarning,
  /// The progress display for an active archive export.
  ExportLoading,
  /// The settings shown before submitting an archive export.
  ExportSettings,
  /// The warning shown before entering a game.
  GameWarning,
  /// The progress display while language and package resources reload.
  LanguageLoading,
  /// The capture selection displayed above every other overlay.
  ScreenshotCapture,
  /// The screensaver displayed above ordinary overlays and below size/capture warnings.
  Screensaver,
  /// The physical terminal-size warning displayed below screenshot capture.
  WindowSizeWarning,
}

/// The retained interaction state of a particular host overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayLogicState;

/// The overlay rendering snapshot selected for the current frame.
///
/// # Fields
///
/// * `required_width` - The required physical terminal width in columns including host
///   reservations.
/// * `required_height` - The required physical terminal height in rows including host
///   reservations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayRenderState {
  /// The required physical terminal width in columns including host reservations.
  pub required_width: u64,
  /// The required physical terminal height in rows including host reservations.
  pub required_height: u64,
}

impl OverlayStackState {
  /// Create an overlay stack state with its initial state.
  pub fn new() -> Self {
    Self {
      stack: Vec::new(),
      transitions: Vec::new(),
    }
  }

  /// Return the highest-priority overlay, preferring the last shown entry for equal priorities.
  pub fn top(&self) -> Option<&OverlayState> {
    let index = self.current_index()?;
    self.stack.get(index)
  }

  fn current_index(&self) -> Option<usize> {
    self
      .stack
      .iter()
      .enumerate()
      .max_by(|(left_index, left), (right_index, right)| {
        left
          .kind
          .priority()
          .cmp(&right.kind.priority())
          .then_with(|| left_index.cmp(right_index))
      })
      .map(|(index, _)| index)
  }

  fn saver_covered(&self) -> bool {
    self.get(OverlayKind::Screensaver).is_some()
      && self.current_kind() != Some(OverlayKind::Screensaver)
  }

  fn record_saver_change(&mut self, previous: bool) {
    if self.get(OverlayKind::Screensaver).is_none() {
      // Never deliver undrained edges to a replacement session.
      self.transitions.retain(|edge| {
        matches!(
          edge,
          OverlayStackTransition::Started | OverlayStackTransition::Stopped
        )
      });
    } else if self.saver_covered() != previous {
      self.transitions.push(if previous {
        OverlayStackTransition::ScreensaverUncovered
      } else {
        OverlayStackTransition::ScreensaverCovered
      });
    }
  }

  /// Show or replace an overlay and report stack activation when it was previously empty.
  pub fn push(&mut self, overlay: OverlayState) {
    let covered = self.saver_covered();
    let was_empty = self.stack.is_empty();
    self.stack.retain(|item| item.kind != overlay.kind);
    self.stack.push(overlay);
    self.record_saver_change(covered);
    if was_empty {
      self.transitions.push(OverlayStackTransition::Started);
    }
  }

  /// Remove and return the highest-priority overlay, reporting deactivation if the stack empties.
  pub fn pop(&mut self) -> Option<OverlayState> {
    let index = self.current_index()?;
    let covered = self.saver_covered();
    let overlay = self.stack.remove(index);
    self.record_saver_change(covered);
    if self.stack.is_empty() {
      self.transitions.push(OverlayStackTransition::Stopped);
    }
    Some(overlay)
  }

  /// Return the category of the overlay currently owning interaction.
  pub fn current_kind(&self) -> Option<OverlayKind> {
    self.top().map(|overlay| overlay.kind)
  }

  /// Remove the requested overlay, reporting deactivation when the last entry disappears.
  pub fn remove_kind(&mut self, kind: OverlayKind) -> Option<OverlayState> {
    let index = self.stack.iter().position(|overlay| overlay.kind == kind)?;
    let covered = self.saver_covered();
    let overlay = self.stack.remove(index);
    self.record_saver_change(covered);
    if self.stack.is_empty() {
      self.transitions.push(OverlayStackTransition::Stopped);
    }
    Some(overlay)
  }

  /// Return access to the requested overlay stack state value when it exists.
  pub fn get(&self, kind: OverlayKind) -> Option<&OverlayState> {
    self.stack.iter().find(|overlay| overlay.kind == kind)
  }

  /// Return mutable access to the requested overlay stack state value when it exists.
  pub fn get_mut(&mut self, kind: OverlayKind) -> Option<&mut OverlayState> {
    self.stack.iter_mut().find(|overlay| overlay.kind == kind)
  }

  /// Drain and return the queued transitions.
  pub fn drain_transitions(&mut self) -> Vec<OverlayStackTransition> {
    std::mem::take(&mut self.transitions)
  }
}

impl OverlayKind {
  /// Report whether this overlay kind is program overlay.
  pub fn is_program_overlay(self) -> bool {
    matches!(
      self,
      OverlayKind::CoverContinue
        | OverlayKind::ClearWarning
        | OverlayKind::ExportLoading
        | OverlayKind::ExportSettings
        | OverlayKind::GameWarning
        | OverlayKind::LanguageLoading
    )
  }

  fn priority(self) -> u8 {
    match self {
      OverlayKind::CoverContinue => 20,
      OverlayKind::ClearWarning => 20,
      OverlayKind::ExportLoading => 20,
      OverlayKind::ExportSettings => 20,
      OverlayKind::GameWarning => 20,
      OverlayKind::LanguageLoading => 20,
      OverlayKind::Screensaver => 25,
      OverlayKind::WindowSizeWarning => 30,
      OverlayKind::ScreenshotCapture => 40,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn overlay(kind: OverlayKind) -> OverlayState {
    OverlayState {
      kind,
      logic: OverlayLogicState,
      render: OverlayRenderState {
        required_width: 0,
        required_height: 0,
      },
    }
  }

  #[test]
  fn highest_priority_overlay_is_current() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::LanguageLoading));
    stack.push(overlay(OverlayKind::WindowSizeWarning));

    assert_eq!(stack.current_kind(), Some(OverlayKind::WindowSizeWarning));

    stack.remove_kind(OverlayKind::WindowSizeWarning);
    assert_eq!(stack.current_kind(), Some(OverlayKind::LanguageLoading));
  }

  #[test]
  fn screenshot_capture_overrides_window_size_warning() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::WindowSizeWarning));
    stack.push(overlay(OverlayKind::ScreenshotCapture));

    assert_eq!(stack.current_kind(), Some(OverlayKind::ScreenshotCapture));
  }

  #[test]
  fn screenshot_then_window_then_screensaver_then_regular_overlay() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::LanguageLoading));
    stack.push(overlay(OverlayKind::Screensaver));
    stack.push(overlay(OverlayKind::WindowSizeWarning));
    stack.push(overlay(OverlayKind::ScreenshotCapture));

    assert_eq!(stack.current_kind(), Some(OverlayKind::ScreenshotCapture));
    stack.remove_kind(OverlayKind::ScreenshotCapture);
    assert_eq!(stack.current_kind(), Some(OverlayKind::WindowSizeWarning));
    stack.remove_kind(OverlayKind::WindowSizeWarning);
    assert_eq!(stack.current_kind(), Some(OverlayKind::Screensaver));
  }

  #[test]
  fn fixed_overlay_priority_does_not_depend_on_insertion_order() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::ScreenshotCapture));
    stack.push(overlay(OverlayKind::WindowSizeWarning));
    stack.push(overlay(OverlayKind::Screensaver));
    stack.push(overlay(OverlayKind::GameWarning));

    assert_eq!(stack.current_kind(), Some(OverlayKind::ScreenshotCapture));
    assert_eq!(stack.top().map(|item| item.kind), stack.current_kind());

    assert_eq!(
      stack.pop().map(|item| item.kind),
      Some(OverlayKind::ScreenshotCapture)
    );
    assert_eq!(stack.current_kind(), Some(OverlayKind::WindowSizeWarning));
    assert_eq!(
      stack.pop().map(|item| item.kind),
      Some(OverlayKind::WindowSizeWarning)
    );
    assert_eq!(stack.current_kind(), Some(OverlayKind::Screensaver));
    assert_eq!(
      stack.pop().map(|item| item.kind),
      Some(OverlayKind::Screensaver)
    );
    assert_eq!(stack.current_kind(), Some(OverlayKind::GameWarning));
  }

  #[test]
  fn game_warning_is_an_ordinary_overlay_below_screensaver() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::Screensaver));
    stack.push(overlay(OverlayKind::GameWarning));

    assert_eq!(stack.current_kind(), Some(OverlayKind::Screensaver));
  }

  #[test]
  fn every_ordinary_overlay_shares_the_same_priority() {
    let ordinary = [
      OverlayKind::CoverContinue,
      OverlayKind::ClearWarning,
      OverlayKind::ExportLoading,
      OverlayKind::ExportSettings,
      OverlayKind::GameWarning,
      OverlayKind::LanguageLoading,
    ];

    for earlier in ordinary {
      assert!(earlier.is_program_overlay());
      for later in ordinary {
        if earlier == later {
          continue;
        }
        let mut stack = OverlayStackState::new();
        stack.push(overlay(earlier));
        stack.push(overlay(later));
        assert_eq!(stack.current_kind(), Some(later));
      }
    }
    assert!(!OverlayKind::Screensaver.is_program_overlay());
    assert!(!OverlayKind::WindowSizeWarning.is_program_overlay());
    assert!(!OverlayKind::ScreenshotCapture.is_program_overlay());
  }

  #[test]
  fn refreshing_overlay_state_does_not_change_active_order() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::LanguageLoading));
    stack.push(overlay(OverlayKind::ClearWarning));

    stack
      .get_mut(OverlayKind::LanguageLoading)
      .unwrap()
      .render
      .required_width = 123;

    assert_eq!(stack.current_kind(), Some(OverlayKind::ClearWarning));
    assert_eq!(stack.top().map(|item| item.kind), stack.current_kind());
    assert_eq!(
      stack
        .get(OverlayKind::LanguageLoading)
        .unwrap()
        .render
        .required_width,
      123
    );
  }

  #[test]
  fn actively_showing_same_overlay_moves_it_to_latest_position_in_its_layer() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::LanguageLoading));
    stack.push(overlay(OverlayKind::ClearWarning));
    stack.push(overlay(OverlayKind::LanguageLoading));

    assert_eq!(stack.stack.len(), 2);
    assert_eq!(stack.current_kind(), Some(OverlayKind::LanguageLoading));
  }

  #[test]
  fn pushing_same_overlay_kind_replaces_old_state() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::LanguageLoading));
    stack.push(overlay(OverlayKind::LanguageLoading));

    assert_eq!(stack.stack.len(), 1);
    assert_eq!(stack.current_kind(), Some(OverlayKind::LanguageLoading));
  }

  #[test]
  fn same_priority_uses_last_pushed_as_current() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::LanguageLoading));
    stack.push(overlay(OverlayKind::ClearWarning));

    assert_eq!(stack.current_kind(), Some(OverlayKind::ClearWarning));

    stack.remove_kind(OverlayKind::ClearWarning);
    assert_eq!(stack.current_kind(), Some(OverlayKind::LanguageLoading));
  }

  #[test]
  fn removing_a_covered_saver_does_not_resume_it_or_the_game() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::Screensaver));
    stack.push(overlay(OverlayKind::WindowSizeWarning));
    stack.push(overlay(OverlayKind::ScreenshotCapture));
    stack.remove_kind(OverlayKind::WindowSizeWarning);
    assert_eq!(
      stack.drain_transitions(),
      vec![
        OverlayStackTransition::Started,
        OverlayStackTransition::ScreensaverCovered
      ]
    );
    stack.remove_kind(OverlayKind::Screensaver);
    assert!(stack.drain_transitions().is_empty());
    stack.pop();
    assert_eq!(
      stack.drain_transitions(),
      vec![OverlayStackTransition::Stopped]
    );
  }

  #[test]
  fn lifecycle_transitions_follow_each_session() {
    let mut stack = OverlayStackState::new();
    stack.push(overlay(OverlayKind::Screensaver));
    stack.push(overlay(OverlayKind::WindowSizeWarning));
    assert_eq!(
      stack.drain_transitions(),
      vec![
        OverlayStackTransition::Started,
        OverlayStackTransition::ScreensaverCovered
      ]
    );

    stack.remove_kind(OverlayKind::WindowSizeWarning);
    assert_eq!(
      stack.drain_transitions(),
      vec![OverlayStackTransition::ScreensaverUncovered]
    );
    stack.remove_kind(OverlayKind::Screensaver);
    assert_eq!(
      stack.drain_transitions(),
      vec![OverlayStackTransition::Stopped]
    );
  }
}
