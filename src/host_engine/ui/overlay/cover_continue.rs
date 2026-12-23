//! Cover continue overlay state, owned interactions, and clipped terminal presentation.

use crate::host_engine::services::text_layout::TextWrapMode;
use crate::host_engine::services::{
  ActionMapEntry, DrawTextParams, HitAreaEvent, HitAreaId, HitAreaOptions, HitAreaService,
  I18nService, KeyState, LayerId, LayerService, LayoutService, MouseButton, Rect, RenderService,
  RichTextParams, RuntimeObjectPool, RuntimeObjectPoolOwner, TextAlign, TextMode, UiEvent,
  UiObjectPool, UiObjectPoolOwner,
};

const NS: &str = "cover_continue";

/// An application request produced by cover continue interactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverContinueCommand {
  /// A request to start.
  Start,
  /// A request to back.
  Back,
}

/// The state and owned widgets of the cover continue view.
pub struct CoverContinueUi {
  objects: UiObjectPool,
  runtime_objects: RuntimeObjectPool,
  start_area: HitAreaId,
  back_area: HitAreaId,
  continue_game: String,
}

impl CoverContinueUi {
  /// Create the cover continue view and allocate its owned UI objects.
  pub fn init(hit_area: &HitAreaService) -> Self {
    let mut objects = UiObjectPool::new();
    Self {
      start_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      back_area: hit_area.create(&mut objects, HitAreaOptions::default()),
      objects,
      runtime_objects: RuntimeObjectPool::new(),
      continue_game: String::new(),
    }
  }

  /// Return the shortcuts currently enabled by the cover continue view.
  pub fn action_map() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: "cover_continue.start".to_string(),
        description: "Start a new game and overwrite the continue slot".to_string(),
        keys: vec![vec!["enter".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: "cover_continue.back".to_string(),
        description: "Return to the game list".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
    ]
  }

  /// Start the cover continue ui state addressed by this operation.
  pub fn start(&mut self, continue_game: String) {
    self.continue_game = continue_game;
  }

  /// Reset the cover continue ui state addressed by this operation.
  pub fn reset(&mut self) {
    self.continue_game.clear();
  }

  /// Interpret a cover continue UI event and return the requested application command.
  pub fn handle_event(&self, event: &UiEvent) -> Option<CoverContinueCommand> {
    match event {
      UiEvent::Action(event) if event.state == KeyState::Pressed => match event.action.as_str() {
        "cover_continue.start" => Some(CoverContinueCommand::Start),
        "cover_continue.back" => Some(CoverContinueCommand::Back),
        _ => None,
      },
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) if *id == self.start_area => Some(CoverContinueCommand::Start),
      UiEvent::HitArea(HitAreaEvent::Click {
        id,
        button: MouseButton::Left,
        ..
      }) if *id == self.back_area => Some(CoverContinueCommand::Back),
      _ => None,
    }
  }

  /// Draw the cover continue view and register interaction regions in its assigned surfaces.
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
    let size = layout.physical_size();
    let title = i18n.get_runtime_text(NS, "cover_continue.title");
    let title_width =
      crate::host_engine::services::measure_text_width(&title, None).min(size.width);
    if size.width > 0 && size.height > 1 {
      render.draw_text(
        canvas,
        layer,
        &DrawTextParams {
          x: layout.resolve_host_x(LayoutService::ALIGN_CENTER, title_width, 0),
          y: 1,
          text: format!("f%<fg:bright_yellow><b>{title}</b></fg>"),
          max_width: Some(size.width),
          max_height: Some(1),
          ..Default::default()
        },
      );
    }

    let mut params = RichTextParams::from_action_map(&Self::action_map(), "cover_continue.");
    params
      .values
      .insert("continue_game".to_string(), self.continue_game.clone());
    let margin = if size.width >= 64 {
      32
    } else {
      (size.width / 8) * 2
    };
    let max_width = size.width.saturating_sub(margin).max(1);
    let tip = i18n.get_runtime_text(NS, "cover_continue.tip");
    let tip_size = crate::host_engine::services::measure_draw_text_size(&DrawTextParams {
      text: tip.clone(),
      text_mode: TextMode::Auto,
      params: Some(params.clone()),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(max_width),
      ..Default::default()
    });
    let start = format!(
      "f%<fg:bright_red>{}</fg>",
      i18n.get_runtime_text(NS, "cover_continue.start")
    );
    let back = format!(
      "f%<fg:bright_green>{}</fg>",
      i18n.get_runtime_text(NS, "cover_continue.back")
    );
    let block_width = tip_size
      .width
      .max(crate::host_engine::services::measure_text_width(
        &start,
        Some(&params),
      ))
      .max(crate::host_engine::services::measure_text_width(
        &back,
        Some(&params),
      ))
      .min(max_width)
      .max(1);
    let block_height = tip_size.height.max(1).saturating_add(3);
    let x = size.width.saturating_sub(block_width) / 2;
    let min_y = if size.height >= 4 { 3 } else { 0 };
    let y = (size.height.saturating_sub(block_height) / 2)
      .max(min_y)
      .min(size.height.saturating_sub(1));

    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x,
        y,
        text: tip,
        text_mode: TextMode::Auto,
        params: Some(params.clone()),
        line_align: TextAlign::Center,
        wrap_mode: TextWrapMode::Auto,
        max_width: Some(block_width),
        ..Default::default()
      },
    );
    let start_y = y.saturating_add(tip_size.height.max(1)).saturating_add(1);
    let back_y = start_y.saturating_add(1);
    let start_width = crate::host_engine::services::measure_text_width(&start, Some(&params))
      .min(size.width.max(1));
    let back_width =
      crate::host_engine::services::measure_text_width(&back, Some(&params)).min(size.width.max(1));
    let start_x = size.width.saturating_sub(start_width) / 2;
    let back_x = size.width.saturating_sub(back_width) / 2;
    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: start_x,
        y: start_y,
        text: start,
        params: Some(params.clone()),
        max_width: Some(start_width),
        max_height: Some(1),
        ..Default::default()
      },
    );
    render.draw_text(
      canvas,
      layer,
      &DrawTextParams {
        x: back_x,
        y: back_y,
        text: back,
        params: Some(params),
        max_width: Some(back_width),
        max_height: Some(1),
        ..Default::default()
      },
    );

    self.register_area(
      hit_area,
      canvas,
      layer,
      self.start_area,
      start_x,
      start_y,
      start_width,
    );
    self.register_area(
      hit_area,
      canvas,
      layer,
      self.back_area,
      back_x,
      back_y,
      back_width,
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
}

impl UiObjectPoolOwner for CoverContinueUi {
  fn objects(&self) -> &UiObjectPool {
    &self.objects
  }

  fn objects_mut(&mut self) -> &mut UiObjectPool {
    &mut self.objects
  }
}

impl RuntimeObjectPoolOwner for CoverContinueUi {
  fn runtime_objects(&self) -> &RuntimeObjectPool {
    &self.runtime_objects
  }

  fn runtime_objects_mut(&mut self) -> &mut RuntimeObjectPool {
    &mut self.runtime_objects
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::host_engine::services::{InputActionEvent, InputEventType};

  fn action(name: &str) -> UiEvent {
    UiEvent::Action(InputActionEvent {
      event_type: InputEventType::Keyboard,
      action: name.to_string(),
      state: KeyState::Pressed,
    })
  }

  #[test]
  fn keyboard_actions_start_or_return() {
    let ui = CoverContinueUi::init(&HitAreaService::new());
    assert_eq!(
      ui.handle_event(&action("cover_continue.start")),
      Some(CoverContinueCommand::Start)
    );
    assert_eq!(
      ui.handle_event(&action("cover_continue.back")),
      Some(CoverContinueCommand::Back)
    );
  }

  #[test]
  fn pointer_released_ignored_and_narrow_render_stay_safe() {
    let hit_area = HitAreaService::new();
    let mut ui = CoverContinueUi::init(&hit_area);
    ui.start("Saved Game".to_string());

    assert_eq!(
      ui.handle_event(&UiEvent::Action(InputActionEvent {
        event_type: InputEventType::Keyboard,
        action: "cover_continue.start".to_string(),
        state: KeyState::Released,
      })),
      None
    );
    assert_eq!(ui.handle_event(&action("home.confirm")), None);
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.start_area,
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      Some(CoverContinueCommand::Start)
    );
    assert_eq!(
      ui.handle_event(&UiEvent::HitArea(HitAreaEvent::Click {
        id: ui.back_area,
        button: MouseButton::Left,
        x: 0,
        y: 0,
      })),
      Some(CoverContinueCommand::Back)
    );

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
    ui.reset();
    assert!(ui.continue_game.is_empty());
  }
}
