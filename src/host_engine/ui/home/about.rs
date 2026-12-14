//! Empty About page with its own interaction scope.

use crate::host_engine::services::{ActionMapEntry, UiObjectPool, UiObjectPoolOwner};

/// Keep the About page isolated from home menu hit regions.
pub struct AboutUi {
  objects: UiObjectPool,
}

impl AboutUi {
  /// Create an empty page.
  pub fn init() -> Self {
    Self {
      objects: UiObjectPool::new(),
    }
  }

  /// Return the page's only shortcut.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![ActionMapEntry {
      action: "about.back".into(),
      description: "Back to home".into(),
      keys: vec![vec!["esc".into()]],
      priority: 0,
    }]
  }
}

impl UiObjectPoolOwner for AboutUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

#[test]
fn about_only_binds_escape_and_starts_without_events() {
  let actions = AboutUi::action_map();
  assert_eq!(actions.len(), 1);
  assert_eq!(actions[0].action, "about.back");
  assert_eq!(actions[0].keys, vec![vec![String::from("esc")]]);
  let mut page = AboutUi::init();
  page.objects_mut().begin_render();
  assert!(page.objects_mut().pop_event().is_none());
}
