//! Mods page state, user commands, shared package-manager core, and terminal-cell presentation.

use std::cmp::Ordering;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use unicode_width::UnicodeWidthStr;

use crate::host_engine::services::text_layout::TextWrapMode;
use crate::host_engine::services::{
  ActionMapEntry, BorderStyle, CanvasService, DrawTextParams, HitAreaEvent, HitAreaId,
  HitAreaOptions, HitAreaService, I18nService, ImageConvertMode, ImageConvertParams, ImageService,
  KeyState, LayoutService, LogService, MouseButton, Overflow, PackageAsset, PackageId,
  PackageImageMode, PackageListEntry, PackageService, Rect, RenderService, RichTextParams,
  RichTextService, RuntimeObjectPool, RuntimeObjectPoolOwner, ScrollBoxId, ScrollBoxOptions,
  ScrollBoxService, ScrollbarPolicy, ScrollbarVisibility, StorageService, TerminalColor, TextAlign,
  TextColor, TextInputCursorShape, TextInputEvent, TextInputId, TextInputMode, TextInputOptions,
  TextInputRenderParams, TextInputService, TextStyle, UiEvent, UiObjectPool, UiObjectPoolOwner,
};

pub mod game;
pub mod screensaver;

const MODS_MENU_LEN: usize = 2;

const MENU_KEYS: &[&str] = &["mods.game", "mods.screensaver"];

/// Resolved geometry and positions used to display mods.
pub(crate) struct ModsLayout {
  title_x: u16,
  title_y: u16,
  menu_item_rects: [Rect; MODS_MENU_LEN],
  hint_x: u16,
  hint_y: u16,
}

/// The services and view state needed to draw package list.
///
/// # Fields
///
/// * `render` - The &'a mut render service instance used by this owner.
/// * `canvas` - The &'a mut canvas service instance used by this owner.
/// * `layout` - The &'a layout service instance used by this owner.
/// * `i18n` - The &'a i18n service instance used by this owner.
/// * `hit_area` - The &'a hit area service instance used by this owner.
/// * `text_input` - The &'a text input service instance used by this owner.
/// * `scroll_box` - The &'a scroll box service instance used by this owner.
/// * `package` - The &'a package service instance used by this owner.
/// * `storage` - The &'a storage service instance used by this owner.
/// * `log` - The &'a mut log service instance used by this owner.
/// * `image` - The &'a mut image service instance used by this owner.
/// * `mouse_supported` - The mouse supported.
/// * `truecolor_supported` - The truecolor supported.
pub(crate) struct PackageListRenderContext<'a> {
  /// The &'a mut render service instance used by this owner.
  pub(crate) render: &'a mut RenderService,
  /// The &'a mut canvas service instance used by this owner.
  pub(crate) canvas: &'a mut CanvasService,
  /// The &'a layout service instance used by this owner.
  pub(crate) layout: &'a LayoutService,
  /// The &'a i18n service instance used by this owner.
  pub(crate) i18n: &'a I18nService,
  /// The &'a hit area service instance used by this owner.
  pub(crate) hit_area: &'a HitAreaService,
  /// The &'a text input service instance used by this owner.
  pub(crate) text_input: &'a TextInputService,
  /// The &'a scroll box service instance used by this owner.
  pub(crate) scroll_box: &'a ScrollBoxService,
  /// The &'a package service instance used by this owner.
  pub(crate) package: &'a PackageService,
  /// The &'a storage service instance used by this owner.
  pub(crate) storage: &'a StorageService,
  /// The &'a mut log service instance used by this owner.
  pub(crate) log: &'a mut LogService,
  /// The &'a mut image service instance used by this owner.
  pub(crate) image: &'a mut ImageService,
  /// The mouse supported.
  pub(crate) mouse_supported: bool,
  /// The truecolor supported.
  pub(crate) truecolor_supported: bool,
}

const MAX_PACKAGE_IMAGE_CACHE_ENTRIES: usize = 64;

fn package_image_convert_mode(mode: PackageImageMode) -> ImageConvertMode {
  match mode {
    PackageImageMode::HalfBlock => ImageConvertMode::HalfBlock,
    PackageImageMode::MixBlock => ImageConvertMode::MixBlock,
  }
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct PackageImageCacheKey {
  image_path: String,
  mode: ImageConvertMode,
  background: [u8; 3],
  output_width: Option<u32>,
  output_height: Option<u32>,
  crop_x: i32,
  crop_y: i32,
  crop_width: Option<u32>,
  crop_height: Option<u32>,
  square_crop: bool,
  scale_bits: u64,
  anti_alias_bits: u64,
}

impl PackageImageCacheKey {
  fn from_params(params: &ImageConvertParams) -> Self {
    Self {
      image_path: params.image_path.clone(),
      mode: params.mode,
      background: params.background,
      output_width: params.output_width,
      output_height: params.output_height,
      crop_x: params.crop_x,
      crop_y: params.crop_y,
      crop_width: params.crop_width,
      crop_height: params.crop_height,
      square_crop: params.square_crop,
      scale_bits: params.scale.to_bits(),
      anti_alias_bits: params.anti_alias.to_bits(),
    }
  }
}

/// The package image cache representation used by this module.
#[derive(Default)]
pub(crate) struct PackageImageCache {
  snapshot_revision: Option<u64>,
  rendered: HashMap<PackageImageCacheKey, Option<Arc<str>>>,
  insertion_order: VecDeque<PackageImageCacheKey>,
}

impl PackageImageCache {
  fn get_or_convert(
    &mut self,
    snapshot_revision: u64,
    image_service: &mut ImageService,
    params: ImageConvertParams,
  ) -> Option<Arc<str>> {
    if self.snapshot_revision != Some(snapshot_revision) {
      self.rendered.clear();
      self.insertion_order.clear();
      self.snapshot_revision = Some(snapshot_revision);
    }

    let key = PackageImageCacheKey::from_params(&params);
    if let Some(cached) = self.rendered.get(&key) {
      return cached.clone();
    }

    let rendered = image_service.convert(params).ok().map(Arc::<str>::from);
    if self.rendered.len() == MAX_PACKAGE_IMAGE_CACHE_ENTRIES
      && let Some(oldest) = self.insertion_order.pop_front()
    {
      self.rendered.remove(&oldest);
    }
    self.insertion_order.push_back(key.clone());
    self.rendered.insert(key, rendered.clone());
    rendered
  }
}

/// The package info render area representation used by this module.
///
/// # Fields
///
/// * `rect` - The rectangular region in terminal cells.
/// * `scroll_y` - The content offset from the viewport origin in terminal rows.
#[derive(Clone, Copy)]
pub(crate) struct PackageInfoRenderArea {
  /// The rectangular region in terminal cells.
  pub(crate) rect: Rect,
  /// The content offset from the viewport origin in terminal rows.
  pub(crate) scroll_y: u16,
}

/// The package info text position representation used by this module.
///
/// # Fields
///
/// * `x` - The horizontal coordinate in terminal cells.
/// * `y` - The vertical coordinate in terminal cells.
#[derive(Clone, Copy)]
pub(crate) struct PackageInfoTextPosition {
  /// The horizontal coordinate in terminal cells.
  pub(crate) x: u16,
  /// The vertical coordinate in terminal cells.
  pub(crate) y: u16,
}

/// The state and owned widgets of the mods view.
pub struct ModsUi {
  selected_index: usize,
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  back_area: HitAreaId,
  menu_areas: [HitAreaId; MODS_MENU_LEN],
}

impl UiObjectPoolOwner for ModsUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for ModsUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

/// An application request produced by mods interactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModsCommand {
  /// A request to open game.
  OpenGame,
  /// A request to open screensaver.
  OpenScreensaver,
  /// A request to back.
  Back,
}

impl ModsUi {
  /// Create the mods view and allocate its owned UI objects.
  pub fn init(hit_area: &HitAreaService) -> Self {
    let mut objects = UiObjectPool::new();
    Self {
      selected_index: 0,
      back_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      menu_areas: std::array::from_fn(|_| hit_area.create(&mut objects, HitAreaOptions::default())),
      objects,
      runtime_objects: RuntimeObjectPool::new(),
    }
  }

  /// Return the shortcuts currently enabled by the mods view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: "mods.focus_game".to_string(),
        description: "Focus game pack option".to_string(),
        keys: vec![vec!["1".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "mods.focus_screensaver".to_string(),
        description: "Focus screensaver pack option".to_string(),
        keys: vec![vec!["2".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "mods.focus_up".to_string(),
        description: "Focus previous option".to_string(),
        keys: vec![vec!["up".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "mods.focus_down".to_string(),
        description: "Focus next option".to_string(),
        keys: vec![vec!["down".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "mods.confirm".to_string(),
        description: "Confirm selected option".to_string(),
        keys: vec![vec!["enter".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "mods.back".to_string(),
        description: "Go back to settings".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
    ]
  }

  /// Interpret a mods UI event and return the requested application command.
  pub fn handle_event(&mut self, event: &UiEvent) -> Option<ModsCommand> {
    match event {
      UiEvent::HitArea(HitAreaEvent::HoverEnter { id, .. }) => {
        self.selected_index = self.menu_areas.iter().position(|area| area == id)?;
        None
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) => {
        self.selected_index = self.menu_areas.iter().position(|area| area == id)?;
        Some(self.confirm_selected())
      }
      UiEvent::HitArea(HitAreaEvent::Press {
        button: MouseButton::Right,
        ..
      }) => Some(ModsCommand::Back),
      UiEvent::Action(event) if event.state == KeyState::Pressed => match event.action.as_str() {
        "mods.focus_game" => {
          self.selected_index = 0;
          None
        }
        "mods.focus_screensaver" => {
          self.selected_index = 1;
          None
        }
        "mods.focus_up" => {
          self.focus_previous();
          None
        }
        "mods.focus_down" => {
          self.focus_next();
          None
        }
        "mods.confirm" => Some(self.confirm_selected()),
        "mods.back" => Some(ModsCommand::Back),
        _ => None,
      },
      _ => None,
    }
  }

  /// Advance the mods view's transient state for this host frame.
  pub fn update(&mut self, dt: Duration) -> Option<ModsCommand> {
    let _ = dt;
    None
  }

  /// Draw the mods view and register interaction regions in its assigned surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `hit_area` - The hit area.
  pub fn render(
    &mut self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    layout: &LayoutService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
  ) {
    let positions = self.compute_positions(layout, i18n);
    self.draw_content(render, canvas, &positions, i18n);
    let viewport = layout.developer_viewport_rect();
    hit_area.render_host(&mut self.objects, self.back_area, viewport, canvas);
    for (id, rect) in self.menu_areas.into_iter().zip(positions.menu_item_rects) {
      hit_area.render_host(&mut self.objects, id, rect, canvas);
    }
  }

  /// Resolve the mods view's terminal-cell layout from its available dimensions.
  pub fn compute_positions(&self, layout: &LayoutService, i18n: &I18nService) -> ModsLayout {
    let params = self.build_key_params();
    let viewport = layout.developer_viewport_rect();
    let title = i18n.get_runtime_text("mods", "mods.title");
    let title_w = layout.get_text_width(&title, None);
    let title_x =
      viewport
        .x
        .saturating_add(layout.resolve_x(LayoutService::ALIGN_CENTER, title_w, 0));
    let title_y = viewport.y.saturating_add(1);
    let menu_items = self.menu_items(i18n);
    let menu_item_widths: [u16; MODS_MENU_LEN] =
      std::array::from_fn(|i| layout.get_text_width(&menu_items[i], None));
    let menu_item_xs: [u16; MODS_MENU_LEN] = std::array::from_fn(|i| {
      viewport.x.saturating_add(layout.resolve_x(
        LayoutService::ALIGN_CENTER,
        menu_item_widths[i],
        0,
      ))
    });
    let menu_height = MODS_MENU_LEN as u16;
    let hint = format!(
      "f%<fg:bright_black>{}  {}  {}  {}</fg>",
      i18n.get_runtime_text("mods", "mods.action.focus"),
      i18n.get_runtime_text("mods", "mods.action.select"),
      i18n.get_runtime_text("mods", "mods.action.confirm"),
      i18n.get_runtime_text("mods", "mods.action.back"),
    );
    let hint_w = layout.get_text_width(&hint, Some(&params));
    let hint_x =
      viewport
        .x
        .saturating_add(layout.resolve_x(LayoutService::ALIGN_CENTER, hint_w, 0));
    let hint_y = viewport
      .y
      .saturating_add(layout.developer_height().saturating_sub(1));
    let available = hint_y.saturating_sub(title_y).saturating_sub(1);
    let menu_y = if available > menu_height {
      title_y
        .saturating_add(1)
        .saturating_add((available - menu_height) / 2)
    } else {
      title_y.saturating_add(1)
    };

    let menu_item_rects: [Rect; MODS_MENU_LEN] = std::array::from_fn(|i| Rect {
      x: menu_item_xs[i],
      y: menu_y.saturating_add(i as u16),
      width: menu_item_widths[i],
      height: 1,
    });

    ModsLayout {
      title_x,
      title_y,
      menu_item_rects,
      hint_x,
      hint_y,
    }
  }

  fn focus_previous(&mut self) {
    if self.selected_index == 0 {
      self.selected_index = MODS_MENU_LEN - 1;
    } else {
      self.selected_index -= 1;
    }
  }

  fn focus_next(&mut self) {
    self.selected_index = (self.selected_index + 1) % MODS_MENU_LEN;
  }

  fn confirm_selected(&self) -> ModsCommand {
    match self.selected_index {
      0 => ModsCommand::OpenGame,
      _ => ModsCommand::OpenScreensaver,
    }
  }

  fn menu_items(&self, i18n: &I18nService) -> [String; MODS_MENU_LEN] {
    std::array::from_fn(|i| {
      let label = i18n.get_runtime_text("mods", MENU_KEYS[i]);
      if i == self.selected_index {
        format!("f%<fg:bright_cyan>❯ {} ❮</fg>", label)
      } else {
        label
      }
    })
  }

  fn build_key_params(&self) -> RichTextParams {
    let base = RichTextParams::from_action_map(&Self::action_map(), "mods.");

    let mut key_actions = base.key_actions;
    let aliases: &[(&str, &str)] = &[
      ("settings.focus_game", "mods.focus_game"),
      ("settings.screensaver", "mods.focus_screensaver"),
      ("settings.focus_up", "mods.focus_up"),
      ("settings.focus_down", "mods.focus_down"),
      ("settings.confirm", "mods.confirm"),
      ("settings.back", "mods.back"),
    ];
    for &(alias, action) in aliases {
      if let Some(keys) = key_actions.get(action) {
        key_actions.insert(alias.to_string(), keys.clone());
      }
    }
    RichTextParams {
      values: HashMap::new(),
      key_default_actions: key_actions.clone(),
      key_actions,
    }
  }

  fn draw_content(
    &self,
    render: &mut RenderService,
    canvas: &mut CanvasService,
    positions: &ModsLayout,
    i18n: &I18nService,
  ) {
    let title = i18n.get_runtime_text("mods", "mods.title");
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: positions.title_x,
        y: positions.title_y,
        text: format!("f%<fg:bright_magenta>{}</fg>", title),
        bold: true,
        ..Default::default()
      },
    );
    let menu_items = self.menu_items(i18n);
    for (i, item) in menu_items.iter().enumerate() {
      render.draw_host_text(
        canvas,
        &DrawTextParams {
          x: positions.menu_item_rects[i].x,
          y: positions.menu_item_rects[i].y,
          text: item.clone(),
          ..Default::default()
        },
      );
    }
    let params = self.build_key_params();
    let hint = format!(
      "f%<fg:rgb(85,87,83)>{}  {}  {}  {}</fg>",
      i18n.get_runtime_text("mods", "mods.action.focus"),
      i18n.get_runtime_text("mods", "mods.action.select"),
      i18n.get_runtime_text("mods", "mods.action.confirm"),
      i18n.get_runtime_text("mods", "mods.action.back"),
    );
    render.draw_host_text(
      canvas,
      &DrawTextParams {
        x: positions.hint_x,
        y: positions.hint_y,
        text: hint,
        params: Some(params),
        ..Default::default()
      },
    );
  }
}

/// Package category distinguishing game and screensaver management pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PackageManagerKind {
  /// Mod game package manager (`game_pack`).
  Game,
  /// Mod screensaver package manager (`screensaver_pack`).
  Screensaver,
}

impl PackageManagerKind {
  const fn ns(self) -> &'static str {
    match self {
      Self::Game => "game_pack",
      Self::Screensaver => "screensaver_pack",
    }
  }

  const fn prefix(self) -> &'static str {
    match self {
      Self::Game => "game_pack.",
      Self::Screensaver => "screensaver_pack.",
    }
  }

  const fn scroll_box_expect(self) -> &'static str {
    match self {
      Self::Game => "failed to create game info scroll box",
      Self::Screensaver => "failed to create screensaver info scroll box",
    }
  }

  const fn shows_mouse_and_language(self) -> bool {
    matches!(self, Self::Game)
  }

  fn key(self, suffix: &str) -> String {
    format!("{}.{suffix}", self.ns())
  }
}

/// Shared sort fields supported by both package manager pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PackageSortField {
  Title,
  Author,
  Status,
  Debug,
}

impl PackageSortField {
  fn next(self) -> Self {
    match self {
      Self::Title => Self::Author,
      Self::Author => Self::Status,
      Self::Status => Self::Debug,
      Self::Debug => Self::Title,
    }
  }

  fn suffix(self) -> &'static str {
    match self {
      Self::Title => "list.sort.title",
      Self::Author => "list.sort.author",
      Self::Status => "list.sort.status",
      Self::Debug => "list.sort.debug",
    }
  }
}

/// Shared interaction commands produced by [`PackageManagerCore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PackageManagerCommand {
  Back,
  FocusSearch,
  BlurSearch,
  FocusJump,
  BlurJump,
  ScrollInfoUp,
  ScrollInfoDown,
  SubmitJump(String),
  ToggleEnabled,
  ToggleDebug,
}

/// Resolved geometry and positions shared by game and screensaver package manager views.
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
pub(crate) struct PackageManagerLayout {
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

/// Shared search, sort, pagination, selection, and detail-panel core for mod package managers.
pub(super) struct PackageManagerCore {
  kind: PackageManagerKind,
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
  selected_id: Option<PackageId>,
  last_rendered_selected_id: Option<PackageId>,
  page: usize,
  per_page: usize,
  ascending: bool,
  sort_field: PackageSortField,
  revision: Option<(u64, u64, u64, u64)>,
  order_cache: std::cell::RefCell<Option<super::super::ListOrder<PackageSortField>>>,
  entries: Vec<PackageListEntry>,
  search_text: String,
  jump_text: String,
  simple_list: bool,
  needs_rebuild_areas: bool,
  image_cache: PackageImageCache,
}

impl PackageManagerCore {
  pub(super) fn init(
    kind: PackageManagerKind,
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
      .unwrap_or_else(|| panic!("{}", kind.scroll_box_expect()));

    let page_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let flip_forward_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let flip_backward_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let order_area = hit_area.create(&mut objects, HitAreaOptions::default());
    let sort_area = hit_area.create(&mut objects, HitAreaOptions::default());

    Self {
      kind,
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
      selected_id: None,
      last_rendered_selected_id: None,
      page: 1,
      per_page: 1,
      ascending: true,
      sort_field: PackageSortField::Title,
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

  pub(super) fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  pub(super) fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }

  pub(super) fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  pub(super) fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }

  pub(super) fn action_map(kind: PackageManagerKind) -> Vec<ActionMapEntry> {
    let ns = kind.ns();
    let specs: &[(&str, &str, &str)] = &[
      ("flip_forward", "Previous list page", "q"),
      ("flip_backward", "Next list page", "e"),
      ("scroll_up", "Scroll info up", "w"),
      ("scroll_down", "Scroll info down", "s"),
      ("focus_up", "Focus previous item", "up"),
      ("focus_down", "Focus next item", "down"),
      ("confirm", "Toggle selection", "enter"),
      ("list.back", "Go back to mods menu", "esc"),
      ("debug", "Toggle debug mode", "n"),
      ("list", "Toggle list style", "l"),
      ("search", "Search", "c"),
      ("order", "Toggle order", "z"),
      ("sort", "Toggle sort", "x"),
      ("jump", "Jump to page", "j"),
    ];
    specs
      .iter()
      .map(|&(suffix, description, key)| ActionMapEntry {
        action: format!("{ns}.{suffix}"),
        description: description.to_string(),
        keys: vec![vec![key.to_string()]],
        priority: 0,
      })
      .collect()
  }

  pub(super) fn handle_event(&mut self, event: &UiEvent) -> Option<PackageManagerCommand> {
    match event {
      UiEvent::HitArea(HitAreaEvent::HoverEnter { id, .. }) => {
        self.handle_hover(*id);
        None
      }
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == self.search_input => {
        Some(PackageManagerCommand::FocusSearch)
      }
      UiEvent::TextInput(TextInputEvent::PressedOutside { id, .. }) if *id == self.search_input => {
        Some(PackageManagerCommand::BlurSearch)
      }
      UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.search_input => {
        Some(PackageManagerCommand::BlurSearch)
      }
      UiEvent::TextInput(TextInputEvent::Submit { id, .. }) if *id == self.search_input => {
        Some(PackageManagerCommand::BlurSearch)
      }
      UiEvent::TextInput(TextInputEvent::Changed { id, value }) if *id == self.search_input => {
        self.search_text = value.clone();
        self.page = 1;
        self.selected_index = 0;
        self.selected_id = self.current_selected_entry_id();
        self.needs_rebuild_areas = true;
        None
      }
      UiEvent::TextInput(TextInputEvent::Pressed { id, .. }) if *id == self.jump_input => {
        (!self.filtered_indices().is_empty()).then_some(PackageManagerCommand::FocusJump)
      }
      UiEvent::TextInput(TextInputEvent::PressedOutside { id, .. }) if *id == self.jump_input => {
        Some(PackageManagerCommand::BlurJump)
      }
      UiEvent::TextInput(TextInputEvent::Cancel { id, .. }) if *id == self.jump_input => {
        Some(PackageManagerCommand::BlurJump)
      }
      UiEvent::TextInput(TextInputEvent::Submit { id, value }) if *id == self.jump_input => {
        Some(PackageManagerCommand::SubmitJump(value.clone()))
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
          if self.flip_page(-1) {
            self.needs_rebuild_areas = true;
          }
          return None;
        }
        if *id == self.flip_backward_area {
          if self.flip_page(1) {
            self.needs_rebuild_areas = true;
          }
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
        if let Some(pos) = self.list_item_areas.iter().position(|area| area == id)
          && pos < self.page_entries().len()
        {
          self.selected_index = pos;
          self.selected_id = self.current_selected_entry_id();
        }
        None
      }
      UiEvent::HitArea(HitAreaEvent::Click {
        button: MouseButton::Right,
        ..
      }) => Some(PackageManagerCommand::Back),
      UiEvent::Action(event) if event.state == KeyState::Pressed => {
        let suffix = event.action.strip_prefix(self.kind.prefix())?;
        let has_selected = self.current_selected_entry_id().is_some();
        match suffix {
          "focus_up" => {
            self.focus_previous();
            None
          }
          "focus_down" => {
            self.focus_next();
            None
          }
          "flip_forward" => {
            if self.flip_page(-1) {
              self.needs_rebuild_areas = true;
            }
            None
          }
          "flip_backward" => {
            if self.flip_page(1) {
              self.needs_rebuild_areas = true;
            }
            None
          }
          "search" => Some(PackageManagerCommand::FocusSearch),
          "jump" => has_selected.then_some(PackageManagerCommand::FocusJump),
          "order" => {
            self.toggle_order();
            None
          }
          "sort" => {
            self.next_sort_field();
            None
          }
          "scroll_up" => has_selected.then_some(PackageManagerCommand::ScrollInfoUp),
          "scroll_down" => has_selected.then_some(PackageManagerCommand::ScrollInfoDown),
          "list" => {
            self.toggle_list_style();
            None
          }
          "confirm" => has_selected.then_some(PackageManagerCommand::ToggleEnabled),
          "debug" => has_selected.then_some(PackageManagerCommand::ToggleDebug),
          "list.back" => Some(PackageManagerCommand::Back),
          _ => None,
        }
      }
      _ => None,
    }
  }

  pub(super) fn focus_search(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.focus(&mut self.objects, self.search_input);
  }

  pub(super) fn blur_search(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.blur(&mut self.objects);
  }

  pub(super) fn focus_jump(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.set_text(&mut self.objects, self.jump_input, self.page.to_string());
    self.jump_text = self.page.to_string();
    let _ = text_input.focus(&mut self.objects, self.jump_input);
  }

  pub(super) fn blur_jump(&mut self, text_input: &mut TextInputService) {
    let _ = text_input.set_text(&mut self.objects, self.jump_input, self.page.to_string());
    self.jump_text = self.page.to_string();
    let _ = text_input.blur(&mut self.objects);
  }

  pub(super) fn submit_jump(&mut self, text_input: &mut TextInputService, value: String) {
    if let Ok(page) = value.trim().parse::<usize>() {
      let target = page.clamp(1, self.total_pages());
      if target != self.page {
        self.page = target;
        self.selected_index = 0;
        self.selected_id = self.current_selected_entry_id();
        self.needs_rebuild_areas = true;
      }
    }
    let _ = text_input.set_text(&mut self.objects, self.jump_input, self.page.to_string());
    self.jump_text = self.page.to_string();
    let _ = text_input.blur(&mut self.objects);
  }

  pub(super) fn toggle_selected_enabled(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
  ) -> bool {
    let Some((package_id, enabled)) =
      self.selected_entry_state(|entry| (entry.id.clone(), !entry.enabled))
    else {
      return true;
    };
    let persisted = match self.kind {
      PackageManagerKind::Game => {
        storage.update_game_package_state(&package_id, log, |state| state.enabled = enabled)
      }
      PackageManagerKind::Screensaver => {
        storage.update_screensaver_package_state(&package_id, log, |state| {
          state.enabled = enabled;
          if enabled {
            // Re-enabling a package restores visibility but does not add it to the in-game
            // screensaver rotation.
            state.playlist_enabled = false;
            state.order = None;
          }
        })
      }
    };
    if persisted.is_err() {
      return false;
    }
    self.update_entry(&package_id, |entry| entry.enabled = enabled);
    true
  }

  pub(super) fn toggle_selected_debug(
    &mut self,
    storage: &StorageService,
    log: &mut LogService,
  ) -> bool {
    let Some((package_id, debug)) =
      self.selected_entry_state(|entry| (entry.id.clone(), !entry.debug))
    else {
      return true;
    };
    let persisted = match self.kind {
      PackageManagerKind::Game => {
        storage.update_game_package_state(&package_id, log, |state| state.debug = debug)
      }
      PackageManagerKind::Screensaver => {
        storage.update_screensaver_package_state(&package_id, log, |state| state.debug = debug)
      }
    };
    if persisted.is_err() {
      return false;
    }
    self.update_entry(&package_id, |entry| entry.debug = debug);
    true
  }

  pub(super) fn scroll_info(
    &mut self,
    scroll_box: &ScrollBoxService,
    layout: &LayoutService,
    lines: i32,
  ) {
    let _ = scroll_box.scroll_by(&mut self.objects, self.info_scroll, 0, lines, layout);
  }

  pub(super) fn render(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
  ) -> Option<(u16, u16)> {
    let revision = (
      context.package.snapshot_revision(),
      context.package.bindings_revision(),
      context.storage.package_revision(),
      context.storage.save_revision(),
    );
    if self.revision != Some(revision) {
      self.revision = Some(revision);
      let entries = match self.kind {
        PackageManagerKind::Game => context.package.mod_games(),
        PackageManagerKind::Screensaver => context.package.mod_screensavers(),
      };
      self.sync_entries(entries, context.storage, context.log);
    }
    let positions = self.compute_positions(context.layout, context.i18n, context.text_input);

    self.sync_selection_for_per_page(positions.visible_items);
    let current_selected = self.current_selected_entry_id();
    if current_selected != self.last_rendered_selected_id {
      let _ = context
        .scroll_box
        .scroll_to_top(&mut self.objects, self.info_scroll);
      self.last_rendered_selected_id = current_selected;
    }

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

    if self.page > 1 && positions.flip_forward_rect.width > 0 {
      context.hit_area.render_host(
        &mut self.objects,
        self.flip_forward_area,
        positions.flip_forward_rect,
        context.canvas,
      );
    }
    if self.page < self.total_pages() && positions.flip_backward_rect.width > 0 {
      context.hit_area.render_host(
        &mut self.objects,
        self.flip_backward_area,
        positions.flip_backward_rect,
        context.canvas,
      );
    }
    if positions.order_rect.width > 0 {
      context.hit_area.render_host(
        &mut self.objects,
        self.order_area,
        positions.order_rect,
        context.canvas,
      );
    }
    if positions.sort_rect.width > 0 {
      context.hit_area.render_host(
        &mut self.objects,
        self.sort_area,
        positions.sort_rect,
        context.canvas,
      );
    }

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

  pub(super) fn compute_positions(
    &self,
    layout: &LayoutService,
    i18n: &I18nService,
    text_input: &TextInputService,
  ) -> PackageManagerLayout {
    let viewport = layout.developer_viewport_rect();
    let ns = self.kind.ns();
    let key_params =
      RichTextParams::from_action_map(&Self::action_map(self.kind), self.kind.prefix());

    let hint_lines = self.action_hint_lines(i18n, text_input, viewport.width);
    let hint_h = (hint_lines.len().max(1) as u16).min(viewport.height);
    let content_h = viewport.height.saturating_sub(hint_h);
    let (left_rect, right_rect, left_inner, right_inner) = package_columns(viewport, content_h);
    let search_rect = Rect {
      x: left_inner.x,
      y: left_inner.y,
      width: left_inner.width,
      height: u16::from(left_inner.height > 0),
    };

    let sort_text = self.sort_bar_text(i18n);
    let order_w = layout
      .get_text_width(&self.order_bar_text(i18n), None)
      .saturating_add(2);
    let sort_w = layout.get_text_width(&sort_text, None);
    let sort_bar_y = search_rect.y.saturating_add(1).min(
      left_inner
        .y
        .saturating_add(left_inner.height.saturating_sub(1)),
    );
    let max_bar_w = left_rect.width.saturating_sub(2);
    let order_rect = Rect {
      x: left_rect.x.saturating_add(u16::from(left_rect.width >= 2)),
      y: sort_bar_y,
      width: order_w.min(max_bar_w),
      height: u16::from(left_inner.height > 1),
    };
    let sort_avail = left_rect
      .x
      .saturating_add(left_rect.width)
      .saturating_sub(order_rect.x.saturating_add(order_rect.width))
      .saturating_sub(u16::from(left_rect.width >= 2));
    let sort_rect = Rect {
      x: order_rect.x.saturating_add(order_rect.width),
      y: sort_bar_y,
      width: sort_w.min(sort_avail),
      height: order_rect.height,
    };

    let list_area_y = search_rect.y.saturating_add(3);
    let list_item_height: u16 = if self.simple_list { 1 } else { 4 };
    let list_item_gap: u16 = if self.simple_list { 0 } else { 1 };
    let page_y = left_inner
      .y
      .saturating_add(left_inner.height.saturating_sub(1));
    let list_area_height = page_y.saturating_sub(list_area_y);
    let visible_items = if list_area_height >= list_item_height && left_inner.width > 0 {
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
    let jump_width = 4u16.min(page_separator_x.saturating_sub(left_inner.x));
    let jump_rect = Rect {
      x: page_separator_x.saturating_sub(jump_width),
      y: page_y,
      width: jump_width,
      height: u16::from(left_inner.height > 0),
    };
    let total_page_x = page_separator_x.saturating_add(1).min(
      left_inner
        .x
        .saturating_add(left_inner.width.saturating_sub(1)),
    );

    let forward_label = i18n.get_runtime_text(ns, &self.kind.key("flip.forward"));
    let backward_label = i18n.get_runtime_text(ns, &self.kind.key("flip.backward"));
    let forward_w = layout
      .get_text_width(&forward_label, Some(&key_params))
      .max(1)
      .min(jump_rect.x.saturating_sub(left_inner.x));
    let backward_max_w = left_inner
      .x
      .saturating_add(left_inner.width)
      .saturating_sub(total_page_x.saturating_add(1));
    let backward_w = layout
      .get_text_width(&backward_label, Some(&key_params))
      .max(1)
      .min(backward_max_w);

    let flip_forward_rect = Rect {
      x: left_inner.x,
      y: page_y,
      width: forward_w,
      height: u16::from(forward_w > 0 && left_inner.height > 0),
    };
    let flip_backward_rect = Rect {
      x: left_inner
        .x
        .saturating_add(left_inner.width.saturating_sub(backward_w)),
      y: page_y,
      width: backward_w,
      height: u16::from(backward_w > 0 && left_inner.height > 0),
    };

    let hint_x = viewport.x;
    let hint_y = viewport.y.saturating_add(content_h);

    PackageManagerLayout {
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
    pos: &PackageManagerLayout,
  ) -> Option<(u16, u16)> {
    let ns = self.kind.ns();
    if pos.left_rect.width == 0 || pos.left_rect.height == 0 {
      return None;
    }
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
      &context.i18n.get_runtime_text(ns, &self.kind.key("list")),
    );

    let search_cursor = if pos.search_rect.width > 0 && pos.search_rect.height > 0 {
      context.text_input.render_host(
        &mut self.objects,
        self.search_input,
        &TextInputRenderParams {
          rect: pos.search_rect,
          placeholder: context
            .i18n
            .get_runtime_text(ns, &self.kind.key("list.search.placeholder")),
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
      )
    } else {
      None
    };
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

    if entries.is_empty() && pos.list_area_height > 0 && pos.left_inner.width > 0 {
      let text = context.i18n.get_runtime_text(ns, &self.kind.key("no.pack"));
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
    let key_params =
      RichTextParams::from_action_map(&Self::action_map(self.kind), self.kind.prefix());
    if self.page > 1 && pos.flip_forward_rect.width > 0 {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos.flip_forward_rect.x,
          y: pos.flip_forward_rect.y,
          text: format!(
            "f%<fg:bright_black>{}</fg>",
            context
              .i18n
              .get_runtime_text(ns, &self.kind.key("flip.forward"))
          ),
          params: Some(key_params.clone()),
          max_width: Some(pos.flip_forward_rect.width),
          ..Default::default()
        },
      );
    }
    if self.page < total && pos.flip_backward_rect.width > 0 {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos.flip_backward_rect.x,
          y: pos.flip_backward_rect.y,
          text: format!(
            "f%<fg:bright_black>{}</fg>",
            context
              .i18n
              .get_runtime_text(ns, &self.kind.key("flip.backward"))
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
    let jump_cursor = if pos.jump_rect.width > 0 && pos.jump_rect.height > 0 {
      context.text_input.render_host(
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
      )
    } else {
      None
    };
    if pos.left_inner.width > 0 && pos.left_inner.height > 0 {
      context.render.draw_host_text(
        context.canvas,
        &DrawTextParams {
          x: pos.page_separator_x,
          y: pos.page_y,
          text: "f%<fg:bright_black>|</fg>".to_string(),
          max_width: Some(1),
          ..Default::default()
        },
      );
      let total_max_w = pos
        .left_inner
        .x
        .saturating_add(pos.left_inner.width)
        .saturating_sub(pos.total_page_x);
      if total_max_w > 0 {
        context.render.draw_host_text(
          context.canvas,
          &DrawTextParams {
            x: pos.total_page_x,
            y: pos.page_y,
            text: format!("f%<fg:bright_black>{}</fg>", total),
            max_width: Some(total_max_w),
            ..Default::default()
          },
        );
      }
    }
    search_cursor.or(jump_cursor)
  }

  fn draw_entry_card(
    &mut self,
    context: &mut PackageListRenderContext<'_>,
    pos: &PackageManagerLayout,
    entry: &PackageListEntry,
    y: u16,
    focused: bool,
  ) {
    let ns = self.kind.ns();
    let marker_x = pos.left_inner.x;
    let image_x = marker_x.saturating_add(1);
    let icon_w = pos.left_inner.width.saturating_sub(1).min(8);
    let text_x = image_x.saturating_add(icon_w.saturating_add(1));
    let right_edge_x = pos
      .left_inner
      .x
      .saturating_add(pos.left_inner.width.saturating_sub(1));
    let text_width = right_edge_x.saturating_sub(text_x);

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

    if icon_w > 0 {
      context.render.draw_host_filled_rect(
        context.canvas,
        image_x,
        y,
        icon_w,
        4,
        Some(" ".to_string()),
        None,
        Some(TextColor::Rgb {
          r: 85,
          g: 87,
          b: 83,
        }),
      );
      if icon_w == 8 {
        let package_params = Self::package_rich_params(entry);
        self.draw_icon_asset(context, &entry.icon, image_x, y, &package_params);
      }
    }

    if text_width == 0 {
      return;
    }
    let package_params = Self::package_rich_params(entry);
    let status_suffix = if entry.enabled {
      "list.status.on"
    } else {
      "list.status.off"
    };
    let lines = [
      if entry.debug {
        format!(
          "f%[<fg:bright_magenta>{}</fg>]{}",
          context
            .i18n
            .get_runtime_text(ns, &self.kind.key("list.debug")),
          entry.title
        )
      } else {
        entry.title.clone()
      },
      format!(
        "f%<fg:bright_yellow>{}</fg>{}",
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key("info.author")),
        entry.author
      ),
      format!(
        "f%<fg:bright_yellow>{}</fg>{}",
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key("list.version")),
        entry.version
      ),
      format!(
        "f%<fg:bright_yellow>{}</fg>{}{}</fg>",
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key("list.status")),
        if entry.enabled {
          "<fg:bright_green>"
        } else {
          "<fg:bright_red>"
        },
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key(status_suffix))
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
    pos: &PackageManagerLayout,
    entry: &PackageListEntry,
    y: u16,
    focused: bool,
  ) {
    let ns = self.kind.ns();
    let package_params = Self::package_rich_params(entry);
    let marker_x = pos.left_inner.x;
    let text_x = marker_x.saturating_add(1);
    let status_suffix = if entry.enabled {
      "list.status.on"
    } else {
      "list.status.off"
    };
    let status = context
      .i18n
      .get_runtime_text(ns, &self.kind.key(status_suffix));
    let right_width = (status.width().saturating_add(2).min(u16::MAX as usize) as u16)
      .min(pos.left_inner.width.saturating_sub(1));
    let right_x = pos
      .left_inner
      .x
      .saturating_add(pos.left_inner.width.saturating_sub(right_width));
    let text_width = right_x.saturating_sub(text_x);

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

    if text_width > 0 {
      let title = if entry.debug {
        format!(
          "f%[<fg:bright_magenta>{}</fg>]{}",
          context
            .i18n
            .get_runtime_text(ns, &self.kind.key("list.debug")),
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
    }

    if right_width > 0 {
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
    pos: &PackageManagerLayout,
    scroll_y: u16,
  ) {
    let ns = self.kind.ns();
    if pos.right_rect.width == 0 || pos.right_rect.height == 0 {
      return;
    }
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
      &context.i18n.get_runtime_text(ns, &self.kind.key("info")),
    );

    if pos.right_inner.width == 0 || pos.right_inner.height == 0 {
      return;
    }
    let page_entries = self.page_entries();
    let Some(entry) = page_entries.get(self.selected_index) else {
      let text = context.i18n.get_runtime_text(ns, &self.kind.key("no.info"));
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
    let ns = self.kind.ns();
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
      ns,
      &self.kind.key("info.subtitle.base"),
    );
    y += 1;
    self.draw_info_pair(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text(ns, &self.kind.key("info.pack_name")),
      &entry.mod_id,
    );
    y += 1;
    self.draw_info_pair_rich_value(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text(ns, &self.kind.key("info.author")),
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
        .get_runtime_text(ns, &self.kind.key("info.version")),
      &entry.version,
      &package_params,
    );
    y += 2;

    self.draw_info_subtitle(
      context,
      info_area,
      y,
      ns,
      &self.kind.key("info.subtitle.config"),
    );
    y += 1;
    self.draw_info_status(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text(ns, &self.kind.key("info.status")),
      context.i18n.get_runtime_text(
        ns,
        &self.kind.key(if entry.enabled {
          "info.status.on"
        } else {
          "info.status.off"
        }),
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
        .get_runtime_text(ns, &self.kind.key("info.debug")),
      context.i18n.get_runtime_text(
        ns,
        &self.kind.key(if entry.debug {
          "info.debug.on"
        } else {
          "info.debug.off"
        }),
      ),
      if entry.debug {
        Self::style(TerminalColor::BrightMagenta)
      } else {
        Self::hint_style()
      },
    );
    y += 1;

    if self.kind.shows_mouse_and_language() {
      let (mouse_suffix, mouse_color) = if !entry.mouse_required {
        ("info.mouse.off", Self::hint_style())
      } else if context.mouse_supported {
        (
          "info.mouse.on.support",
          Self::style(TerminalColor::BrightGreen),
        )
      } else {
        (
          "info.mouse.on.unsupport",
          Self::style(TerminalColor::BrightRed),
        )
      };
      self.draw_info_status(
        context,
        info_area,
        y,
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key("info.mouse")),
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key(mouse_suffix)),
        mouse_color,
      );
      y += 1;
    }

    let (truecolor_suffix, truecolor_color) = if !entry.truecolor_required {
      ("info.truecolor.off", Self::hint_style())
    } else if context.truecolor_supported {
      (
        "info.truecolor.on.support",
        Self::style(TerminalColor::BrightGreen),
      )
    } else {
      (
        "info.truecolor.on.unsupport",
        Self::style(TerminalColor::BrightRed),
      )
    };
    self.draw_info_status(
      context,
      info_area,
      y,
      context
        .i18n
        .get_runtime_text(ns, &self.kind.key("info.truecolor")),
      context
        .i18n
        .get_runtime_text(ns, &self.kind.key(truecolor_suffix)),
      truecolor_color,
    );
    y += 1;

    if self.kind.shows_mouse_and_language() {
      let language_supported = entry
        .supported_languages
        .iter()
        .any(|language| language.eq_ignore_ascii_case(context.i18n.current_language_code()));
      self.draw_info_status(
        context,
        info_area,
        y,
        context
          .i18n
          .get_runtime_text(ns, &self.kind.key("info.language")),
        context.i18n.get_runtime_text(
          ns,
          &self.kind.key(if language_supported {
            "info.language.support"
          } else {
            "info.language.not_support"
          }),
        ),
        if language_supported {
          Self::style(TerminalColor::BrightGreen)
        } else {
          Self::style(TerminalColor::BrightRed)
        },
      );
      y += 1;
    }
    y += 1;

    self.draw_info_subtitle(
      context,
      info_area,
      y,
      ns,
      &self.kind.key("info.subtitle.description"),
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

    let visible_width = BANNER_WIDTH.min(area.rect.width);
    let x = area.rect.width.saturating_sub(visible_width) / 2;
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
          Self::fit_asset_rich_line(line, is_rich, visible_width, context.layout, Some(params)),
          Some(visible_width),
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
        Self::fit_asset_rich_line(line, false, visible_width, context.layout, Some(params)),
        Some(visible_width),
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
    let max_width = area.rect.width.saturating_sub(position.x);
    context.render.draw_host_text(
      context.canvas,
      &DrawTextParams {
        x: area.rect.x.saturating_add(position.x),
        y: area.rect.y.saturating_add(screen_y),
        text: text.to_string(),
        fg: style.foreground,
        bg: style.background,
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        strike: style.strike,
        blink: style.blink,
        reverse: style.reverse,
        hidden: style.hidden,
        dim: style.dim,
        wrap_mode: TextWrapMode::None,
        max_width: Some(max_width),
        max_height: Some(1),
        ..Default::default()
      },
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
    let clamped_width = area.rect.width.saturating_sub(position.x);
    let max_width = max_width
      .map(|limit| limit.min(clamped_width))
      .or(Some(clamped_width));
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
    if rect.width < 3 {
      return;
    }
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
    pos: &PackageManagerLayout,
  ) {
    if pos.left_rect.width < 2 || pos.left_inner.height < 2 {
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
    pos: &PackageManagerLayout,
  ) {
    let total_width = pos.left_rect.width.saturating_add(pos.right_rect.width);
    if total_width == 0 {
      return;
    }
    let params = RichTextParams::from_action_map(&Self::action_map(self.kind), self.kind.prefix());
    for (index, line) in self
      .action_hint_lines(i18n, text_input, total_width)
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
            .saturating_add(total_width.saturating_sub(width) / 2),
          y: pos.hint_y.saturating_add(index as u16),
          text: format!("f%<fg:rgb(85,87,83)>{}</fg>", line),
          params: Some(params.clone()),
          max_width: Some(total_width),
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
    self.selected_id = self.current_selected_entry_id();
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
    self.selected_id = self.current_selected_entry_id();
  }

  fn sync_selection_for_per_page(&mut self, per_page: usize) {
    let preferred_id = self
      .current_selected_entry_id()
      .or_else(|| self.selected_id.clone());
    let fallback_global = self.selected_global_index();
    self.per_page = per_page;
    if per_page == 0 {
      self.page = 1;
      self.selected_index = 0;
      self.selected_id = preferred_id;
      return;
    }
    if let Some(id) = preferred_id {
      let entries = self.filtered_indices();
      if let Some(index) = entries.iter().position(|&idx| self.entries[idx].id == id) {
        self.apply_global_selection(index);
        return;
      }
    }
    self.apply_global_selection(fallback_global);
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
      if len == 0 {
        self.selected_id = None;
      }
      return;
    }
    let index = index.min(len - 1);
    self.page = index / self.per_page + 1;
    self.selected_index = index % self.per_page;
    self.selected_id = self.current_selected_entry_id();
  }

  fn current_selected_entry_id(&self) -> Option<PackageId> {
    self
      .page_entries()
      .get(self.selected_index)
      .map(|entry| entry.id.clone())
  }

  fn restore_selection(&mut self, selected_id: Option<PackageId>) {
    let target_id = selected_id.or_else(|| self.selected_id.clone());
    let fallback = self.selected_global_index();
    let Some(target_id) = target_id else {
      self.apply_global_selection(fallback);
      return;
    };
    let entries = self.filtered_indices();
    if let Some(index) = entries
      .iter()
      .position(|&idx| self.entries[idx].id == target_id)
    {
      self.selected_id = Some(target_id);
      self.apply_global_selection(index);
    } else {
      self.apply_global_selection(fallback);
    }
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
        max_width: Some(width.max(1)),
        ..Default::default()
      })
      .height
      .max(1);
    let config_rows = if self.kind.shows_mouse_and_language() {
      8
    } else {
      5
    };
    14 + 1 + 1 + 1 + 4 + 1 + config_rows + 1 + 1 + description_lines
  }

  fn handle_hover(&mut self, id: HitAreaId) {
    if let Some(pos) = self.list_item_areas.iter().position(|area| *area == id)
      && pos < self.page_entries().len()
    {
      self.selected_index = pos;
      self.selected_id = self.current_selected_entry_id();
    }
  }

  fn flip_page(&mut self, delta: i32) -> bool {
    let total = self.total_pages();
    let previous = self.page;
    if delta > 0 && self.page < total {
      self.page += 1;
    } else if delta < 0 && self.page > 1 {
      self.page -= 1;
    }
    if self.page != previous {
      self.selected_index = 0;
      self.selected_id = self.current_selected_entry_id();
      true
    } else {
      false
    }
  }

  fn total_pages(&self) -> usize {
    self.total_pages_for(self.per_page)
  }

  fn total_pages_for(&self, per_page: usize) -> usize {
    page_count(self.filtered_indices().len(), per_page)
  }

  fn page_entries(&self) -> Vec<PackageListEntry> {
    page_indices(&self.filtered_indices(), self.page, self.per_page)
      .iter()
      .map(|&index| self.entries[index].clone())
      .collect()
  }

  fn filtered_indices(&self) -> std::rc::Rc<[usize]> {
    super::super::ListOrder::resolve(
      &self.order_cache,
      &self.search_text,
      self.sort_field,
      self.ascending,
      || {
        let mut indices = matching_titles(&self.entries, &self.search_text, |entry| {
          Self::package_visible_text(entry, &entry.title)
        });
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
      PackageSortField::Title => Self::package_visible_text(entry, &entry.title),
      PackageSortField::Author => Self::package_visible_text(entry, &entry.author),
      PackageSortField::Status => format!("{}", entry.enabled),
      PackageSortField::Debug => format!("{}", entry.debug),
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
      let state = match self.kind {
        PackageManagerKind::Game => profile
          .game(&entry.id)
          .map(|state| (state.enabled, state.debug)),
        PackageManagerKind::Screensaver => profile
          .screensaver(&entry.id)
          .map(|state| (state.enabled, state.debug)),
      };
      if let Some((enabled, debug)) = state {
        entry.enabled = enabled;
        entry.debug = debug;
      } else {
        entry.enabled = profile.defaults.enabled;
        entry.debug = profile.defaults.debug;
      }
    }
    let selected = self
      .current_selected_entry_id()
      .or_else(|| self.selected_id.clone());
    self.order_cache.get_mut().take();
    let same_ids = self
      .entries
      .iter()
      .map(|entry| &entry.id)
      .eq(entries.iter().map(|entry| &entry.id));
    self.entries = entries;
    self.restore_selection(selected);
    if !same_ids {
      self.needs_rebuild_areas = true;
    }
  }

  fn selected_entry_state<T>(&self, f: impl FnOnce(&PackageListEntry) -> T) -> Option<T> {
    self.page_entries().get(self.selected_index).map(f)
  }

  fn update_entry(&mut self, package_id: &PackageId, f: impl Fn(&mut PackageListEntry)) {
    let selected = self
      .current_selected_entry_id()
      .or_else(|| self.selected_id.clone());
    for entry in &mut self.entries {
      if entry.id == *package_id {
        f(entry);
      }
    }
    self.order_cache.get_mut().take();
    self.restore_selection(selected);
    self.needs_rebuild_areas = true;
  }

  fn toggle_order(&mut self) {
    let selected = self
      .current_selected_entry_id()
      .or_else(|| self.selected_id.clone());
    self.ascending = !self.ascending;
    self.restore_selection(selected);
    self.needs_rebuild_areas = true;
  }

  fn next_sort_field(&mut self) {
    let selected = self
      .current_selected_entry_id()
      .or_else(|| self.selected_id.clone());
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
      self.kind.ns(),
      &self.kind.key(if self.ascending {
        "list.order.ascending"
      } else {
        "list.order.descending"
      }),
    )
  }

  fn sort_bar_text(&self, i18n: &I18nService) -> String {
    i18n.get_runtime_text(self.kind.ns(), &self.kind.key(self.sort_field.suffix()))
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
    let ns = self.kind.ns();
    let params = RichTextParams::from_action_map(&Self::action_map(self.kind), self.kind.prefix());
    let rich = RichTextService::new();
    let suffixes: Vec<&'static str> = if text_input.is_focused(&self.objects, self.search_input) {
      vec!["action.search.back"]
    } else if text_input.is_focused(&self.objects, self.jump_input) {
      vec!["action.jump.back", "action.jump.confirm"]
    } else {
      let debug_suffix = if self
        .page_entries()
        .get(self.selected_index)
        .is_some_and(|entry| entry.debug)
      {
        "action.debug.on"
      } else {
        "action.debug.off"
      };
      let list_style_suffix = if self.simple_list {
        "action.list.simple2detail"
      } else {
        "action.list.detail2simple"
      };
      vec![
        "action.select",
        "action.flip",
        "action.scroll",
        "action.confirm",
        "action.list.back",
        debug_suffix,
        list_style_suffix,
        "action.list.search",
        "action.list.order",
        "action.list.sort",
        "action.list.jump",
      ]
    };
    let items = suffixes
      .iter()
      .map(|suffix| i18n.get_runtime_text(ns, &self.kind.key(suffix)));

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

fn package_columns(viewport: Rect, content_h: u16) -> (Rect, Rect, Rect, Rect) {
  let left_w = if viewport.width >= 40 {
    viewport
      .width
      .saturating_mul(33)
      .saturating_div(100)
      .max(20)
      .min(viewport.width.saturating_sub(20))
  } else if viewport.width >= 2 {
    viewport
      .width
      .saturating_mul(33)
      .saturating_div(100)
      .max(1)
      .min(viewport.width.saturating_sub(1))
  } else {
    viewport.width
  };
  let right_w = viewport.width.saturating_sub(left_w);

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

  let inner_of = |rect: Rect| {
    let inset_x = u16::from(rect.width >= 2);
    let inset_y = u16::from(rect.height >= 2);
    Rect {
      x: rect.x.saturating_add(inset_x),
      y: rect.y.saturating_add(inset_y),
      width: rect.width.saturating_sub(inset_x.saturating_mul(2)),
      height: rect.height.saturating_sub(inset_y.saturating_mul(2)),
    }
  };

  (
    left_rect,
    right_rect,
    inner_of(left_rect),
    inner_of(right_rect),
  )
}

fn page_count(count: usize, capacity: usize) -> usize {
  if capacity == 0 {
    1
  } else {
    count.div_ceil(capacity).max(1)
  }
}

fn page_indices(order: &[usize], page: usize, capacity: usize) -> &[usize] {
  let start = page
    .saturating_sub(1)
    .saturating_mul(capacity)
    .min(order.len());
  &order[start..start.saturating_add(capacity).min(order.len())]
}

fn matching_titles<T>(entries: &[T], search: &str, title: impl Fn(&T) -> String) -> Vec<usize> {
  let query = search.trim().to_lowercase();
  entries
    .iter()
    .enumerate()
    .filter(|(_, entry)| query.is_empty() || title(entry).to_lowercase().contains(&query))
    .map(|(index, _)| index)
    .collect()
}

#[cfg(test)]
mod tests {
  use super::*;
  use image::{Rgb, RgbImage};
  use std::time::{SystemTime, UNIX_EPOCH};

  fn temp_dir(label: &str) -> std::path::PathBuf {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .expect("system clock should be after Unix epoch")
      .as_nanos();
    std::env::temp_dir().join(format!("tui-game-{label}-{}-{nonce}", std::process::id()))
  }

  fn write_solid_png(path: &std::path::Path, color: Rgb<u8>) {
    RgbImage::from_pixel(8, 8, color)
      .save(path)
      .expect("test image should be saved");
  }

  fn params(image_path: &std::path::Path) -> ImageConvertParams {
    ImageConvertParams {
      image_path: image_path.to_string_lossy().into_owned(),
      output_width: Some(2),
      output_height: Some(2),
      ..Default::default()
    }
  }

  #[test]
  fn package_image_cache_reuses_until_snapshot_changes() {
    let dir = temp_dir("package-image-cache");
    std::fs::create_dir_all(&dir).expect("test directory should be created");
    let image_path = dir.join("icon.png");
    write_solid_png(&image_path, Rgb([255, 0, 0]));

    let mut cache = PackageImageCache::default();
    let mut image_service = ImageService::new(None);
    let original = cache
      .get_or_convert(1, &mut image_service, params(&image_path))
      .expect("first conversion should succeed");

    write_solid_png(&image_path, Rgb([0, 0, 255]));
    let same_revision = cache
      .get_or_convert(1, &mut image_service, params(&image_path))
      .expect("cached conversion should remain available");
    assert_eq!(same_revision, original);

    let refreshed = cache
      .get_or_convert(2, &mut image_service, params(&image_path))
      .expect("conversion after snapshot update should succeed");
    assert_ne!(refreshed, original);

    std::fs::remove_dir_all(dir).expect("test directory should be removed");
  }

  #[test]
  fn package_image_cache_keeps_half_and_mix_block_outputs_separate() {
    let dir = temp_dir("package-image-modes");
    std::fs::create_dir_all(&dir).expect("test directory should be created");
    let image_path = dir.join("icon.png");
    write_solid_png(&image_path, Rgb([100, 140, 180]));

    let mut cache = PackageImageCache::default();
    let mut image_service = ImageService::new(None);
    let half_block = cache
      .get_or_convert(1, &mut image_service, params(&image_path))
      .expect("half-block conversion should succeed");
    let mix_block = cache
      .get_or_convert(
        1,
        &mut image_service,
        ImageConvertParams {
          mode: package_image_convert_mode(PackageImageMode::MixBlock),
          ..params(&image_path)
        },
      )
      .expect("mix-block conversion should succeed");

    assert_ne!(half_block, mix_block);
    assert!(half_block.contains('▅'));
    assert!(mix_block.contains('▀'));
    std::fs::remove_dir_all(dir).expect("test directory should be removed");
  }

  #[test]
  fn package_image_cache_distinguishes_smoothing_strength() {
    let dir = temp_dir("package-image-smoothing");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("icon.png");
    RgbImage::from_fn(32, 16, |x, _| {
      if x < 16 {
        Rgb([240, 20, 40])
      } else {
        Rgb([20, 40, 240])
      }
    })
    .save(&path)
    .unwrap();
    let sharp_params = ImageConvertParams {
      anti_alias: 0.0,
      ..params(&path)
    };
    let smooth_params = ImageConvertParams {
      anti_alias: 0.8,
      ..params(&path)
    };
    let mut cache = PackageImageCache::default();
    let mut image_service = ImageService::new(None);
    let sharp = cache
      .get_or_convert(1, &mut image_service, sharp_params.clone())
      .unwrap();
    let smooth = cache
      .get_or_convert(1, &mut image_service, smooth_params.clone())
      .unwrap();
    assert_ne!(sharp, smooth);
    assert!(Arc::ptr_eq(
      &sharp,
      &cache
        .get_or_convert(1, &mut image_service, sharp_params)
        .unwrap()
    ));
    assert!(Arc::ptr_eq(
      &smooth,
      &cache
        .get_or_convert(1, &mut image_service, smooth_params)
        .unwrap()
    ));
    std::fs::remove_dir_all(dir).unwrap();
  }

  #[test]
  fn package_image_cache_retries_missing_asset_after_snapshot_changes() {
    let dir = temp_dir("package-missing-image");
    std::fs::create_dir_all(&dir).expect("test directory should be created");
    let image_path = dir.join("icon.png");
    let mut cache = PackageImageCache::default();
    let mut image_service = ImageService::new(None);

    assert!(
      cache
        .get_or_convert(1, &mut image_service, params(&image_path))
        .is_none()
    );
    write_solid_png(&image_path, Rgb([80, 120, 160]));
    assert!(
      cache
        .get_or_convert(1, &mut image_service, params(&image_path))
        .is_none()
    );
    assert!(
      cache
        .get_or_convert(2, &mut image_service, params(&image_path))
        .is_some()
    );

    std::fs::remove_dir_all(dir).expect("test directory should be removed");
  }
}

#[cfg(test)]
mod shared_list_tests {
  use super::*;
  use crate::host_engine::services::{
    InputActionEvent, InputEventType, MouseEvent, MouseEventKind, PackageSource, PackageType,
  };
  use std::path::PathBuf;
  use std::time::{SystemTime, UNIX_EPOCH};

  fn make_entry(
    source: PackageSource,
    package_type: PackageType,
    mod_id: &str,
    title: &str,
    author: &str,
    enabled: bool,
    debug: bool,
  ) -> PackageListEntry {
    PackageListEntry {
      id: PackageId::new(source, package_type, mod_id).expect("valid package id"),
      mod_id: mod_id.to_string(),
      source,
      package_type,
      key_actions: HashMap::new(),
      key_default_actions: HashMap::new(),
      title: title.to_string(),
      game_name: title.to_string(),
      screensaver_name: title.to_string(),
      game_detail: String::new(),
      description: "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6\nLine 7\nLine 8".to_string(),
      author: author.to_string(),
      version: "1.0.0".to_string(),
      icon: PackageAsset::default_icon(),
      icon_path: None,
      banner: PackageAsset::default_banner(),
      path: PathBuf::from(mod_id),
      enabled,
      debug,
      mouse_required: true,
      truecolor_required: true,
      supported_languages: vec!["zh_cn".to_string()],
      score_enabled: false,
      score_empty_text: String::new(),
      best_string: None,
      best_values: HashMap::new(),
      min_width: 40,
      min_height: 12,
      screensaver_command: String::new(),
    }
  }

  fn press(action: &str) -> UiEvent {
    UiEvent::Action(InputActionEvent {
      action: action.to_string(),
      state: KeyState::Pressed,
      event_type: InputEventType::Keyboard,
    })
  }

  fn isolated_storage(label: &str) -> (PathBuf, StorageService, LogService) {
    let nonce = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos();
    let root = std::env::temp_dir().join(format!(
      "tg-mods-test-{label}-{}-{nonce}",
      std::process::id()
    ));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let mut log = LogService::new();
    let storage = StorageService::new(root.clone(), &mut log).unwrap();
    (root, storage, log)
  }

  #[test]
  fn filtered_pages_handle_empty_and_partial_results() {
    let order = matching_titles(&["ABC", "other", "Ab", "ab"], " AB ", |s| s.to_string());
    assert_eq!(order, [0, 2, 3]);
    assert_eq!(page_count(order.len(), 2), 2);
    assert_eq!(page_indices(&order, 2, 2), [3]);
    assert_eq!(page_count(order.len(), 0), 1);
    assert!(page_indices(&order, 1, 0).is_empty());
    assert!(page_indices(&order, usize::MAX, 2).is_empty());
    let (left, right, inner, _) = package_columns(
      Rect {
        x: 2,
        y: 3,
        width: 100,
        height: 30,
      },
      28,
    );
    assert_eq!(
      (left.width, right.x, right.width, inner.height),
      (33, 35, 67, 26)
    );
  }

  #[test]
  fn mods_menu_action_and_pointer_routing_cover_both_targets() {
    let hit_area = HitAreaService::new();
    let mut ui = ModsUi::init(&hit_area);
    let mut layout = LayoutService::new();
    let i18n = I18nService::new();

    for (w, h) in [(80u16, 24u16), (24, 10), (10, 6)] {
      layout.resize_physical(w, h);
      let pos = ui.compute_positions(&layout, &i18n);
      assert!(pos.hint_y < h);
      assert_eq!(pos.menu_item_rects.len(), MODS_MENU_LEN);
    }

    assert_eq!(
      ui.handle_event(&press("mods.confirm")),
      Some(ModsCommand::OpenGame)
    );
    assert_eq!(ui.handle_event(&press("mods.focus_down")), None);
    assert_eq!(
      ui.handle_event(&press("mods.confirm")),
      Some(ModsCommand::OpenScreensaver)
    );
    assert_eq!(ui.handle_event(&press("mods.focus_game")), None);
    assert_eq!(
      ui.handle_event(&press("mods.confirm")),
      Some(ModsCommand::OpenGame)
    );
    assert_eq!(ui.handle_event(&press("mods.focus_screensaver")), None);
    assert_eq!(
      ui.handle_event(&press("mods.confirm")),
      Some(ModsCommand::OpenScreensaver)
    );
    assert_eq!(ui.handle_event(&press("mods.focus_up")), None);
    assert_eq!(
      ui.handle_event(&press("mods.confirm")),
      Some(ModsCommand::OpenGame)
    );
    assert_eq!(
      ui.handle_event(&press("mods.back")),
      Some(ModsCommand::Back)
    );
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::HoverEnter {
        id: ui.menu_areas[1],
        x: 0,
        y: 0,
      })),
      None
    );
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.menu_areas[1],
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      Some(ModsCommand::OpenScreensaver)
    );
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Press {
        id: ui.back_area,
        button: MouseButton::Right,
        x: 0,
        y: 0,
      })),
      Some(ModsCommand::Back)
    );
  }

  #[test]
  fn narrow_viewport_columns_positions_and_render_stay_within_bounds() {
    let (root, storage, mut log) = isolated_storage("narrow-render");
    let mut layout = LayoutService::new();
    let i18n = I18nService::new();
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let package = PackageService::new();
    let mut render = RenderService::new();
    let mut canvas = CanvasService::new();
    let mut image = ImageService::new(None);

    let mut game_ui = game::GamePackageUi::init(&hit_area, &text_input, &scroll_box);
    let mut ss_ui = screensaver::ScreensaverPackageUi::init(&hit_area, &text_input, &scroll_box);
    let rev = (
      package.snapshot_revision(),
      package.bindings_revision(),
      storage.package_revision(),
      storage.save_revision(),
    );
    game_ui.core.revision = Some(rev);
    game_ui.core.entries = vec![
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "g1",
        "Game One",
        "Alice",
        true,
        true,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "g2",
        "Game Two",
        "Bob",
        false,
        false,
      ),
    ];
    ss_ui.core.revision = Some(rev);
    ss_ui.core.entries = vec![
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "s1",
        "Rain",
        "Alice",
        true,
        true,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "s2",
        "Snow",
        "Bob",
        false,
        false,
      ),
    ];

    for simple in [false, true] {
      game_ui.core.simple_list = simple;
      ss_ui.core.simple_list = simple;
      for (w, h) in [(100u16, 30u16), (39, 15), (24, 12), (12, 8), (6, 5)] {
        layout.resize_physical(w, h);
        let viewport = layout.developer_viewport_rect();
        let gpos = game_ui.compute_positions(&layout, &i18n, &text_input);
        let spos = ss_ui.compute_positions(&layout, &i18n, &text_input);
        for pos in [&gpos, &spos] {
          assert_eq!(pos.left_rect.width + pos.right_rect.width, viewport.width);
          assert!(pos.left_rect.x + pos.left_rect.width <= viewport.x + viewport.width);
          assert!(pos.right_rect.x + pos.right_rect.width <= viewport.x + viewport.width);
          assert!(pos.left_inner.x + pos.left_inner.width <= pos.left_rect.x + pos.left_rect.width);
          assert!(
            pos.right_inner.x + pos.right_inner.width <= pos.right_rect.x + pos.right_rect.width
          );
          assert!(pos.flip_forward_rect.x + pos.flip_forward_rect.width <= pos.jump_rect.x);
          assert!(
            pos.flip_backward_rect.x + pos.flip_backward_rect.width
              <= pos.left_inner.x + pos.left_inner.width
          );
        }

        canvas.begin_frame(&layout);
        let mut ctx = PackageListRenderContext {
          render: &mut render,
          canvas: &mut canvas,
          layout: &layout,
          i18n: &i18n,
          hit_area: &hit_area,
          text_input: &text_input,
          scroll_box: &scroll_box,
          package: &package,
          storage: &storage,
          log: &mut log,
          image: &mut image,
          mouse_supported: true,
          truecolor_supported: true,
        };
        let _ = game_ui.render(&mut ctx);
        canvas.begin_frame(&layout);
        let mut ctx = PackageListRenderContext {
          render: &mut render,
          canvas: &mut canvas,
          layout: &layout,
          i18n: &i18n,
          hit_area: &hit_area,
          text_input: &text_input,
          scroll_box: &scroll_box,
          package: &package,
          storage: &storage,
          log: &mut log,
          image: &mut image,
          mouse_supported: false,
          truecolor_supported: false,
        };
        let _ = ss_ui.render(&mut ctx);
      }
    }

    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn search_submit_blurs_search_and_empty_list_grey_actions_are_noops() {
    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();

    let mut game_ui = game::GamePackageUi::init(&hit_area, &text_input, &scroll_box);
    assert_eq!(
      game_ui.handle_event(&press("game_pack.search")),
      Some(game::GamePackageCommand::FocusSearch)
    );
    assert_eq!(
      game_ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: game_ui.core.search_input,
        value: "abc".to_string(),
      })),
      Some(game::GamePackageCommand::BlurSearch)
    );
    assert_eq!(
      game_ui.handle_event(&UiEvent::TextInput(TextInputEvent::Cancel {
        id: game_ui.core.search_input,
        value: "abc".to_string(),
      })),
      Some(game::GamePackageCommand::BlurSearch)
    );
    assert_eq!(
      game_ui.handle_event(&UiEvent::TextInput(TextInputEvent::PressedOutside {
        id: game_ui.core.search_input,
        value: "abc".to_string(),
      })),
      Some(game::GamePackageCommand::BlurSearch)
    );
    // Released key state and wrong namespace must be ignored.
    assert_eq!(
      game_ui.handle_event(&UiEvent::Action(InputActionEvent {
        action: "game_pack.list.back".to_string(),
        state: KeyState::Released,
        event_type: InputEventType::Keyboard,
      })),
      None
    );
    assert_eq!(
      game_ui.handle_event(&press("screensaver_pack.list.back")),
      None
    );
    for action in [
      "game_pack.confirm",
      "game_pack.debug",
      "game_pack.scroll_up",
      "game_pack.scroll_down",
      "game_pack.jump",
    ] {
      assert_eq!(game_ui.handle_event(&press(action)), None);
    }
    assert_eq!(
      game_ui.handle_event(&UiEvent::TextInput(TextInputEvent::Pressed {
        id: game_ui.core.jump_input,
        value: "1".to_string(),
      })),
      None
    );
    assert_eq!(
      game_ui.handle_event(&press("game_pack.list.back")),
      Some(game::GamePackageCommand::Back)
    );

    let mut ss_ui = screensaver::ScreensaverPackageUi::init(&hit_area, &text_input, &scroll_box);
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.search")),
      Some(screensaver::ScreensaverPackageCommand::FocusSearch)
    );
    assert_eq!(
      ss_ui.handle_event(&UiEvent::TextInput(TextInputEvent::Submit {
        id: ss_ui.core.search_input,
        value: "abc".to_string(),
      })),
      Some(screensaver::ScreensaverPackageCommand::BlurSearch)
    );
    assert_eq!(ss_ui.handle_event(&press("game_pack.list.back")), None);
    for action in [
      "screensaver_pack.confirm",
      "screensaver_pack.debug",
      "screensaver_pack.scroll_up",
      "screensaver_pack.scroll_down",
      "screensaver_pack.jump",
    ] {
      assert_eq!(ss_ui.handle_event(&press(action)), None);
    }
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.list.back")),
      Some(screensaver::ScreensaverPackageCommand::Back)
    );

    // Non-empty actions and jump/search/order/sort routing on both pages.
    game_ui.core.per_page = 1;
    game_ui.core.order_cache.get_mut().take();
    game_ui.core.entries = vec![
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "a",
        "Alpha",
        "Zed",
        true,
        false,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "b",
        "Beta",
        "Amy",
        false,
        true,
      ),
    ];
    assert_eq!(
      game_ui.handle_event(&press("game_pack.confirm")),
      Some(game::GamePackageCommand::ToggleEnabled)
    );
    assert_eq!(
      game_ui.handle_event(&press("game_pack.debug")),
      Some(game::GamePackageCommand::ToggleDebug)
    );
    assert_eq!(
      game_ui.handle_event(&press("game_pack.scroll_up")),
      Some(game::GamePackageCommand::ScrollInfoUp)
    );
    assert_eq!(
      game_ui.handle_event(&press("game_pack.scroll_down")),
      Some(game::GamePackageCommand::ScrollInfoDown)
    );
    assert_eq!(
      game_ui.handle_event(&press("game_pack.jump")),
      Some(game::GamePackageCommand::FocusJump)
    );
    game_ui.focus_jump(&mut text_input);
    assert!(text_input.is_focused(game_ui.objects(), game_ui.core.jump_input));
    game_ui.submit_jump(&mut text_input, "99".to_string());
    assert_eq!(game_ui.core.page, 2);
    assert!(!text_input.is_focused(game_ui.objects(), game_ui.core.jump_input));
    game_ui.focus_jump(&mut text_input);
    game_ui.blur_jump(&mut text_input);
    assert_eq!(game_ui.core.jump_text, "2");
    let before_sort = game_ui.core.current_selected_entry_id();
    game_ui.handle_event(&press("game_pack.sort"));
    assert_eq!(game_ui.core.sort_field, PackageSortField::Author);
    assert_eq!(game_ui.core.current_selected_entry_id(), before_sort);
    game_ui.handle_event(&press("game_pack.order"));
    assert!(!game_ui.core.ascending);
    assert_eq!(game_ui.core.current_selected_entry_id(), before_sort);
    game_ui.handle_event(&UiEvent::TextInput(TextInputEvent::Changed {
      id: game_ui.core.search_input,
      value: "alpha".to_string(),
    }));
    assert_eq!(game_ui.core.page, 1);
    assert_eq!(
      game_ui.core.current_selected_entry_id().map(|id| id.mod_id),
      Some("a".to_string())
    );

    ss_ui.core.per_page = 1;
    ss_ui.core.order_cache.get_mut().take();
    ss_ui.core.entries = vec![
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "s1",
        "Alpha",
        "Zed",
        true,
        false,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "s2",
        "Beta",
        "Amy",
        false,
        true,
      ),
    ];
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.confirm")),
      Some(screensaver::ScreensaverPackageCommand::ToggleEnabled)
    );
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.debug")),
      Some(screensaver::ScreensaverPackageCommand::ToggleDebug)
    );
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.scroll_up")),
      Some(screensaver::ScreensaverPackageCommand::ScrollInfoUp)
    );
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.scroll_down")),
      Some(screensaver::ScreensaverPackageCommand::ScrollInfoDown)
    );
    assert_eq!(
      ss_ui.handle_event(&press("screensaver_pack.jump")),
      Some(screensaver::ScreensaverPackageCommand::FocusJump)
    );
    ss_ui.submit_jump(&mut text_input, "2".to_string());
    assert_eq!(ss_ui.core.page, 2);
  }

  #[test]
  fn boundary_page_flip_preserves_selection_and_simple_hint_toggles_key() {
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let i18n = I18nService::new();

    let mut game_ui = game::GamePackageUi::init(&hit_area, &text_input, &scroll_box);
    game_ui.core.per_page = 2;
    game_ui.core.entries = vec![
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "a",
        "Alpha",
        "A",
        true,
        false,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "b",
        "Beta",
        "B",
        true,
        false,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Game,
        "c",
        "Gamma",
        "C",
        true,
        false,
      ),
    ];
    game_ui.handle_event(&press("game_pack.focus_down"));
    assert_eq!(game_ui.core.selected_index, 1);

    // Flip forward on page 1 must NOT reset selected_index.
    game_ui.handle_event(&press("game_pack.flip_forward"));
    assert_eq!(game_ui.core.page, 1);
    assert_eq!(game_ui.core.selected_index, 1);

    // Flip backward to page 2 resets to 0; flipping again on last page keeps selection.
    game_ui.handle_event(&press("game_pack.flip_backward"));
    assert_eq!(game_ui.core.page, 2);
    assert_eq!(game_ui.core.selected_index, 0);
    game_ui.handle_event(&press("game_pack.flip_backward"));
    assert_eq!(game_ui.core.page, 2);

    // List style hint switches between detail2simple and simple2detail on both pages.
    let detail_hints = game_ui
      .core
      .action_hint_lines(&i18n, &text_input, 200)
      .join(" ");
    assert!(detail_hints.contains("detail2simple"));
    game_ui.handle_event(&press("game_pack.list"));
    let simple_hints = game_ui
      .core
      .action_hint_lines(&i18n, &text_input, 200)
      .join(" ");
    assert!(simple_hints.contains("simple2detail"));

    let mut ss_ui = screensaver::ScreensaverPackageUi::init(&hit_area, &text_input, &scroll_box);
    ss_ui.core.per_page = 2;
    ss_ui.core.entries = vec![
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "a",
        "Alpha",
        "A",
        true,
        false,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "b",
        "Beta",
        "B",
        true,
        false,
      ),
      make_entry(
        PackageSource::Mod,
        PackageType::Screensaver,
        "c",
        "Gamma",
        "C",
        true,
        false,
      ),
    ];
    ss_ui.handle_event(&press("screensaver_pack.focus_down"));
    assert_eq!(ss_ui.core.selected_index, 1);
    ss_ui.handle_event(&press("screensaver_pack.flip_forward"));
    assert_eq!(ss_ui.core.page, 1);
    assert_eq!(ss_ui.core.selected_index, 1);
    let ss_detail = ss_ui
      .core
      .action_hint_lines(&i18n, &text_input, 200)
      .join(" ");
    assert!(ss_detail.contains("detail2simple"));
    ss_ui.handle_event(&press("screensaver_pack.list"));
    let ss_simple = ss_ui
      .core
      .action_hint_lines(&i18n, &text_input, 200)
      .join(" ");
    assert!(ss_simple.contains("simple2detail"));
  }

  #[test]
  fn hot_update_retains_full_package_id_clamps_removed_and_resets_info_scroll() {
    let (root, storage, mut log) = isolated_storage("hot-update");
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(120, 30);
    let i18n = I18nService::new();
    let package = PackageService::new();
    let mut render = RenderService::new();
    let mut canvas = CanvasService::new();
    let mut image = ImageService::new(None);

    let mut game_ui = game::GamePackageUi::init(&hit_area, &text_input, &scroll_box);
    game_ui.core.per_page = 2;
    let first = make_entry(
      PackageSource::Official,
      PackageType::Game,
      "dup",
      "A-Official",
      "Auth",
      true,
      false,
    );
    let second = make_entry(
      PackageSource::Mod,
      PackageType::Game,
      "dup",
      "B-Mod",
      "Auth",
      true,
      false,
    );
    let third = make_entry(
      PackageSource::Mod,
      PackageType::Game,
      "third",
      "C-Third",
      "Auth",
      true,
      false,
    );
    game_ui.core.sync_entries(
      vec![first.clone(), second.clone(), third.clone()],
      &storage,
      &mut log,
    );
    game_ui.handle_event(&press("game_pack.focus_down"));
    assert_eq!(
      game_ui.core.current_selected_entry_id(),
      Some(second.id.clone())
    );

    // Toggling enabled and debug updates ONLY the full PackageId, not the same mod_id in other source.
    assert!(game_ui.toggle_selected_enabled(&storage, &mut log));
    assert!(game_ui.toggle_selected_debug(&storage, &mut log));
    let official_entry = game_ui
      .core
      .entries
      .iter()
      .find(|e| e.id == first.id)
      .unwrap();
    let mod_entry = game_ui
      .core
      .entries
      .iter()
      .find(|e| e.id == second.id)
      .unwrap();
    assert!(official_entry.enabled && !official_entry.debug);
    assert!(!mod_entry.enabled && mod_entry.debug);

    // Render once, scroll info panel down, then switch selection and confirm scroll resets to 0.
    let rev = (
      package.snapshot_revision(),
      package.bindings_revision(),
      storage.package_revision(),
      storage.save_revision(),
    );
    game_ui.core.revision = Some(rev);
    canvas.begin_frame(&layout);
    {
      let mut ctx = PackageListRenderContext {
        render: &mut render,
        canvas: &mut canvas,
        layout: &layout,
        i18n: &i18n,
        hit_area: &hit_area,
        text_input: &text_input,
        scroll_box: &scroll_box,
        package: &package,
        storage: &storage,
        log: &mut log,
        image: &mut image,
        mouse_supported: true,
        truecolor_supported: true,
      };
      let _ = game_ui.render(&mut ctx);
    }
    game_ui.scroll_info(&scroll_box, &layout, 5);
    assert!(
      scroll_box
        .scroll_y(game_ui.objects(), game_ui.core.info_scroll)
        .unwrap_or(0)
        > 0
    );
    game_ui.handle_event(&press("game_pack.focus_up"));
    canvas.begin_frame(&layout);
    {
      let mut ctx = PackageListRenderContext {
        render: &mut render,
        canvas: &mut canvas,
        layout: &layout,
        i18n: &i18n,
        hit_area: &hit_area,
        text_input: &text_input,
        scroll_box: &scroll_box,
        package: &package,
        storage: &storage,
        log: &mut log,
        image: &mut image,
        mouse_supported: true,
        truecolor_supported: true,
      };
      let _ = game_ui.render(&mut ctx);
    }
    assert_eq!(
      scroll_box.scroll_y(game_ui.objects(), game_ui.core.info_scroll),
      Some(0),
      "switching selected package must reset info scroll to top"
    );

    // Move back to second, shrink to per_page=0 then expand: restores exact full PackageId.
    game_ui.handle_event(&press("game_pack.focus_down"));
    assert_eq!(
      game_ui.core.current_selected_entry_id(),
      Some(second.id.clone())
    );
    game_ui.core.sync_selection_for_per_page(0);
    game_ui.core.sync_selection_for_per_page(2);
    assert_eq!(
      game_ui.core.current_selected_entry_id(),
      Some(second.id.clone())
    );

    // Hot-update reordering keeps selection on second.id; deleting second.id clamps to neighbor.
    game_ui.core.sync_entries(
      vec![third.clone(), first.clone(), second.clone()],
      &storage,
      &mut log,
    );
    assert_eq!(
      game_ui.core.current_selected_entry_id(),
      Some(second.id.clone())
    );
    game_ui
      .core
      .sync_entries(vec![first.clone()], &storage, &mut log);
    assert_eq!(
      game_ui.core.current_selected_entry_id(),
      Some(first.id.clone())
    );

    // Screensaver hot-update retains full PackageId and clamps removed entry.
    let mut ss_ui = screensaver::ScreensaverPackageUi::init(&hit_area, &text_input, &scroll_box);
    ss_ui.core.per_page = 2;
    let ss_a = make_entry(
      PackageSource::Mod,
      PackageType::Screensaver,
      "sa",
      "Alpha",
      "A",
      true,
      false,
    );
    let ss_b = make_entry(
      PackageSource::Mod,
      PackageType::Screensaver,
      "sb",
      "Beta",
      "B",
      true,
      false,
    );
    ss_ui
      .core
      .sync_entries(vec![ss_a.clone(), ss_b.clone()], &storage, &mut log);
    ss_ui.handle_event(&press("screensaver_pack.focus_down"));
    assert_eq!(
      ss_ui.core.current_selected_entry_id(),
      Some(ss_b.id.clone())
    );
    ss_ui
      .core
      .sync_entries(vec![ss_b.clone(), ss_a.clone()], &storage, &mut log);
    assert_eq!(
      ss_ui.core.current_selected_entry_id(),
      Some(ss_b.id.clone())
    );
    ss_ui
      .core
      .sync_entries(vec![ss_a.clone()], &storage, &mut log);
    assert_eq!(
      ss_ui.core.current_selected_entry_id(),
      Some(ss_a.id.clone())
    );

    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn screensaver_reenable_clears_playlist_and_order_exclusively() {
    let (root, storage, mut log) = isolated_storage("ss-exclusive");
    let hit_area = HitAreaService::new();
    let text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut ss_ui = screensaver::ScreensaverPackageUi::init(&hit_area, &text_input, &scroll_box);
    ss_ui.core.per_page = 4;

    let entry = make_entry(
      PackageSource::Mod,
      PackageType::Screensaver,
      "rain",
      "Rain",
      "Author",
      false,
      false,
    );
    storage
      .update_screensaver_package_state(&entry.id, &mut log, |state| {
        state.enabled = false;
        state.playlist_enabled = true;
        state.order = Some(3);
      })
      .unwrap();
    ss_ui
      .core
      .sync_entries(vec![entry.clone()], &storage, &mut log);
    assert!(ss_ui.toggle_selected_enabled(&storage, &mut log));
    assert!(ss_ui.toggle_selected_debug(&storage, &mut log));

    let profile = storage.read_package_state_or_default(&mut log);
    let saved = profile.screensaver(&entry.id).unwrap();
    assert!(saved.enabled);
    assert!(saved.debug);
    assert!(!saved.playlist_enabled);
    assert_eq!(saved.order, None);

    std::fs::remove_dir_all(root).unwrap();
  }

  #[test]
  fn focus_loss_clears_pointer_capture_and_reentry_100_times_is_clean() {
    let hit_area = HitAreaService::new();
    let mut text_input = TextInputService::new();
    let scroll_box = ScrollBoxService::new();
    let mut layout = LayoutService::new();
    layout.resize_physical(80, 24);
    let mut canvas = CanvasService::new();
    let i18n = I18nService::new();

    for i in 0..100 {
      if i % 2 == 0 {
        let mut ui = game::GamePackageUi::init(&hit_area, &text_input, &scroll_box);
        ui.focus_search(&mut text_input);
        assert!(text_input.is_focused(ui.objects(), ui.core.search_input));
        ui.blur_search(&mut text_input);
        assert!(!text_input.is_focused(ui.objects(), ui.core.search_input));

        canvas.begin_frame(&layout);
        ui.objects_mut().prepare_canvas(&mut canvas, &layout);
        let pos = ui.compute_positions(&layout, &i18n, &text_input);
        let order_area = ui.core.order_area;
        hit_area.render_host(ui.objects_mut(), order_area, pos.order_rect, &canvas);
        let mouse = |kind| MouseEvent {
          kind,
          button: Some(MouseButton::Left),
          scroll: None,
          x: pos.order_rect.x,
          y: pos.order_rect.y,
        };
        assert!(hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut text_input,
          &canvas,
          mouse(MouseEventKind::Press),
        ));
        while ui.objects_mut().pop_event().is_some() {}
        hit_area.focus_lost(ui.objects_mut());
        assert!(hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut text_input,
          &canvas,
          mouse(MouseEventKind::Release),
        ));
        let mut stale_click = false;
        while let Some(ev) = ui.objects_mut().pop_event() {
          stale_click |= matches!(ev, UiEvent::HitArea(HitAreaEvent::Click { .. }));
          ui.handle_event(&ev);
        }
        assert!(
          !stale_click,
          "late release after focus_lost must not emit Click"
        );
        assert!(ui.core.ascending);

        // Fresh press + release after focus regain clicks order area and toggles order.
        assert!(hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut text_input,
          &canvas,
          mouse(MouseEventKind::Press),
        ));
        assert!(hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut text_input,
          &canvas,
          mouse(MouseEventKind::Release),
        ));
        while let Some(ev) = ui.objects_mut().pop_event() {
          ui.handle_event(&ev);
        }
        assert!(!ui.core.ascending);
      } else {
        let mut ui = screensaver::ScreensaverPackageUi::init(&hit_area, &text_input, &scroll_box);
        ui.focus_search(&mut text_input);
        assert!(text_input.is_focused(ui.objects(), ui.core.search_input));
        ui.blur_search(&mut text_input);
        assert!(!text_input.is_focused(ui.objects(), ui.core.search_input));

        canvas.begin_frame(&layout);
        ui.objects_mut().prepare_canvas(&mut canvas, &layout);
        let pos = ui.compute_positions(&layout, &i18n, &text_input);
        let order_area = ui.core.order_area;
        hit_area.render_host(ui.objects_mut(), order_area, pos.order_rect, &canvas);
        let mouse = |kind| MouseEvent {
          kind,
          button: Some(MouseButton::Left),
          scroll: None,
          x: pos.order_rect.x,
          y: pos.order_rect.y,
        };
        assert!(hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut text_input,
          &canvas,
          mouse(MouseEventKind::Press),
        ));
        while ui.objects_mut().pop_event().is_some() {}
        hit_area.focus_lost(ui.objects_mut());
        assert!(hit_area.route_mouse_event(
          ui.objects_mut(),
          &mut text_input,
          &canvas,
          mouse(MouseEventKind::Release),
        ));
        let mut stale_click = false;
        while let Some(ev) = ui.objects_mut().pop_event() {
          stale_click |= matches!(ev, UiEvent::HitArea(HitAreaEvent::Click { .. }));
          ui.handle_event(&ev);
        }
        assert!(
          !stale_click,
          "late release after focus_lost must not emit Click"
        );
        assert!(ui.core.ascending);
      }
    }
  }
}
