//! Screensaver page state, user commands, and terminal-cell presentation.

use std::{cmp::Ordering, time::Duration};

use unicode_width::UnicodeWidthStr;

use super::{
  PackageImageCache, PackageInfoRenderArea, PackageInfoTextPosition, PackageListRenderContext,
  package_image_convert_mode,
};
use crate::host_engine::services::text_layout::TextWrapMode;
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, CanvasService, DrawTextParams, HitAreaEvent, HitAreaId,
  HitAreaOptions, HitAreaService, I18nService, ImageConvertParams, KeyState, LayoutService,
  LogService, MouseButton, Overflow, PackageAsset, PackageListEntry, Rect, RenderService,
  RichTextParams, RichTextService, RuntimeObjectPool, RuntimeObjectPoolOwner, ScrollBoxId,
  ScrollBoxOptions, ScrollBoxService, ScrollbarPolicy, ScrollbarVisibility, StorageService,
  TerminalColor, TextAlign, TextColor, TextInputCursorShape, TextInputEvent, TextInputId,
  TextInputMode, TextInputOptions, TextInputRenderParams, TextInputService, TextStyle, UiEvent,
  UiObjectPool, UiObjectPoolOwner,
};

/// An application request produced by screensaver package interactions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreensaverPackageCommand {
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
  /// The scroll info up setting for screensaver package command.
  ScrollInfoUp,
  /// The scroll info down setting for screensaver package command.
  ScrollInfoDown,
  /// The submit jump setting for screensaver package command.
  SubmitJump(String),
  /// A request to toggle enabled.
  ToggleEnabled,
  /// A request to toggle debug.
  ToggleDebug,
}

/// Resolved geometry and positions used to display screensaver package.
///
/// # Fields
///
/// * `left_rect` - The left rect.
/// * `left_inner` - The left inner.
/// * `right_rect` - The right rect.
/// * `right_inner` - The right inner.
/// * `search_rect` - The search rect.
/// * `sort_bar_y` - The sort bar y.
/// * `order_rect` - The order rect.
/// * `sort_rect` - The sort rect.
/// * `list_area_y` - The list area y.
/// * `list_area_height` - The list area height in terminal rows.
/// * `list_start_y` - The list start y.
/// * `list_item_height` - The list item height in terminal rows.
/// * `list_item_gap` - The list item gap.
/// * `visible_items` - The visible items.
/// * `page_y` - The page y.
/// * `flip_forward_rect` - The flip forward rect.
/// * `flip_backward_rect` - The flip backward rect.
/// * `jump_rect` - The jump rect.
/// * `page_separator_x` - The page separator x.
/// * `total_page_x` - The total page x.
/// * `hint_x` - The hint x.
/// * `hint_y` - The hint y.
pub(crate) struct ScreensaverPackageLayout {
  /// The left rect.
  pub left_rect: Rect,
  /// The left inner.
  pub left_inner: Rect,
  /// The right rect.
  pub right_rect: Rect,
  /// The right inner.
  pub right_inner: Rect,
  /// The search rect.
  pub search_rect: Rect,
  /// The sort bar y.
  pub sort_bar_y: u16,
  /// The order rect.
  pub order_rect: Rect,
  /// The sort rect.
  pub sort_rect: Rect,
  /// The list area y.
  pub list_area_y: u16,
  /// The list area height in terminal rows.
  pub list_area_height: u16,
  /// The list start y.
  pub list_start_y: u16,
  /// The list item height in terminal rows.
  pub list_item_height: u16,
  /// The list item gap.
  pub list_item_gap: u16,
  /// The visible items.
  pub visible_items: usize,
  /// The page y.
  pub page_y: u16,
  /// The flip forward rect.
  pub flip_forward_rect: Rect,
  /// The flip backward rect.
  pub flip_backward_rect: Rect,
  /// The jump rect.
  pub jump_rect: Rect,
  /// The page separator x.
  pub page_separator_x: u16,
  /// The total page x.
  pub total_page_x: u16,
  /// The hint x.
  pub hint_x: u16,
  /// The hint y.
  pub hint_y: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScreensaverSortField {
  Title,
  Author,
  Status,
  Debug,
}

impl ScreensaverSortField {
  fn next(self) -> Self {
    match self {
      Self::Title => Self::Author,
      Self::Author => Self::Status,
      Self::Status => Self::Debug,
      Self::Debug => Self::Title,
    }
  }

  fn key(self) -> &'static str {
    match self {
      Self::Title => "screensaver_pack.list.sort.title",
      Self::Author => "screensaver_pack.list.sort.author",
      Self::Status => "screensaver_pack.list.sort.status",
      Self::Debug => "screensaver_pack.list.sort.debug",
    }
  }
}

/// The state and owned widgets of the screensaver package view.
pub struct ScreensaverPackageUi {
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  search_input: TextInputId,
  jump_input: TextInputId,
  info_scroll: ScrollBoxId,
  page_area: HitAreaId,
  flip_forward_area: HitAreaId,
  flip_backward_area: HitAreaId,
  order_area: HitAreaId,
  sort_area: HitAreaId,
  list_item_areas: Vec<HitAreaId>,
  selected_index: usize,
  page: usize,
  per_page: usize,
  ascending: bool,
  sort_field: ScreensaverSortField,
  revision: Option<(u64, u64, u64, u64)>,
  order_cache: std::cell::RefCell<Option<super::super::super::ListOrder<ScreensaverSortField>>>,
  entries: Vec<PackageListEntry>,
  search_text: String,
  jump_text: String,
  simple_list: bool,
  needs_rebuild_areas: bool,
  image_cache: PackageImageCache,
}

impl UiObjectPoolOwner for ScreensaverPackageUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for ScreensaverPackageUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

impl ScreensaverPackageUi {
  /// Create the screensaver view and allocate its owned UI objects.
  ///
  /// # Arguments
  ///
  /// * `hit_area` - The hit area.
  /// * `text_input` - The text input.
  /// * `scroll_box` - The scroll box.
  ///
  /// # Panics
  ///
  /// Panic if an internal invariant is violated: `failed to create screensaver info scroll box`.
  pub fn init(
    hit_area: &HitAreaService,
    text_input: &TextInputService,
    scroll_box: &ScrollBoxService,
  ) -> Self {
    let mut objects = UiObjectPool::new();

    let search_input = text_input.create(
      &mut objects,
      TextInputOptions {
        event_passthrough: false,
        initial_text: String::new(),
        max_chars: Some(64),
        mode: TextInputMode::SingleLine,
        mouse: true,
      },
    );
    let jump_input = text_input.create(
      &mut objects,
      TextInputOptions {
        event_passthrough: false,
        initial_text: "1".to_string(),
        max_chars: Some(4),
        mode: TextInputMode::SingleLine,
        mouse: true,
      },
    );

    let info_scroll = scroll_box
      .create(
        &mut objects,
        ScrollBoxOptions {
          rect: Rect::default(),
          content_width: 160,
          content_height: 120,
          overflow_y: Overflow::Auto,
          overflow_x: Overflow::Hidden,
          scrollbar: ScrollbarPolicy {
            vertical: ScrollbarVisibility::Auto,
            horizontal: ScrollbarVisibility::Never,
          },
          ..Default::default()
        },
      )
      .expect("failed to create screensaver info scroll box");

    let page_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let flip_forward_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let flip_backward_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let order_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let sort_area = hit_area.create(&mut objects, HitAreaOptions::default());

    Self {
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      search_input,
      jump_input,
      info_scroll,
      page_area,
      flip_forward_area,
      flip_backward_area,
      order_area,
      sort_area,
      list_item_areas: Vec::new(),
      selected_index: 0,
      page: 1,
      per_page: 1,
      ascending: true,
      sort_field: ScreensaverSortField::Title,
      revision: None,
      order_cache: Default::default(),
      entries: Vec::new(),
      search_text: String::new(),
      jump_text: "1".to_string(),
      simple_list: false,
      needs_rebuild_areas: true,
      image_cache: PackageImageCache::default(),
    }
  }

  /// Return the shortcuts currently enabled by the screensaver view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: "screensaver_pack.flip_forward".to_string(),
        description: "Previous list page".to_string(),
        keys: vec![vec!["q".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.flip_backward".to_string(),
        description: "Next list page".to_string(),
        keys: vec![vec!["e".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.scroll_up".to_string(),
        description: "Scroll info up".to_string(),
        keys: vec![vec!["w".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.scroll_down".to_string(),
        description: "Scroll info down".to_string(),
        keys: vec![vec!["s".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.focus_up".to_string(),
        description: "Focus previous item".to_string(),
        keys: vec![vec!["up".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.focus_down".to_string(),
        description: "Focus next item".to_string(),
        keys: vec![vec!["down".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.confirm".to_string(),
        description: "Toggle selection".to_string(),
        keys: vec![vec!["enter".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.list.back".to_string(),
        description: "Go back to mods menu".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.debug".to_string(),
        description: "Toggle debug mode".to_string(),
        keys: vec![vec!["n".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.list".to_string(),
        description: "Toggle list style".to_string(),
        keys: vec![vec!["l".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.search".to_string(),
        description: "Search".to_string(),
        keys: vec![vec!["c".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.order".to_string(),
        description: "Toggle order".to_string(),
        keys: vec![vec!["z".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.sort".to_string(),
        description: "Toggle sort".to_string(),
        keys: vec![vec!["x".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "screensaver_pack.jump".to_string(),
        description: "Jump to page".to_string(),
        keys: vec![vec!["j".to_string()]],
        priority: 0,
      },
    ]
  }

  /// Interpret a screensaver UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<ScreensaverPackageCommand> {
    match event {
      UiEvent::HitArea(HitAreaEvent::HoverEnter { id, .. }) => {
        self.handle_hover(*id);
        None
      }
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == self.search_input => {
        Some(ScreensaverPackageCommand::FocusSearch)
      }
      UiEvent::TextInput(TextInputEvent::PressedOutside { id, .. }) if *id == self.search_input => {
        Some(ScreensaverPackageCommand::BlurSearch)
      }
      UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.search_input => {
        Some(ScreensaverPackageCommand::BlurSearch)
      }
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == self.search_input => {
        self.search_text = value.clone();
        self.page = 1;
        self.selected_index = 0;
        self.needs_rebuild_areas = true;
        None
      }
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == self.jump_input => {
        Some(ScreensaverPackageCommand::FocusJump)
      }
      UiEvent::TextInput(TextInputEvent::PressedOutside { id, .. }) if *id == self.jump_input => {
        Some(ScreensaverPackageCommand::BlurJump)
      }
      UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.jump_input => {
        Some(ScreensaverPackageCommand::BlurJump)
      }
      UiEvent::TextInput(TextInputEvent::Submit { id, value }) if *id == self.jump_input => {
        Some(ScreensaverPackageCommand::SubmitJump(value.clone()))
      }
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == self.jump_input => {
        self.jump_text = value.clone();
        None
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) => {
        if *id == self.flip_forward_area {
          self.flip_page(-1);
          self.needs_rebuild_areas = true;
          return None;
        }
        if *id == self.flip_backward_area {
          self.flip_page(1);
          self.needs_rebuild_areas = true;
          return None;
        }
        if *id == self.order_area {
          self.toggle_order();
          return None;
        }
        if *id == self.sort_area {
          self.next_sort_field();
          return None;
        }
        if let Some(pos) = self.list_item_areas.iter().position(|a| a == id) {
          self.selected_index = pos;
        }
        None
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        button: MouseButton::Right,
        ..
      }) => Some(ScreensaverPackageCommand::Back),
      UiEvent::Action(event) if event.state == KeyState::Pressed => match event.action.as_str() {
        "screensaver_pack.focus_up" => {
          self.focus_previous();
          None
        }
        "screensaver_pack.focus_down" => {
          self.focus_next();
          None
        }
        "screensaver_pack.flip_forward" => {
          self.flip_page(-1);
          self.needs_rebuild_areas = true;
          None
        }
        "screensaver_pack.flip_backward" => {
          self.flip_page(1);
          self.needs_rebuild_areas = true;
          None
        }
        "screensaver_pack.search" => Some(ScreensaverPackageCommand::FocusSearch),
        "screensaver_pack.jump" => Some(ScreensaverPackageCommand::FocusJump),
        "screensaver_pack.order" => {
          self.toggle_order();
          None
        }
        "screensaver_pack.sort" => {
          self.next_sort_field();
          None
        }
        "screensaver_pack.scroll_up" => Some(ScreensaverPackageCommand::ScrollInfoUp),
        "screensaver_pack.scroll_down" => Some(ScreensaverPackageCommand::ScrollInfoDown),
        "screensaver_pack.list" => {
          self.toggle_list_style();
          None
        }
        "screensaver_pack.confirm" => Some(ScreensaverPackageCommand::ToggleEnabled),
        "screensaver_pack.debug" => Some(ScreensaverPackageCommand::ToggleDebug),
        "screensaver_pack.list.back" => Some(ScreensaverPackageCommand::Back),
        _ => None,
      },
      _ => None,
    }
  }

  /// Focus the list's search input and switch interaction to text editing.
  pub fn focus_search(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.focus(&mut self.objects, self.search_input);
  }

  /// Release search-input focus and return interaction to list navigation.
  pub fn blur_search(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.blur(&mut self.objects);
  }

  /// Focus the page-number input for a direct list jump.
  pub fn focus_jump(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.set_text(&mut self.objects, self.jump_input, self.page.to_string());
    self.jump_text = self.page.to_string();
    let _ = text_input.focus(&mut self.objects, self.jump_input);
  }

  /// Release page-number input focus.
  pub fn blur_jump(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.set_text(&mut self.objects, self.jump_input, self.page.to_string());
    self.jump_text = self.page.to_string();
    let _ = text_input.blur(&mut self.objects);
  }

  /// Validate the entered page number and move the list to that page.
  pub fn submit_jump(&mut self, text_input: &mut TextInputService, value: String) {
    if let Ok(page) = value.trim().parse::<usize>() {
      self.page = page.clamp(1, self.total_pages());
      self.selected_index = 0;
      self.needs_rebuild_areas = true;
    }
    let _ = text_input.set_text(&mut self.objects, self.jump_input, self.page.to_string());
    self.jump_text = self.page.to_string();
    let _ = text_input.blur(&mut self.objects);
  }

  /// Toggle the selected package's enabled state and persist the package profile.
  pub fn toggle_selected_enabled(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
  ) -> bool {
    let Some((mod_id, package_id, enabled)) =
      self.selected_entry_state(|entry| (entry.mod_id.clone(), entry.id.clone(), !entry.enabled))
    else {
      return true;
    };
    if storage
      .update_screensaver_package_state(&package_id, log, |state| {
        state.enabled = enabled;
        if enabled {
          // Re-enabling a package restores visibility but does not add it to the in-game
          // screensaver rotation.

          state.playlist_enabled = false;
          state.order = None;
        }
      })
      .is_err()
    {
      return false;
    }
    self.update_entry(&mod_id, |entry| entry.enabled = enabled);
    true
  }

  /// Toggle the selected package's debug state and persist the package profile.
  pub fn toggle_selected_debug(&mut self, storage: &StorageService, log: &mut LogService) -> bool {
    let Some((mod_id, package_id, debug)) =
      self.selected_entry_state(|entry| (entry.mod_id.clone(), entry.id.clone(), !entry.debug))
    else {
      return true;
    };
    if storage
      .update_screensaver_package_state(&package_id, log, |state| state.debug = debug)
      .is_err()
    {
      return false;
    }
    self.update_entry(&mod_id, |entry| entry.debug = debug);
    true
  }

  /// Scroll the selected entry's detail viewport by the requested row delta.
  ///
  /// # Arguments
  ///
  /// * `scroll_box` - The scroll box.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `lines` - The lines.
  pub fn scroll_info(&mut self, scroll_box: &ScrollBoxService, layout: &LayoutService, lines: i32) {
    let _ = scroll_box.scroll_by(&mut self.objects, self.info_scroll, 0, lines, layout);
  }

  /// Advance the screensaver view's transient state for this host frame.
  pub fn update(&mut self, dt: Duration) -> Option<ScreensaverPackageCommand> {
    let _ = dt;
    None
  }

  /// Draw the screensaver view and register interaction regions in its assigned surfaces.
  pub fn render(&mut self, context: &mut PackageListRenderContext<'_>) -> Option<(u16, u16)> {
    let revision = (
      context.package.snapshot_revision(),
      context.package.bindings_revision(),
      context.storage.package_revision(),
      context.storage.save_revision(),
    );
    if self.revision != Some(revision) {
      self.revision = Some(revision);
      self.sync_entries(
        context.package.mod_screensavers(),
        context.storage,
        context.log,
      );
    }
    let positions = self.compute_positions(context.layout, context.i18n, context.text_input);

    self.sync_selection_for_per_page(positions.visible_items);

    context.hit_area.render_host(
      &mut self.objects,
      self.page_area,
      context.layout.developer_viewport_rect(),
      context.canvas,
    );

    let viewport = context.layout.developer_viewport_rect();
    let info_scroll_rect = Rect {
      x: positions.right_inner.x.saturating_sub(viewport.x),
      y: positions.right_inner.y.saturating_sub(viewport.y),
      width: positions.right_inner.width,
      height: positions.right_inner.height,
    };
    context.scroll_box.set_rect(
      &mut self.objects,
      self.info_scroll,
      info_scroll_rect,
      context.layout,
    );
    let info_content_height = self.info_content_height(context.layout, positions.right_inner.width);
    context.scroll_box.set_content_size(
      &mut self.objects,
      self.info_scroll,
      positions.right_inner.width.max(1),
      info_content_height,
      context.layout,
    );
    self.objects.prepare_canvas(context.canvas, context.layout);

    let info_scroll_y = context
      .scroll_box
      .scroll_y(&self.objects, self.info_scroll)
      .unwrap_or(0);
    self.draw_right_panel(context, &positions, info_scroll_y);
    let input_cursor = self.draw_left_panel(context, &positions);
    self.draw_action_hint(
      context.render,
      context.canvas,
      context.i18n,
      context.text_input,
      &positions,
    );

    if self.page > 1 {
      context.hit_area.render_host(
        &mut self.objects,
        self.flip_forward_area,
        positions.flip_forward_rect,
        context.canvas,
      );
    }
    if self.page < self.total_pages() {
      context.hit_area.render_host(
        &mut self.objects,
        self.flip_backward_area,
        positions.flip_backward_rect,
        context.canvas,
      );
    }
    context.hit_area.render_host(
      &mut self.objects,
      self.order_area,
      positions.order_rect,
      context.canvas,
    );
    context.hit_area.render_host(
      &mut self.objects,
      self.sort_area,
      positions.sort_rect,
      context.canvas,
    );

    let entries_len = self.page_entries().len();
    if self.needs_rebuild_areas || self.list_item_areas.len() != entries_len {
      self.rebuild_list_areas(context.hit_area);
      self.needs_rebuild_areas = false;
    }

    for (i, area_id) in self.list_item_areas.iter().enumerate() {
      if i >= entries_len {
        break;
      }
      let item_y = positions
        .list_start_y
        .saturating_add(i as u16 * (positions.list_item_height + positions.list_item_gap));
      context.hit_area.render_host(
        &mut self.objects,
        *area_id,
        Rect {
          x: positions.left_inner.x,
          y: item_y,
          width: positions.left_inner.width,
          height: positions.list_item_height,
        },
        context.canvas,
      );
    }

    input_cursor
  }

  /// Resolve the screensaver view's terminal-cell layout from its available dimensions.
  ///
  /// # Arguments
  ///
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `text_input` - The text input.
  pub fn compute_positions(
    &self,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> ScreensaverPackageLayout {
    let viewport = layout.developer_viewport_rect();

    let hint_lines = self.action_hint_lines(i18n, text_input, viewport.width);
    let hint_h = hint_lines.len().max(1) as u16;
    let content_h = viewport.height.saturating_sub(hint_h);
    let left_w = viewport
      .width
      .saturating_mul(33)
      .saturating_div(100)
      .max(20);
    let right_w = viewport.width.saturating_sub(left_w).max(20);

    let left_rect = Rect {
      x: viewport.x,
      y: viewport.y,
      width: left_w,
      height: content_h,
    };
    let right_rect = Rect {
      x: viewport.x.saturating_add(left_w),
      y: viewport.y,
      width: right_w,
      height: content_h,
    };

    let left_inner = Rect {
      x: left_rect.x.saturating_add(1),
      y: left_rect.y.saturating_add(1),
      width: left_rect.width.saturating_sub(2).max(1),
      height: left_rect.height.saturating_sub(2).max(1),
    };
    let right_inner = Rect {
      x: right_rect.x.saturating_add(1),
      y: right_rect.y.saturating_add(1),
      width: right_rect.width.saturating_sub(2).max(1),
      height: right_rect.height.saturating_sub(2).max(1),
    };

    let search_rect = Rect {
      x: left_inner.x,
      y: left_inner.y,
      width: left_inner.width,
      height: 1,
    };

    let sort_text = self.sort_bar_text(i18n);
    let order_w = layout
      .get_text_width(&self.order_bar_text(i18n), None)
      .saturating_add(2);
    let sort_w = layout.get_text_width(&sort_text, None);
    let sort_bar_y = search_rect.y.saturating_add(1);
    let order_rect = Rect {
      x: left_rect.x.saturating_add(1),
      y: sort_bar_y,
      width: order_w.min(left_rect.width.saturating_sub(2)),
      height: 1,
    };
    let sort_rect = Rect {
      x: order_rect.x.saturating_add(order_rect.width),
      y: sort_bar_y,
      width: sort_w.min(
        left_rect
          .x
          .saturating_add(left_rect.width)
          .saturating_sub(order_rect.x.saturating_add(order_rect.width))
          .saturating_sub(1),
      ),
      height: 1,
    };

    let list_area_y = search_rect.y.saturating_add(3);
    let list_item_height: u16 = if self.simple_list { 1 } else { 4 };
    let list_item_gap: u16 = if self.simple_list { 0 } else { 1 };
    let page_y = left_inner
      .y
      .saturating_add(left_inner.height)
      .saturating_sub(1);
    let list_area_height = page_y.saturating_sub(list_area_y);
    let visible_items = if list_area_height >= list_item_height {
      ((list_area_height + list_item_gap) / (list_item_height + list_item_gap)) as usize
    } else {
      0
    };
    let used_height = if visible_items == 0 {
      0
    } else {
      visible_items as u16 * list_item_height
        + visible_items.saturating_sub(1) as u16 * list_item_gap
    };
    let list_start_y = if self.simple_list {
      list_area_y
    } else {
      list_area_y.saturating_add(list_area_height.saturating_sub(used_height) / 2)
    };

    let page_separator_x = left_inner.x.saturating_add(left_inner.width / 2);
    let jump_width: u16 = 4;
    let jump_rect = Rect {
      x: page_separator_x.saturating_sub(jump_width),
      y: page_y,
      width: jump_width,
      height: 1,
    };
    let total_page_x = page_separator_x.saturating_add(1);
    let flip_forward_text = "❮ Q";
    let flip_backward_text = "E ❯";
    let flip_forward_rect = Rect {
      x: left_inner.x,
      y: page_y,
      width: flip_forward_text.len() as u16,
      height: 1,
    };
    let flip_backward_rect = Rect {
      x: left_inner.x.saturating_add(
        left_inner
          .width
          .saturating_sub(flip_backward_text.len() as u16),
      ),
      y: page_y,
      width: flip_backward_text.len() as u16,
      height: 1,
    };

    let hint_x = viewport.x;
    let hint_y = viewport.y.saturating_add(content_h);

    ScreensaverPackageLayout {
      left_rect,
      left_inner,
      right_rect,
      right_inner,
      search_rect,
      sort_bar_y,
      order_rect,
      sort_rect,
      list_area_y,
      list_area_height,
      list_start_y,
      list_item_height,
      list_item_gap,
      visible_items,
      page_y,
      flip_forward_rect,
      flip_backward_rect,
      jump_rect,
      page_separator_x,
      total_page_x,
      hint_x,
      hint_y,
    }
  }

  fn draw_left_panel(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    pos: &ScreensaverPackageLayout,
  ) -> Option<(u16, u16)> {
    context.render.draw_host_border_rect(
      context.canvas,
      pos.left_rect.x,
      pos.left_rect.y,
      pos.left_rect.width,
      pos.left_rect.height,
      &BorderStyle::Double,
      Some(TextColor::Terminal(TerminalColor::BrightBlack)),
      None,
      None,
      None,
    );
    self.draw_panel_title(
      context.render,
      context.canvas,
      pos.left_rect,
      &context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.list"),
    );

    let search_cursor = context.text_input.render_host(
      &mut self.objects,
      self.search_input,
      &TextInputRenderParams {
        rect: pos.search_rect,
        placeholder: context.i18n.get_runtime_text(
          "screensaver_pack",
          "screensaver_pack.list.search.placeholder",
        ),
        fg: Some(TextColor::Terminal(TerminalColor::BrightWhite)),
        bg: Some(TextColor::Rgb {
          r: 24,
          g: 28,
          b: 36,
        }),
        placeholder_fg: Some(TextColor::Terminal(TerminalColor::BrightBlack)),
        ..Default::default()
      },
      context.canvas,
    );
    self.draw_sort_separator(context.render, context.canvas, context.i18n, pos);

    let entries = self.page_entries();
    for (i, entry) in entries.iter().enumerate() {
      let y = pos
        .list_start_y
        .saturating_add(i as u16 * (pos.list_item_height + pos.list_item_gap));
      if self.simple_list {
        self.draw_entry_simple(context, pos, entry, y, i == self.selected_index);
      } else {
        self.draw_entry_card(context, pos, entry, y, i == self.selected_index);
      }
    }

    if entries.is_empty() {
      let text = context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.no.pack");
      let width = context
        .layout
        .get_text_width(&text, None)
        .min(pos.left_inner.width);
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos
            .left_inner
            .x
            .saturating_add(pos.left_inner.width.saturating_sub(width) / 2),
          y: pos
            .list_area_y
            .saturating_add(pos.list_area_height.saturating_sub(1) / 2),
          text: format!("f%<fg:rgb(85,87,83)>{}</fg>", text),
          max_width: Some(pos.left_inner.width),
          ..Default::default()
        },
      );
    }

    let total = self.total_pages_for(pos.visible_items).max(1);
    if !context
      .text_input
      .is_focused(&self.objects, self.jump_input)
      && self.jump_text != self.page.to_string()
    {
      let _ =
        context
          .text_input
          .set_text(&mut self.objects, self.jump_input, self.page.to_string());
      self.jump_text = self.page.to_string();
    }
    let key_params = RichTextParams::from_action_map(&Self::action_map(), "screensaver_pack.");
    if self.page > 1 {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos.flip_forward_rect.x,
          y: pos.flip_forward_rect.y,
          text: format!(
            "f%<fg:bright_black>{}</fg>",
            context
              .i18n
              .get_runtime_text("screensaver_pack", "screensaver_pack.flip.forward")
          ),
          params: Some(key_params.clone()),
          max_width: Some(pos.flip_forward_rect.width),
          ..Default::default()
        },
      );
    }
    if self.page < total {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos.flip_backward_rect.x,
          y: pos.flip_backward_rect.y,
          text: format!(
            "f%<fg:bright_black>{}</fg>",
            context
              .i18n
              .get_runtime_text("screensaver_pack", "screensaver_pack.flip.backward")
          ),
          params: Some(key_params),
          max_width: Some(pos.flip_backward_rect.width),
          ..Default::default()
        },
      );
    }

    let jump_focused = context
      .text_input
      .is_focused(&self.objects, self.jump_input);
    let jump_cursor = context.text_input.render_host(
      &mut self.objects,
      self.jump_input,
      &TextInputRenderParams {
        rect: pos.jump_rect,
        fg: Some(if jump_focused {
          TextColor::Terminal(TerminalColor::Black)
        } else {
          TextColor::Terminal(TerminalColor::BrightWhite)
        }),
        bg: if jump_focused {
          Some(TextColor::Terminal(TerminalColor::Yellow))
        } else {
          None
        },
        placeholder: String::new(),
        cursor_shape: Some(TextInputCursorShape::None),
        text_align: TextAlign::Right,
        ..Default::default()
      },
      context.canvas,
    );
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: pos.page_separator_x,
        y: pos.page_y,
        text: "f%<fg:bright_black>|</fg>".to_string(),
        ..Default::default()
      },
    );
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: pos.total_page_x,
        y: pos.page_y,
        text: format!("f%<fg:bright_black>{}</fg>", total),
        ..Default::default()
      },
    );
    search_cursor.or(jump_cursor)
  }

  fn draw_entry_card(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    pos: &ScreensaverPackageLayout,
    entry: &PackageListEntry,
    y: u16,
    focused: bool,
  ) {
    let marker_x = pos.left_inner.x;
    let image_x = marker_x.saturating_add(1);
    let text_x = image_x.saturating_add(9);
    let text_width = pos
      .left_inner
      .x
      .saturating_add(pos.left_inner.width)
      .saturating_sub(text_x)
      .max(1);

    for row in 0..4 {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: marker_x,
          y: y.saturating_add(row),
          text: if focused {
            "f%<fg:bright_cyan>▌</fg>".to_string()
          } else {
            " ".to_string()
          },
          ..Default::default()
        },
      );
    }

    context.render.draw_host_filled_rect(
      context.canvas,
      image_x,
      y,
      8,
      4,
      Some(" ".to_string()),
      None,
      Some(TextColor::Rgb {
        r: 85,
        g: 87,
        b: 83,
      }),
    );
    let package_params = Self::package_rich_params(entry);
    self.draw_icon_asset(context, &entry.icon, image_x, y, &package_params);

    let status_key = if entry.enabled {
      "screensaver_pack.list.status.on"
    } else {
      "screensaver_pack.list.status.off"
    };
    let lines = [
      if entry.debug {
        format!(
          "f%[<fg:bright_magenta>{}</fg>]{}",
          context
            .i18n
            .get_runtime_text("screensaver_pack", "screensaver_pack.list.debug"),
          entry.title
        )
      } else {
        entry.title.clone()
      },
      format!(
        "f%<fg:bright_yellow>{}</fg>{}",
        context
          .i18n
          .get_runtime_text("screensaver_pack", "screensaver_pack.info.author"),
        entry.author
      ),
      format!(
        "f%<fg:bright_yellow>{}</fg>{}",
        context
          .i18n
          .get_runtime_text("screensaver_pack", "screensaver_pack.list.version"),
        entry.version
      ),
      format!(
        "f%<fg:bright_yellow>{}</fg>{}{}</fg>",
        context
          .i18n
          .get_runtime_text("screensaver_pack", "screensaver_pack.list.status"),
        if status_key == "screensaver_pack.list.status.on" {
          "<fg:bright_green>"
        } else {
          "<fg:bright_red>"
        },
        context
          .i18n
          .get_runtime_text("screensaver_pack", status_key)
      ),
    ];
    for (row, text) in lines.into_iter().enumerate() {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: text_x,
          y: y.saturating_add(row as u16),
          text,
          params: Some(package_params.clone()),
          wrap_mode: TextWrapMode::None,
          max_width: Some(text_width),
          overflow_marker: Some("...".to_string()),
          ..Default::default()
        },
      );
    }
  }

  fn draw_entry_simple(
    &self,
    context: &mut PackageListRenderContext<'_>,
    pos: &ScreensaverPackageLayout,
    entry: &PackageListEntry,
    y: u16,
    focused: bool,
  ) {
    let package_params = Self::package_rich_params(entry);
    let marker_x = pos.left_inner.x;
    let text_x = marker_x.saturating_add(1);
    let status_key = if entry.enabled {
      "screensaver_pack.list.status.on"
    } else {
      "screensaver_pack.list.status.off"
    };
    let status = context
      .i18n
      .get_runtime_text("screensaver_pack", status_key);
    let right_width = status.width().saturating_add(2).min(u16::MAX as usize) as u16;
    let right_x = pos
      .left_inner
      .x
      .saturating_add(pos.left_inner.width.saturating_sub(right_width));
    let text_width = right_x.saturating_sub(text_x).max(1);

    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: marker_x,
        y,
        text: if focused {
          "f%<fg:bright_cyan>▌</fg>".to_string()
        } else {
          " ".to_string()
        },
        ..Default::default()
      },
    );

    let title = if entry.debug {
      format!(
        "f%[<fg:bright_magenta>{}</fg>]{}",
        context
          .i18n
          .get_runtime_text("screensaver_pack", "screensaver_pack.list.debug"),
        entry.title
      )
    } else {
      entry.title.clone()
    };
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: text_x,
        y,
        text: title,
        params: Some(package_params),
        wrap_mode: TextWrapMode::None,
        max_width: Some(text_width),
        overflow_marker: Some("...".to_string()),
        ..Default::default()
      },
    );

    let status_color = if entry.enabled {
      "bright_green"
    } else {
      "bright_red"
    };
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: right_x,
        y,
        text: format!("f%[<fg:{}>{}</fg>]", status_color, status),
        max_width: Some(right_width),
        ..Default::default()
      },
    );
  }

  fn draw_icon_asset(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    asset: &PackageAsset,
    x: u16,
    y: u16,
    params: &RichTextParams,
  ) {
    if let PackageAsset::Image { path, mode } = asset
      && let Some(text) = self.image_cache.get_or_convert(
        context.package.snapshot_revision(),
        context.image,
        ImageConvertParams {
          image_path: path.clone(),
          mode: package_image_convert_mode(*mode),
          output_width: Some(8),
          output_height: Some(4),
          square_crop: true,
          scale: 1.0,
          cache: true,
          ..Default::default()
        },
      )
    {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x,
          y,
          text: text.to_string(),
          wrap_mode: TextWrapMode::Auto,
          max_width: Some(8),
          max_height: Some(4),
          ..Default::default()
        },
      );
      return;
    }

    let fallback = PackageAsset::default_icon();
    let lines = match asset {
      PackageAsset::Text { lines, .. } => lines,
      PackageAsset::Image { .. } => match &fallback {
        PackageAsset::Text { lines, .. } => lines,
        PackageAsset::Image { .. } => return,
      },
    };
    for (row, line) in lines.iter().take(4).enumerate() {
      if line.trim_start().starts_with("f%") {
        context.render.draw_host_text(
          context.canvas,
          &DrawTextParams {
            x,
            y: y.saturating_add(row as u16),
            text: Self::fit_asset_rich_line(line, false, 8, context.layout, Some(params)),
            params: Some(params.clone()),
            wrap_mode: TextWrapMode::None,
            max_width: Some(8),
            max_height: Some(1),
            ..Default::default()
          },
        );
      } else {
        context.canvas.host_styled_text(
          x,
          y.saturating_add(row as u16),
          line,
          TextStyle::default(),
        );
      }
    }
  }

  fn draw_right_panel(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    pos: &ScreensaverPackageLayout,
    scroll_y: u16,
  ) {
    context.render.draw_host_border_rect(
      context.canvas,
      pos.right_rect.x,
      pos.right_rect.y,
      pos.right_rect.width,
      pos.right_rect.height,
      &BorderStyle::Double,
      Some(TextColor::Terminal(TerminalColor::BrightBlack)),
      None,
      None,
      None,
    );
    self.draw_panel_title(
      context.render,
      context.canvas,
      pos.right_rect,
      &context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info"),
    );

    let page_entries = self.page_entries();
    let Some(entry) = page_entries.get(self.selected_index) else {
      let text = context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.no.info");
      let width = context
        .layout
        .get_text_width(&text, None)
        .min(pos.right_inner.width);
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos
            .right_inner
            .x
            .saturating_add(pos.right_inner.width.saturating_sub(width) / 2),
          y: pos
            .right_inner
            .y
            .saturating_add(pos.right_inner.height.saturating_sub(1) / 2),
          text: format!("f%<fg:rgb(85,87,83)>{}</fg>", text),
          max_width: Some(pos.right_inner.width),
          ..Default::default()
        },
      );
      return;
    };

    self.draw_info_content(context, entry, pos.right_inner, scroll_y);
  }

  fn draw_info_content(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    entry: &PackageListEntry,
    rect: Rect,
    scroll_y: u16,
  ) {
    let package_params = Self::package_rich_params(entry);
    let info_area = PackageInfoRenderArea { rect, scroll_y };
    let mut y = 0;
    self.draw_info_banner(context, &entry.banner, &package_params, info_area, y);
    y += 15;
    self.draw_info_center_text(context, info_area, y, &entry.title, Some(&package_params));
    y += 2;

    self.draw_info_subtitle(
      context,
      info_area,
      y,
      "screensaver_pack",
      "screensaver_pack.info.subtitle.base",
    );
    y += 1;
    self.draw_info_pair(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info.pack_name"),
      &entry.mod_id,
    );
    y += 1;
    self.draw_info_pair_rich_value(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info.author"),
      &entry.author,
      &package_params,
    );
    y += 1;
    self.draw_info_pair_rich_value(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info.version"),
      &entry.version,
      &package_params,
    );
    y += 2;

    self.draw_info_subtitle(
      context,
      info_area,
      y,
      "screensaver_pack",
      "screensaver_pack.info.subtitle.config",
    );
    y += 1;
    self.draw_info_status(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info.status"),
      context.i18n.get_runtime_text(
        "screensaver_pack",
        if entry.enabled {
          "screensaver_pack.info.status.on"
        } else {
          "screensaver_pack.info.status.off"
        },
      ),
      if entry.enabled {
        Self::style(TerminalColor::BrightGreen)
      } else {
        Self::style(TerminalColor::BrightRed)
      },
    );
    y += 1;
    self.draw_info_status(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info.debug"),
      context.i18n.get_runtime_text(
        "screensaver_pack",
        if entry.debug {
          "screensaver_pack.info.debug.on"
        } else {
          "screensaver_pack.info.debug.off"
        },
      ),
      if entry.debug {
        Self::style(TerminalColor::BrightMagenta)
      } else {
        Self::hint_style()
      },
    );
    y += 1;
    let (truecolor_key, truecolor_color) = if !entry.truecolor_required {
      ("screensaver_pack.info.truecolor.off", Self::hint_style())
    } else if context.truecolor_supported {
      (
        "screensaver_pack.info.truecolor.on.support",
        Self::style(TerminalColor::BrightGreen),
      )
    } else {
      (
        "screensaver_pack.info.truecolor.on.unsupport",
        Self::style(TerminalColor::BrightRed),
      )
    };
    self.draw_info_status(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text("screensaver_pack", "screensaver_pack.info.truecolor"),
      context
        .i18n
        .get_runtime_text("screensaver_pack", truecolor_key),
      truecolor_color,
    );
    y += 2;

    self.draw_info_subtitle(
      context,
      info_area,
      y,
      "screensaver_pack",
      "screensaver_pack.info.subtitle.description",
    );
    y += 1;
    let _ = context.render.draw_text_in_scroll_box(
      context.canvas,
      self.info_scroll,
      &DrawTextParams {
        x: 0,
        y,
        text: entry.description.clone(),
        params: Some(package_params),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(rect.width),
        ..Default::default()
      },
    );
  }

  fn draw_info_banner(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    asset: &PackageAsset,
    params: &RichTextParams,
    area: PackageInfoRenderArea,
    y: u16,
  ) {
    const BANNER_WIDTH: u16 = 60;
    const BANNER_HEIGHT: u16 = 14;

    let x = area.rect.width.saturating_sub(BANNER_WIDTH) / 2;
    if let PackageAsset::Image { path, mode } = asset
      && let Some(text) = self.image_cache.get_or_convert(
        context.package.snapshot_revision(),
        context.image,
        ImageConvertParams {
          image_path: path.clone(),
          mode: package_image_convert_mode(*mode),
          output_width: Some(BANNER_WIDTH as u32),
          output_height: Some(BANNER_HEIGHT as u32),
          square_crop: false,
          scale: 1.0,
          cache: true,
          ..Default::default()
        },
      )
    {
      let is_rich = text.starts_with("f%");
      for (row, line) in text.lines().take(BANNER_HEIGHT as usize).enumerate() {
        self.draw_info_rich_text(
          context,
          area,
          PackageInfoTextPosition {
            x,
            y: y.saturating_add(row as u16),
          },
          Self::fit_asset_rich_line(line, is_rich, BANNER_WIDTH, context.layout, Some(params)),
          Some(BANNER_WIDTH),
          Some(params),
        );
      }
      return;
    }

    let fallback = PackageAsset::default_banner();
    let lines = match asset {
      PackageAsset::Text { lines, .. } => lines,
      PackageAsset::Image { .. } => match &fallback {
        PackageAsset::Text { lines, .. } => lines,
        PackageAsset::Image { .. } => return,
      },
    };
    for (row, line) in lines.iter().take(BANNER_HEIGHT as usize).enumerate() {
      self.draw_info_rich_text(
        context,
        area,
        PackageInfoTextPosition {
          x,
          y: y.saturating_add(row as u16),
        },
        Self::fit_asset_rich_line(line, false, BANNER_WIDTH, context.layout, Some(params)),
        Some(BANNER_WIDTH),
        Some(params),
      );
    }
  }

  fn fit_asset_rich_line(
    line: &str,
    full_text_is_rich: bool,
    width: u16,
    layout: &LayoutService,
    params: Option<&RichTextParams>,
  ) -> String {
    let source = if full_text_is_rich && !line.starts_with("f%") {
      format!("f%{}", line)
    } else {
      line.to_string()
    };
    let Some(body) = source.trim_start().strip_prefix("f%") else {
      return source;
    };

    let body = body.trim_end();
    let rich_body = format!("f%{}", body);
    let text_width = layout.get_text_width(&rich_body, params).min(width);
    let padding = width.saturating_sub(text_width);
    let left = padding.saturating_add(1) / 2;
    let right = padding.saturating_sub(left);
    format!(
      "f%{}{}{}",
      " ".repeat(left as usize),
      body,
      " ".repeat(right as usize)
    )
  }

  fn draw_info_subtitle(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    y: u16,
    namespace: &str,
    key: &str,
  ) {
    self.draw_info_text(
      context,
      area,
      PackageInfoTextPosition { x: 0, y },
      &context.i18n.get_runtime_text(namespace, key),
      Self::style(TerminalColor::BrightYellow),
    );
  }

  fn draw_info_pair(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    y: u16,
    label: String,
    value: &str,
  ) {
    self.draw_info_text(
      context,
      area,
      PackageInfoTextPosition { x: 0, y },
      &label,
      Self::style(TerminalColor::BrightBlue),
    );
    self.draw_info_text(
      context,
      area,
      PackageInfoTextPosition {
        x: label.width().min(u16::MAX as usize) as u16,
        y,
      },
      value,
      TextStyle::default(),
    );
  }

  fn draw_info_pair_rich_value(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    y: u16,
    label: String,
    value: &str,
    params: &RichTextParams,
  ) {
    let x = label.width().min(u16::MAX as usize) as u16;
    self.draw_info_text(
      context,
      area,
      PackageInfoTextPosition { x: 0, y },
      &label,
      Self::style(TerminalColor::BrightBlue),
    );
    self.draw_info_rich_text(
      context,
      area,
      PackageInfoTextPosition { x, y },
      value.to_string(),
      Some(area.rect.width.saturating_sub(x)),
      Some(params),
    );
  }

  fn draw_info_status(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    y: u16,
    label: String,
    value: String,
    value_style: TextStyle,
  ) {
    self.draw_info_text(
      context,
      area,
      PackageInfoTextPosition { x: 0, y },
      &label,
      Self::style(TerminalColor::BrightBlue),
    );
    self.draw_info_text(
      context,
      area,
      PackageInfoTextPosition {
        x: label.width().min(u16::MAX as usize) as u16,
        y,
      },
      &value,
      value_style,
    );
  }

  fn draw_info_center_text(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    y: u16,
    text: &str,
    params: Option<&RichTextParams>,
  ) {
    let width = context.layout.get_text_width(text, params);
    let x = area.rect.width.saturating_sub(width.min(area.rect.width)) / 2;
    self.draw_info_rich_text(
      context,
      area,
      PackageInfoTextPosition { x, y },
      text.to_string(),
      Some(area.rect.width.saturating_sub(x)),
      params,
    );
  }

  fn draw_info_text(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    position: PackageInfoTextPosition,
    text: &str,
    style: TextStyle,
  ) {
    let Some(screen_y) = position.y.checked_sub(area.scroll_y) else {
      return;
    };
    if screen_y >= area.rect.height || position.x >= area.rect.width {
      return;
    }
    context.canvas.host_styled_text(
      area.rect.x.saturating_add(position.x),
      area.rect.y.saturating_add(screen_y),
      text,
      style,
    );
  }

  fn draw_info_rich_text(
    &self,
    context: &mut PackageListRenderContext<'_>,
    area: PackageInfoRenderArea,
    position: PackageInfoTextPosition,
    text: String,
    max_width: Option<u16>,
    params: Option<&RichTextParams>,
  ) {
    let Some(screen_y) = position.y.checked_sub(area.scroll_y) else {
      return;
    };
    if screen_y >= area.rect.height || position.x >= area.rect.width {
      return;
    }
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: area.rect.x.saturating_add(position.x),
        y: area.rect.y.saturating_add(screen_y),
        text,
        params: params.cloned(),
        wrap_mode: TextWrapMode::None,
        max_width,
        max_height: Some(1),
        ..Default::default()
      },
    );
  }

  fn style(color: TerminalColor) -> TextStyle {
    TextStyle {
      foreground: Some(TextColor::Terminal(color)),
      ..Default::default()
    }
  }

  fn hint_style() -> TextStyle {
    TextStyle {
      foreground: Some(TextColor::Rgb {
        r: 85,
        g: 87,
        b: 83,
      }),
      ..Default::default()
    }
  }

  fn draw_panel_title(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    rect: Rect,
    title: &str,
  ) {
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: rect.x.saturating_add(1),
        y: rect.y,
        text: format!("f%<fg:bright_magenta><b>{}</b></fg>", title),
        max_width: Some(rect.width.saturating_sub(2)),
        ..Default::default()
      },
    );
  }

  fn draw_sort_separator(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    i18n: &I18nService,
    pos: &ScreensaverPackageLayout,
  ) {
    if pos.left_rect.width < 2 {
      return;
    }
    let order = self.order_bar_text(i18n);
    let sort = self.sort_bar_text(i18n);
    let label = format!("[{}]{}", order, sort);
    let label_w = label
      .width()
      .min(pos.left_rect.width.saturating_sub(2) as usize);
    let line_w = pos.left_rect.width.saturating_sub(2 + label_w as u16) as usize;
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: pos.left_rect.x,
        y: pos.sort_bar_y,
        text: format!(
          "f%<fg:bright_black>╟[</fg><fg:bright_yellow>{}</fg><fg:bright_black>]</fg><fg:bright_green>{}</fg><fg:bright_black>{}╢</fg>",
          order,
          sort,
          "─".repeat(line_w)
        ),
        max_width: Some(pos.left_rect.width),
        ..Default::default()
      },
    );
  }

  fn draw_action_hint(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    i18n: &I18nService,
    text_input: &TextInputService,
    pos: &ScreensaverPackageLayout,
  ) {
    let params = RichTextParams::from_action_map(&Self::action_map(), "screensaver_pack.");
    for (index, line) in self
      .action_hint_lines(i18n, text_input, pos.left_rect.width + pos.right_rect.width)
      .iter()
      .enumerate()
    {
      let width = UnicodeWidthStr::width(
        RichTextService::new()
          .visible_text(line, Some(&params))
          .as_str(),
      ) as u16;
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: pos
            .hint_x
            .saturating_add((pos.left_rect.width + pos.right_rect.width).saturating_sub(width) / 2),
          y: pos.hint_y.saturating_add(index as u16),
          text: format!("f%<fg:rgb(85,87,83)>{}</fg>", line),
          params: Some(params.clone()),
          max_width: Some(pos.left_rect.width + pos.right_rect.width),
          ..Default::default()
        },
      );
    }
  }

  fn package_rich_params(entry: &PackageListEntry) -> RichTextParams {
    RichTextParams::from_key_action_maps(&entry.key_actions, &entry.key_default_actions)
  }

  fn package_visible_text(entry: &PackageListEntry, text: &str) -> String {
    RichTextService::new().visible_text(text, Some(&Self::package_rich_params(entry)))
  }

  fn focus_previous(&mut self) {
    let page_len = self.page_entries().len();
    if page_len == 0 {
      return;
    }
    if self.selected_index == 0 {
      self.selected_index = page_len.saturating_sub(1);
    } else {
      self.selected_index -= 1;
    }
  }

  fn focus_next(&mut self) {
    let page_len = self.page_entries().len();
    if page_len == 0 {
      return;
    }
    if self.selected_index >= page_len.saturating_sub(1) {
      self.selected_index = 0;
    } else {
      self.selected_index += 1;
    }
  }

  fn sync_selection_for_per_page(&mut self, per_page: usize) {
    let selected = self.selected_global_index();
    self.per_page = per_page;
    self.apply_global_selection(selected);
  }

  fn selected_global_index(&self) -> usize {
    if self.per_page == 0 {
      return 0;
    }
    (self.page.saturating_sub(1))
      .saturating_mul(self.per_page)
      .saturating_add(self.selected_index)
  }

  fn apply_global_selection(&mut self, index: usize) {
    let len = self.filtered_indices().len();
    if self.per_page == 0 || len == 0 {
      self.page = 1;
      self.selected_index = 0;
      return;
    }
    let index = index.min(len - 1);
    self.page = index / self.per_page + 1;
    self.selected_index = index % self.per_page;
  }

  fn selected_entry_id(&self) -> Option<crate::host_engine::services::PackageId> {
    self
      .page_entries()
      .get(self.selected_index)
      .map(|entry| entry.id.clone())
  }

  fn restore_selection(&mut self, selected_id: Option<crate::host_engine::services::PackageId>) {
    let Some(selected_id) = selected_id else {
      self
        .apply_global_selection(self.page.saturating_sub(1) * self.per_page + self.selected_index);
      return;
    };
    let entries = self.filtered_indices();
    let Some(index) = entries
      .iter()
      .position(|&idx| self.entries[idx].id == selected_id)
    else {
      self
        .apply_global_selection(self.page.saturating_sub(1) * self.per_page + self.selected_index);
      return;
    };
    self.apply_global_selection(index);
  }

  fn info_content_height(&self, layout: &LayoutService, width: u16) -> u16 {
    let page_entries = self.page_entries();
    let Some(entry) = page_entries.get(self.selected_index) else {
      return 1;
    };
    let description_lines = layout
      .get_draw_text_size(&DrawTextParams {
        text: entry.description.clone(),
        params: Some(Self::package_rich_params(entry)),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(width),
        ..Default::default()
      })
      .height
      .max(1);
    14 + 1 + 1 + 1 + 4 + 1 + 5 + 1 + 1 + description_lines
  }

  fn handle_hover(&mut self, id: HitAreaId) {
    if let Some(pos) = self.list_item_areas.iter().position(|a| *a == id) {
      self.selected_index = pos;
    }
  }

  fn flip_page(&mut self, delta: i32) {
    let total = self.total_pages();
    if delta > 0 && self.page < total {
      self.page += 1;
    } else if delta < 0 && self.page > 1 {
      self.page -= 1;
    }
    self.selected_index = 0;
  }

  fn total_pages(&self) -> usize {
    self.total_pages_for(self.per_page)
  }

  fn total_pages_for(&self, per_page: usize) -> usize {
    if per_page == 0 {
      return 1;
    }
    self.filtered_indices().len().div_ceil(per_page).max(1)
  }

  fn page_entries(&self) -> Vec<PackageListEntry> {
    if self.per_page == 0 {
      return vec![];
    }
    let start = (self.page.saturating_sub(1)).saturating_mul(self.per_page);
    self
      .filtered_indices()
      .iter()
      .skip(start)
      .take(self.per_page)
      .map(|&index| self.entries[index].clone())
      .collect()
  }

  fn filtered_indices(&self) -> std::rc::Rc<[usize]> {
    super::super::super::ListOrder::resolve(
      &self.order_cache,
      &self.search_text,
      self.sort_field,
      self.ascending,
      || {
        let query = self.search_text.trim().to_lowercase();
        let mut indices = self
          .entries
          .iter()
          .enumerate()
          .filter(|(_, entry)| {
            query.is_empty()
              || Self::package_visible_text(entry, &entry.title)
                .to_lowercase()
                .contains(&query)
          })
          .map(|(index, _)| index)
          .collect::<Vec<_>>();
        indices.sort_by(|&a, &b| self.compare_entries(&self.entries[a], &self.entries[b]));
        indices
      },
    )
  }

  fn compare_entries(&self, a: &PackageListEntry, b: &PackageListEntry) -> Ordering {
    self
      .sort_value(a)
      .cmp(&self.sort_value(b))
      .then(
        Self::package_visible_text(a, &a.title)
          .width()
          .cmp(&Self::package_visible_text(b, &b.title).width()),
      )
      .then(Self::package_visible_text(a, &a.title).cmp(&Self::package_visible_text(b, &b.title)))
      .then(a.mod_id.width().cmp(&b.mod_id.width()))
      .then(a.mod_id.cmp(&b.mod_id))
  }

  fn sort_value(&self, entry: &PackageListEntry) -> String {
    match self.sort_field {
      ScreensaverSortField::Title => Self::package_visible_text(entry, &entry.title),
      ScreensaverSortField::Author => Self::package_visible_text(entry, &entry.author),
      ScreensaverSortField::Status => format!("{}", entry.enabled),
      ScreensaverSortField::Debug => format!("{}", entry.debug),
    }
  }

  fn sync_entries(
    &mut self,
    mut entries: Vec<PackageListEntry>,
    storage: &StorageService,
    log: &mut LogService,
  ) {
    let profile = storage.read_package_state_or_default(log);
    for entry in &mut entries {
      if let Some(state) = profile.screensaver(&entry.id) {
        entry.enabled = state.enabled;
        entry.debug = state.debug;
      } else {
        entry.enabled = profile.defaults.enabled;
        entry.debug = profile.defaults.debug;
      }
    }
    let selected = self.selected_entry_id();
    self.order_cache.get_mut().take();
    if self
      .entries
      .iter()
      .map(|entry| &entry.id)
      .eq(entries.iter().map(|entry| &entry.id))
    {
      self.entries = entries;
      self.restore_selection(selected);
      return;
    }
    self.entries = entries;
    self.restore_selection(selected);
    self.needs_rebuild_areas = true;
  }

  fn selected_entry_state<T>(&self, f: impl FnOnce(&PackageListEntry) -> T) -> Option<T> {
    self.page_entries().get(self.selected_index).map(f)
  }

  fn update_entry(&mut self, mod_id: &str, f: impl Fn(&mut PackageListEntry)) {
    let selected = self.selected_entry_id();
    for entry in &mut self.entries {
      if entry.mod_id == mod_id {
        f(entry);
      }
    }
    self.order_cache.get_mut().take();
    self.restore_selection(selected);
    self.needs_rebuild_areas = true;
  }

  fn toggle_order(&mut self) {
    let selected = self.selected_entry_id();
    self.ascending = !self.ascending;
    self.restore_selection(selected);
    self.needs_rebuild_areas = true;
  }

  fn next_sort_field(&mut self) {
    let selected = self.selected_entry_id();
    self.sort_field = self.sort_field.next();
    self.restore_selection(selected);
    self.needs_rebuild_areas = true;
  }

  fn toggle_list_style(&mut self) {
    self.simple_list = !self.simple_list;
    self.needs_rebuild_areas = true;
  }

  fn order_bar_text(&self, i18n: &I18nService) -> String {
    i18n.get_runtime_text(
      "screensaver_pack",
      if self.ascending {
        "screensaver_pack.list.order.ascending"
      } else {
        "screensaver_pack.list.order.descending"
      },
    )
  }

  fn sort_bar_text(&self, i18n: &I18nService) -> String {
    i18n.get_runtime_text("screensaver_pack", self.sort_field.key())
  }

  fn rebuild_list_areas(&mut self, hit_area: &HitAreaService) {
    for area_id in self.list_item_areas.drain(..) {
      hit_area.remove(&mut self.objects, area_id);
    }
    let count = self.page_entries().len();
    for _ in 0..count {
      let id = hit_area.create(&mut self.objects, HitAreaOptions::default());
      self.list_item_areas.push(id);
    }
  }

  fn action_hint_lines(
    &self,
    i18n: &I18nService,
    text_input: &TextInputService,
    max_width: u16,
  ) -> Vec<String> {
    let params = RichTextParams::from_action_map(&Self::action_map(), "screensaver_pack.");
    let rich = RichTextService::new();
    let keys = if text_input.is_focused(&self.objects, self.search_input) {
      vec!["screensaver_pack.action.search.back"]
    } else if text_input.is_focused(&self.objects, self.jump_input) {
      vec![
        "screensaver_pack.action.jump.back",
        "screensaver_pack.action.jump.confirm",
      ]
    } else {
      let debug_key = if self
        .page_entries()
        .get(self.selected_index)
        .is_some_and(|entry| entry.debug)
      {
        "screensaver_pack.action.debug.on"
      } else {
        "screensaver_pack.action.debug.off"
      };
      vec![
        "screensaver_pack.action.select",
        "screensaver_pack.action.flip",
        "screensaver_pack.action.scroll",
        "screensaver_pack.action.confirm",
        "screensaver_pack.action.list.back",
        debug_key,
        "screensaver_pack.action.list.detail2simple",
        "screensaver_pack.action.list.search",
        "screensaver_pack.action.list.order",
        "screensaver_pack.action.list.sort",
        "screensaver_pack.action.list.jump",
      ]
    };
    let items = keys
      .iter()
      .map(|key| i18n.get_runtime_text("screensaver_pack", key));

    let mut lines = vec![String::new()];
    let mut current_width = 0usize;
    let limit = max_width as usize;
    for item in items {
      let item_w = UnicodeWidthStr::width(rich.visible_text(&item, Some(&params)).as_str());
      let gap = usize::from(current_width > 0) * 2;
      if current_width > 0 && current_width.saturating_add(gap).saturating_add(item_w) > limit {
        lines.push(String::new());
        current_width = 0;
      }
      let last = lines.len() - 1;
      if !lines[last].is_empty() {
        lines[last].push_str("  ");
        current_width += 2;
      }
      lines[last].push_str(&item);
      current_width += item_w;
    }
    lines
  }
}
