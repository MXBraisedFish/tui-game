//! Clear warning overlay state, owned interactions, and clipped terminal presentation.

use std::{path::PathBuf, time::Duration};

use crate::host_engine::services::text_layout::TextWrapMode;
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, HitAreaEvent, HitAreaId, HitAreaOptions, HitAreaService,
  I18nService, InputService, Key, KeyTransitionKind, LayerId, LayerService, LayoutService,
  MouseButton, Rect, RenderService, RichTextParams, RuntimeObjectPool, RuntimeObjectPoolOwner,
  UiEvent, UiObjectPool, UiObjectPoolOwner,
};

const CONFIRM_DELAY: Duration = Duration::from_secs(3);
const NS: &str = "clear_warning";

/// The storage category requiring destructive-operation confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearWarningTarget {
  /// The cache setting for clear warning target.
  Cache,
  /// The log setting for clear warning target.
  Log,
  /// The mod setting for clear warning target.
  Mod,
  /// The profile setting for clear warning target.
  Profile,
  /// The data setting for clear warning target.
  Data,
}

impl ClearWarningTarget {
  /// Return the current description key.
  pub fn description_key(self) -> &'static str {
    match self {
      Self::Cache => "clear_warning.description.cache",
      Self::Log => "clear_warning.description.log",
      Self::Mod => "clear_warning.description.mod",
      Self::Profile => "clear_warning.description.profile",
      Self::Data => "clear_warning.description.data",
    }
  }
}

/// The state and owned widgets of the clear warning view.
pub struct ClearWarningUi {
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  no_area: HitAreaId,
  yes_area: HitAreaId,
  elapsed: Duration,
  target: Option<ClearWarningTarget>,
  path: PathBuf,
}

impl ClearWarningUi {
  /// Create the clear warning view and allocate its owned UI objects.
  pub fn init(hit_area: &HitAreaService) -> Self {
    let mut objects = UiObjectPool::new();
    Self {
      no_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      yes_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      elapsed: Duration::ZERO,
      target: None,
      path: PathBuf::new(),
    }
  }

  /// Return the shortcuts currently enabled by the clear warning view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: "clear_warning.yes.temporary".to_string(),
        description: "Confirm clear data".to_string(),
        keys: vec![vec!["1".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "clear_warning.no".to_string(),
        description: "Cancel clear data".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
    ]
  }

  /// Start the clear warning ui state addressed by this operation.
  pub fn start(&mut self, target: ClearWarningTarget, path: PathBuf) {
    self.target = Some(target);
    self.path = path;
    self.elapsed = Duration::ZERO;
  }

  /// Return the current target.
  pub fn target(&self) -> Option<ClearWarningTarget> {
    self.target
  }

  pub(crate) fn target_path(&self) -> &std::path::Path {
    &self.path
  }

  /// Advance the clear warning view's transient state for this host frame.
  pub fn update(&mut self, dt: Duration) {
    self.elapsed = self.elapsed.saturating_add(dt);
  }

  /// Consume raw key transitions for the active capture or confirmation interaction.
  pub fn handle_raw_key_events(&self, input: &mut InputService) -> Option<ClearWarningCommand> {
    for event in input.take_raw_key_events() {
      if event.kind != KeyTransitionKind::Press {
        continue;
      }
      match event.key {
        Key::Num(1) | Key::Numpad(1) if self.confirm_ready() => {
          return Some(ClearWarningCommand::Confirm);
        }
        Key::Num(1) | Key::Numpad(1) => continue,
        _ => return Some(ClearWarningCommand::Cancel),
      }
    }
    None
  }

  /// Interpret a clear warning UI event and return the requested application command.
  pub fn handle_event(&self, event: &UiEvent) -> Option<ClearWarningCommand> {
    match event {
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) if *id == self.no_area => Some(ClearWarningCommand::Cancel),
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) if *id == self.yes_area && self.confirm_ready() => Some(ClearWarningCommand::Confirm),
      _ => None,
    }
  }

  /// Draw the clear warning view and register interaction regions in its assigned surfaces.
  ///
  /// # Arguments
  ///
  /// * `render` - The drawing service used to render terminal cells.
  /// * `canvas` - The clipped canvas used for drawing.
  /// * `layer` - The destination overlay layer slice.
  /// * `layout` - The service resolving terminal sizes and positions.
  /// * `i18n` - The service resolving localized text.
  /// * `hit_area` - The hit area.
  pub fn render(
    &mut self,
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    layout: &LayoutService,
    i18n: &I18nService,
    hit_area: &HitAreaService,
  ) {
    let Some(target) = self.target else { return };
    let size = layout.physical_size();
    let params = Self::key_params();
    let title = i18n.get_runtime_text(NS, "clear_warning.title");
    let title_w = crate::host_engine::services::measure_text_width(&title, None).min(size.width);
    if size.width > 0 && size.height > 1 {
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: layout.resolve_host_x(LayoutService::ALIGN_CENTER, title_w, 0),
          y: 1,
          text: format!("f%<fg:bright_yellow><b>{}</b></fg>", title),
          max_width: Some(size.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }

    let margin = if size.width >= 64 {
      32
    } else {
      (size.width / 8) * 2
    };
    let max_w = size.width.saturating_sub(margin).max(1);
    let desc = i18n.get_runtime_text(NS, target.description_key());
    let desc_size = crate::host_engine::services::measure_draw_text_size(&DrawTextParams {
      text: desc.clone(),
      params: Some(params.clone()),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(max_w),
      ..Default::default()
    });
    let path_text = format!(
      "f%<fg:bright_blue>{}</fg> {}",
      i18n.get_runtime_text(NS, "clear_warning.path"),
      display_path(&self.path)
    );
    let no_text = format!(
      "f%<fg:bright_green>{}</fg>",
      i18n.get_runtime_text(NS, "clear_warning.no")
    );
    let yes_text = self.yes_text(i18n);
    let no_width = crate::host_engine::services::measure_text_width(&no_text, Some(&params));
    let yes_width = crate::host_engine::services::measure_text_width(&yes_text, Some(&params));
    let block_w = [
      desc_size.width.max(1),
      crate::host_engine::services::measure_text_width(&path_text, Some(&params)).min(max_w),
      no_width,
      yes_width,
    ]
    .into_iter()
    .max()
    .unwrap_or(1)
    .min(max_w)
    .max(1);
    let content_x = size.width.saturating_sub(block_w) / 2;
    let desc_h = desc_size.height.max(1);
    let block_h = desc_h + 4;
    let min_y = if size.height >= 4 { 3 } else { 0 };
    let start_y = (size.height.saturating_sub(block_h) / 2)
      .max(min_y)
      .min(size.height.saturating_sub(1));

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: content_x,
        y: start_y,
        text: desc,
        params: Some(params.clone()),
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(block_w),
        ..Default::default()
      },
    );

    let path_y = start_y.saturating_add(desc_h);
    let no_y = path_y.saturating_add(2);
    let yes_y = no_y.saturating_add(1);
    Self::draw_line(
      render, canvas, layer, content_x, path_y, &path_text, block_w, &params,
    );
    Self::draw_line(
      render, canvas, layer, content_x, no_y, &no_text, block_w, &params,
    );
    Self::draw_line(
      render, canvas, layer, content_x, yes_y, &yes_text, block_w, &params,
    );

    self.register_area(
      hit_area,
      canvas,
      layer,
      self.no_area,
      content_x,
      no_y,
      no_width.min(block_w),
    );
    self.register_area(
      hit_area,
      canvas,
      layer,
      self.yes_area,
      content_x,
      yes_y,
      yes_width.min(block_w),
    );
  }

  fn yes_text(&self, i18n: &I18nService) -> String {
    let yes = i18n.get_runtime_text(NS, "clear_warning.yes");
    if self.confirm_ready() {
      return format!("f%<fg:bright_red>{}</fg>", yes);
    }
    let second = i18n.get_runtime_text(NS, "clear_warning.second");
    let left = CONFIRM_DELAY
      .as_secs()
      .saturating_sub(self.elapsed.as_secs())
      .max(1);
    format!(
      "f%<fg:rgb(85,87,83)>{}</fg>[<fg:bright_red>{}{}</fg>]",
      yes, left, second
    )
  }

  #[allow(clippy::too_many_arguments)]
  fn draw_line(
    render: &mut RenderService,
    canvas: &mut LayerService,
    layer: LayerId,
    x: u16,
    y: u16,
    text: &str,
    width: u16,
    params: &RichTextParams,
  ) {
    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x,
        y,
        text: text.to_string(),
        params: Some(params.clone()),
        max_width: Some(width),
        ..Default::default()
      },
    );
  }

  #[allow(clippy::too_many_arguments)]
  fn register_area(
    &mut self,
    hit_area: &HitAreaService,
    canvas: &LayerService,
    layer: LayerId,
    id: HitAreaId,
    x: u16,
    y: u16,
    width: u16,
  ) {
    hit_area.render(
      &mut self.objects,
      id,
      layer,
      Rect {
        x,
        y,
        width: width.max(1),
        height: 1,
      },
      canvas,
    );
  }

  fn confirm_ready(&self) -> bool {
    self.elapsed >= CONFIRM_DELAY
  }

  fn key_params() -> RichTextParams {
    RichTextParams::from_action_map(&Self::action_map(), "clear_warning.")
  }
}

impl UiObjectPoolOwner for ClearWarningUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for ClearWarningUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

/// An application request produced by clear warning interactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearWarningCommand {
  /// A request to cancel.
  Cancel,
  /// A request to confirm.
  Confirm,
}

fn display_path(path: &std::path::Path) -> String {
  path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{
    EventSeq, FunnelInputEvent, InputBackendKind, KeyTransition, ModifiersState, Sequenced,
  };

  fn push_key(input: &mut InputService, seq: u64, key: Key, kind: KeyTransitionKind) {
    input.push_funnel_event(Sequenced {
      seq: EventSeq(seq),
      event: FunnelInputEvent::Key(KeyTransition {
        key,
        kind,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    });
  }

  #[test]
  fn countdown_blocks_confirm_until_ready_and_allows_same_frame_cancel() {
    let hit_area = HitAreaService::new();
    let mut ui = ClearWarningUi::init(&hit_area);
    ui.start(ClearWarningTarget::Cache, PathBuf::from("data/cache"));

    // Mouse click on yes_area before countdown completes is a grey no-op.
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.yes_area,
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      None
    );
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.no_area,
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      Some(ClearWarningCommand::Cancel)
    );

    // Pressing 1 during countdown does not confirm, and a following Esc in the same frame still cancels.
    let mut input = InputService::new();
    input.enable_raw_key_capture();
    push_key(&mut input, 1, Key::Num(1), KeyTransitionKind::Press);
    input.poll();
    assert_eq!(ui.handle_raw_key_events(&mut input), None);

    push_key(&mut input, 2, Key::Num(1), KeyTransitionKind::Press);
    push_key(&mut input, 3, Key::Esc, KeyTransitionKind::Press);
    input.poll();
    assert_eq!(
      ui.handle_raw_key_events(&mut input),
      Some(ClearWarningCommand::Cancel)
    );

    // Release events are ignored.
    push_key(&mut input, 4, Key::Esc, KeyTransitionKind::Release);
    input.poll();
    assert_eq!(ui.handle_raw_key_events(&mut input), None);

    // After 3 seconds, both 1 / Numpad(1) and clicking yes_area confirm.
    ui.update(Duration::from_secs(3));
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.yes_area,
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      Some(ClearWarningCommand::Confirm)
    );
    push_key(&mut input, 5, Key::Numpad(1), KeyTransitionKind::Press);
    input.poll();
    assert_eq!(
      ui.handle_raw_key_events(&mut input),
      Some(ClearWarningCommand::Confirm)
    );
  }

  #[test]
  fn narrow_render_keeps_clear_warning_safe() {
    let hit_area = HitAreaService::new();
    let mut ui = ClearWarningUi::init(&hit_area);
    ui.start(ClearWarningTarget::Log, PathBuf::from("data/logs"));
    let mut render = RenderService::new();
    let mut canvas = LayerService::new();
    let mut layout = LayoutService::new();
    let i18n = I18nService::new();
    for (w, h) in [(80u16, 24u16), (36, 12), (16, 8), (6, 4)] {
      layout.resize_physical(w, h);
      canvas.begin_frame(&layout);
      ui.objects_mut().begin_render();
      let layer = ui.objects().prepare_canvas(&mut canvas, &layout);
      ui.render(&mut render, &mut canvas, layer, &layout, &i18n, &hit_area);
    }
  }
}
