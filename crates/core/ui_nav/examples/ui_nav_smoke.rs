//! Run with `cargo run --offline --locked -p tg-core-ui-nav --example ui_nav_smoke`.
//! Independent smoke entry exercising dynamic priority occlusion, route history, and navigation math.

use std::time::Duration;

use tg_core_ui_nav::{
  EntryOcclusion, FocusRing, GridSelection, ListSelection, OcclusionChange, OcclusionPolicy,
  OcclusionScope, PageWindow, PriorityEntrySpec, PriorityStack, RepeatClock, RouteStack,
};

fn main() {
  // 1. Dynamic priority & regional vs global occlusion with Transparent / InputOnly / Opaque.
  let mut stack = PriorityStack::new();
  stack.insert(
    "left_page",
    PriorityEntrySpec {
      region: "left",
      priority: 10,
      occlusion: OcclusionPolicy::Opaque,
      scope: OcclusionScope::Region("left"),
      enabled: true,
    },
  );
  stack.insert(
    "right_page",
    PriorityEntrySpec {
      region: "right",
      priority: 10,
      occlusion: OcclusionPolicy::Opaque,
      scope: OcclusionScope::Region("right"),
      enabled: true,
    },
  );
  stack.insert(
    "hud",
    PriorityEntrySpec {
      region: "global",
      priority: 100,
      occlusion: OcclusionPolicy::Transparent,
      scope: OcclusionScope::Global,
      enabled: true,
    },
  );
  // Transparent HUD ranks first without blocking either region.
  assert_eq!(stack.focused(), Some("hud"));
  assert_eq!(
    stack.occlusion(&"left_page"),
    Some(EntryOcclusion::default())
  );
  assert_eq!(
    stack.occlusion(&"right_page"),
    Some(EntryOcclusion::default())
  );

  // Regional InputOnly dialog blocks input on "left" only, leaving "right" untouched.
  let diff = stack.insert(
    "left_dialog",
    PriorityEntrySpec {
      region: "left",
      priority: 20,
      occlusion: OcclusionPolicy::InputOnly,
      scope: OcclusionScope::Region("left"),
      enabled: true,
    },
  );
  assert_eq!(
    diff.ordered,
    vec!["hud", "left_dialog", "right_page", "left_page"]
  );
  assert_eq!(
    diff.occlusion_changes,
    vec![OcclusionChange {
      id: "left_page",
      previous: EntryOcclusion::default(),
      current: EntryOcclusion {
        input_blocked: true,
        render_occluded: false,
      },
    }]
  );
  assert_eq!(
    stack.occlusion(&"right_page"),
    Some(EntryOcclusion::default())
  );

  // Dynamically upgrade left_dialog to Opaque + Global + priority 200.
  let diff = stack
    .set_occlusion(&"left_dialog", OcclusionPolicy::Opaque)
    .expect("dialog present");
  assert_eq!(
    diff.occlusion_changes,
    vec![OcclusionChange {
      id: "left_page",
      previous: EntryOcclusion {
        input_blocked: true,
        render_occluded: false,
      },
      current: EntryOcclusion {
        input_blocked: true,
        render_occluded: true,
      },
    }]
  );
  let diff = stack
    .set_scope(&"left_dialog", OcclusionScope::Global)
    .expect("dialog present");
  assert_eq!(
    diff.occlusion_changes,
    vec![OcclusionChange {
      id: "right_page",
      previous: EntryOcclusion::default(),
      current: EntryOcclusion {
        input_blocked: true,
        render_occluded: true,
      },
    }]
  );
  let diff = stack
    .set_priority(&"left_dialog", 200)
    .expect("dialog present");
  assert_eq!(diff.focused, Some("left_dialog"));
  assert_eq!(
    stack.occlusion(&"hud"),
    Some(EntryOcclusion {
      input_blocked: true,
      render_occluded: true,
    })
  );

  // Disabling the dialog restores visibility and input to all lower entries.
  let diff = stack
    .set_enabled(&"left_dialog", false)
    .expect("dialog present");
  assert_eq!(diff.focused, Some("hud"));
  assert_eq!(diff.occlusion_changes.len(), 3);
  assert!(stack.remove(&"left_dialog").is_some());
  assert_eq!(stack.len(), 3);

  // Bumping left_page promotes it ahead of equal-priority right_page while staying below hud.
  assert_eq!(stack.ordered(), vec!["hud", "right_page", "left_page"]);
  let diff = stack.bump(&"left_page").expect("left_page present");
  assert_eq!(diff.ordered, vec!["hud", "left_page", "right_page"]);
  assert_eq!(diff.focused, Some("hud"));
  assert_eq!(stack.bump(&"missing"), None);

  // 2. Multi-region RouteStack operations.
  let mut left_routes = RouteStack::with_root("home");
  left_routes.push("settings");
  left_routes.push("key_bindings");
  assert_eq!(left_routes.replace("global_keys"), Some("key_bindings"));
  assert_eq!(left_routes.current(), Some(&"global_keys"));
  assert_eq!(left_routes.depth(), 3);
  assert_eq!(
    left_routes.pop_to(|r| *r == "home"),
    vec!["global_keys", "settings"]
  );
  assert_eq!(left_routes.pop_keeping_root(), None);
  left_routes.reset("game_list");
  assert_eq!(left_routes.as_slice(), &["game_list"]);

  // 3. FocusRing.
  let mut focus = FocusRing::new(5, true);
  assert_eq!(focus.next_matching(|i| i % 2 == 0), Some(2));
  assert_eq!(focus.prev_matching(|i| i % 2 == 0), Some(0));
  assert_eq!(focus.prev(), Some(4));
  assert_eq!(focus.set_len(3), Some(2));

  // 4. ListSelection.
  let mut list = ListSelection::new(15, 5);
  assert_eq!(list.visible_range(), 0..5);
  assert_eq!(list.move_by(-1, true), Some(14));
  assert_eq!(list.visible_range(), 10..15);
  assert_eq!(list.page_up(), Some(9));
  assert_eq!(list.visible_range(), 9..14);
  assert_eq!(list.home(), Some(0));
  assert_eq!(list.visible_range(), 0..5);

  // 5. PageWindow.
  let mut pages = PageWindow::new(23, 10);
  assert_eq!(pages.total_pages(), 3);
  assert_eq!(pages.next_page(), 1);
  assert_eq!(pages.current_range(), 10..20);
  assert_eq!(pages.jump_to_item(22), 2);
  assert_eq!(pages.current_range(), 20..23);
  pages.set_page_size(0);
  assert_eq!(pages.page_size(), 1);

  // 6. GridSelection (ragged last row).
  let mut grid = GridSelection::new(3, 7);
  assert_eq!(grid.select_row_col(1, 2), Some(5));
  assert_eq!(grid.move_down(true), Some(2));
  assert_eq!(grid.move_up(true), Some(5));
  assert_eq!(grid.row_col(), Some((1, 2)));

  // 7. RepeatClock (fixed timestep).
  let mut repeat = RepeatClock::new(Duration::from_millis(300), Duration::from_millis(50));
  assert!(repeat.press("move_down"));
  assert!(!repeat.press("move_down"));
  assert_eq!(repeat.advance(Duration::from_millis(299)), 0);
  assert_eq!(repeat.advance(Duration::from_millis(1)), 1);
  assert_eq!(repeat.advance(Duration::from_millis(125)), 2);
  assert_eq!(repeat.advance(Duration::from_millis(25)), 1);
  assert!(repeat.release(&"move_down"));
  assert_eq!(repeat.active(), None);

  println!(
    "ui_nav ok: focused={:?} routes={:?} focus={:?} list={:?} pages={} grid={:?}",
    stack.focused(),
    left_routes.as_slice(),
    focus.current(),
    list.visible_range(),
    pages.total_pages(),
    grid.row_col(),
  );
}
