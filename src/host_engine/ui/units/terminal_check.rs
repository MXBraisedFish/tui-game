//! Check glyphs, color, pointer support and live key transitions before leaving setup.

use super::page::{host_render_context, join_rich_fragments, t};
use crate::host_engine::app::host::{
  DomainMask, HostCommand, HostContext, HostEnv, HostEvent, on_demand,
};
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, OcclusionScope, RenderSurface, TargetFps, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui::{
  ActionButton, ActionButtonTone, ButtonRow, ButtonRowEvent, HitAreaEvent, HitAreaId, MenuList,
  MenuListEvent, MenuListItem, MenuListStyle, PageScaffold, PageScaffoldSpec, ScrollDirection,
  TextWrapMode, UiHost, UiRenderContext,
};
use crate::host_engine::services::{
  BorderStyle, DrawTextParams, EventEnvelope, EventSeq, Key, KeyState, LayerBand, LayerId,
  MouseButton, MouseEventKind, Rect, RichTextParams, TerminalColor, TextAlign, TextColor,
  TextDirection, TextMode, ViewportId, WindowEvent, measure_draw_text_size,
  measure_draw_text_width, next_event_seq,
};
use std::{
  collections::HashMap,
  time::{Duration, Instant},
};

const SAMPLE: &str = "你好 World 🌍 ȧb عربى";
const PULSE: Duration = Duration::from_millis(180);
const CYAN: TextColor = TextColor::Terminal(TerminalColor::BrightCyan);
const KEYS: &[&[(Key, &str)]] = &[
  &[
    (Key::Esc, "Esc"),
    (Key::Fn(1), "F1"),
    (Key::Fn(2), "F2"),
    (Key::Fn(3), "F3"),
    (Key::Fn(4), "F4"),
    (Key::Fn(5), "F5"),
  ],
  &[
    (Key::W, "W"),
    (Key::A, "A"),
    (Key::S, "S"),
    (Key::D, "D"),
    (Key::Up, "↑"),
    (Key::Left, "←"),
    (Key::Down, "↓"),
    (Key::Right, "→"),
  ],
  &[(Key::Space, "Space"), (Key::Enter, "Enter")],
  &[
    (Key::LeftShift, "LShift"),
    (Key::LeftCtrl, "LCtrl"),
    (Key::LeftAlt, "LAlt"),
  ],
  &[
    (Key::RightShift, "RShift"),
    (Key::RightCtrl, "RCtrl"),
    (Key::RightAlt, "RAlt"),
  ],
];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
  Unicode,
  Color,
  Mouse,
  Keyboard,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Lamp {
  Key(Key),
  Mouse(MouseButton),
  WheelUp,
  WheelDown,
}

/// A setup wizard that reports choices but never changes device settings directly.
///
/// # Fields
///
/// * `first_setup` - Choose quit or return when setup is declined.
/// * `step` - Active sample or live diagnostic panel.
/// * `host`, `page`, `menu`, `finish` - Per-page controls.
/// * `mouse_box` - Independent target for positive mouse evidence.
/// * `lights` - Held lamps with no deadline and temporary lamps with a deadline.
/// * `finished` - Guard against two completions within one input batch.
pub(crate) struct TerminalCheckUnit {
  first_setup: bool,
  step: Step,
  host: UiHost,
  page: PageScaffold,
  menu: MenuList,
  finish: ButtonRow,
  mouse_box: HitAreaId,
  lights: HashMap<Lamp, Option<Instant>>,
  finished: bool,
}
impl TerminalCheckUnit {
  /// Start with the Unicode sample.
  pub(crate) fn new(first_setup: bool) -> Self {
    let mut host = UiHost::new();
    Self {
      first_setup,
      step: Step::Unicode,
      page: PageScaffold::new(&mut host),
      menu: MenuList::new(
        &mut host,
        vec![],
        MenuListStyle {
          row_gap: 1,
          ..Default::default()
        },
      ),
      finish: ButtonRow::new(&mut host, vec![], Default::default()),
      mouse_box: host.hit_areas_mut().create(Default::default()),
      host,
      lights: HashMap::new(),
      finished: false,
    }
  }
  /// Use the same raw key stream across steps so an activation cannot be replayed as a shortcut.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("terminal-check", region, LayerBand::Session, 100)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
      .with_mouse_enabled(true)
      .with_raw_key_capture(true)
      .with_ime_lock(true)
  }
}
impl AppUnit<HostEnv, HostEvent, HostCommand> for TerminalCheckUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group()));
    self.refresh(ctx.env());
    ctx.request_render();
  }
  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    if self.finished {
      return;
    }
    match &event.payload {
      UnitEvent::Key(k) => {
        if self.step == Step::Keyboard {
          if KEYS
            .iter()
            .flat_map(|row| row.iter())
            .any(|(key, _)| *key == k.key)
          {
            self.light(
              ctx,
              Lamp::Key(k.key),
              k.state,
              !ctx.env().input_backend_status.capabilities.real_key_release,
            );
          }
          if k.state == KeyState::Pressed {
            match k.key {
              Key::Esc => self.cancel(ctx),
              Key::Fn(10) => self.complete(ctx),
              _ => {}
            }
          }
        } else if k.state == KeyState::Pressed {
          match k.key {
            Key::Esc => self.cancel(ctx),
            Key::Up if self.step != Step::Mouse => {
              self.menu.focus_prev();
              ctx.request_render();
            }
            Key::Down if self.step != Step::Mouse => {
              self.menu.focus_next();
              ctx.request_render();
            }
            Key::Enter | Key::Space => {
              if let Some(index) = self.menu.activate_selected() {
                self.choose(ctx, index);
              }
            }
            _ => {}
          }
        }
      }
      UnitEvent::Pointer(p) => {
        let hits =
          self
            .host
            .handle_pointer(&EventEnvelope::new(event.sequence, event.frame, p.event));
        if self.step == Step::Keyboard {
          match (p.event.kind, p.event.button, p.event.scroll) {
            (MouseEventKind::Press, Some(button), _) => {
              self.light(ctx, Lamp::Mouse(button), KeyState::Pressed, false)
            }
            (MouseEventKind::Release, Some(button), _) => {
              self.light(ctx, Lamp::Mouse(button), KeyState::Released, false)
            }
            (MouseEventKind::Scroll, _, Some(ScrollDirection::Up | ScrollDirection::Down)) => {
              let lamp = if p.event.scroll == Some(ScrollDirection::Up) {
                Lamp::WheelUp
              } else {
                Lamp::WheelDown
              };
              self.light(ctx, lamp, KeyState::Pressed, true);
            }
            _ => {}
          }
          for result in self.finish.handle_hit_events(&hits) {
            if matches!(result, ButtonRowEvent::Activated(0)) {
              self.complete(ctx);
            }
          }
        } else if p.inside_viewport
          && p.event.button == Some(MouseButton::Right)
          && p.event.kind == MouseEventKind::Press
          && !hits
            .iter()
            .any(|hit| matches!(hit.payload, HitAreaEvent::Press { .. }))
        {
          self.cancel(ctx);
        } else if self.step == Step::Mouse
          && hits.iter().any(|hit| match hit.payload {
            HitAreaEvent::HoverEnter { id, .. } => {
              id == self.mouse_box && p.event.kind == MouseEventKind::Move
            }
            HitAreaEvent::Click {
              id,
              button: MouseButton::Left,
              ..
            } => id == self.mouse_box,
            _ => false,
          })
        {
          self.choose(ctx, 0);
        } else {
          for result in self.menu.handle_hit_events(&hits) {
            match result {
              MenuListEvent::Hovered(_) => ctx.request_render(),
              MenuListEvent::Activated(i) => {
                self.choose(ctx, i);
                break;
              }
              _ => {}
            }
          }
        }
      }
      UnitEvent::OcclusionChanged { current, .. } if current.input_blocked => {
        self.reset(ctx, event)
      }
      UnitEvent::FocusChanged { focused: false }
      | UnitEvent::RouteActiveChanged { active: false }
      | UnitEvent::Window(
        WindowEvent::FocusChanged { focused: false } | WindowEvent::BackendChanged(_),
      ) => self.reset(ctx, event),
      UnitEvent::Custom(HostEvent::DomainChanged(mask))
        if mask.contains(DomainMask::I18N) || mask.contains(DomainMask::TERMINAL) =>
      {
        self.refresh(ctx.env());
        ctx.request_render();
      }
      UnitEvent::RouteActiveChanged { active: true } => {
        self.refresh(ctx.env());
        ctx.request_render();
      }
      UnitEvent::ViewportChanged { .. } => ctx.request_render(),
      _ => {}
    }
  }
  fn update_frame(&mut self, ctx: &mut HostContext<'_>, _elapsed: Duration, _alpha: f64) {
    let now = ctx.env().tick_now;
    let count = self.lights.len();
    self.lights.retain(|_, end| end.is_none_or(|at| at > now));
    if self.lights.len() != count {
      if !self.lights.values().any(Option::is_some) {
        ctx.set_target_fps(TargetFps::OnDemand);
      }
      ctx.request_render();
    }
  }
  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let env = ctx.env();
    let label = |key: &str| t(env, "terminal", key);
    let (name, hints) = match self.step {
      Step::Unicode => (
        "unicode",
        vec![
          label("terminal.action.select"),
          label("terminal.action.confirm"),
          label("terminal.action.exit"),
        ],
      ),
      Step::Color => (
        "truecolor",
        vec![
          label("terminal.action.select"),
          label("terminal.action.confirm"),
          label("terminal.action.exit"),
        ],
      ),
      Step::Mouse => (
        "mouse",
        vec![
          label("terminal.action.confirm"),
          label("terminal.action.exit"),
        ],
      ),
      Step::Keyboard => ("keyboard", vec![label("terminal.keyboard.action.hint")]),
    };
    let mut keys = RichTextParams::default();
    for (action, token) in [
      ("terminal.focus_up", "up"),
      ("terminal.focus_down", "down"),
      ("terminal.confirm", "enter"),
      ("terminal.exit", "esc"),
    ] {
      keys
        .key_actions
        .insert(action.into(), vec![vec![token.into()]]);
    }
    let page = PageScaffoldSpec::new(label(&format!("terminal.{name}.title")))
      .with_footer_hints(hints)
      .with_footer_params(Some(keys))
      .with_right_click_back(false);
    let tip = label(&format!("terminal.{name}.tip"));
    let panel = (self.step == Step::Keyboard).then(|| Panel::new(env));
    let mut render = host_render_context(ctx, surface);
    let layer = render.ensure_primary_layer(0, true, None);
    render.clear_primary_layer();
    self.host.begin_render();
    let body = self
      .page
      .render(&mut self.host, &mut render, layer, &page)
      .body_rect;
    if body.width != 0 && body.height != 0 {
      let mut canvas = Canvas {
        render: &mut render,
        layer,
        body,
      };
      if let Some(panel) = panel {
        let button = Rect {
          y: body.y + body.height - 1,
          height: 1,
          ..body
        };
        canvas.body.height -= 1;
        panel.draw(&mut canvas, &self.lights, &tip);
        self
          .finish
          .render(&mut self.host, canvas.render, layer, button, 2);
      } else {
        let height = self.menu.height() + if self.step == Step::Mouse { 4 } else { 8 };
        let start = body.y + body.height.saturating_sub(height) / 2;
        let mut y = start;
        if self.step == Step::Mouse {
          let width = (measure_draw_text_width(&DrawTextParams::new(0, 0, &tip)).saturating_add(8))
            .min(body.width);
          let x = canvas.render.center_x(width);
          if width >= 3 && body.height >= 3 {
            canvas.render.render.draw_border_rect(
              canvas.render.layers,
              layer,
              x,
              y,
              width,
              3,
              &BorderStyle::Line,
              Some(CYAN),
              None,
              None,
              None,
            );
            canvas.line(y + 1, &tip, None);
            self.host.hit_areas_mut().register_rect(
              self.mouse_box,
              layer,
              Rect {
                x,
                y,
                width,
                height: 3,
              },
              canvas.render.layers,
            );
          }
          y = y.saturating_add(2);
        } else {
          y = y
            .saturating_add(canvas.line(y, &tip, None))
            .saturating_add(1);
          if self.step == Step::Unicode {
            canvas.line(y.saturating_add(1), SAMPLE, None);
          } else {
            canvas.gradient(y);
          }
          y = y.saturating_add(5);
        }
        if y < body.y + body.height {
          self.menu.render(&mut self.host, canvas.render, layer, 0, y);
        }
      }
    }
    self
      .host
      .end_render(EventSeq(next_event_seq()), render.frame_number);
    None
  }
  fn exit(&mut self, _ctx: &mut HostContext<'_>) {
    self.host.hit_areas_mut().remove(self.mouse_box);
    self.menu.dispose(&mut self.host);
    self.finish.dispose(&mut self.host);
    self.page.dispose(&mut self.host);
    debug_assert!(self.host.hit_areas().is_empty());
  }
}
impl TerminalCheckUnit {
  fn refresh(&mut self, env: &HostEnv) {
    let item = |key| MenuListItem::new(t(env, "terminal", key));
    let items = match self.step {
      Step::Unicode => vec![item("terminal.unicode.yes"), item("terminal.unicode.no")],
      Step::Color => vec![
        item("terminal.truecolor.yes"),
        item("terminal.truecolor.no-256"),
        item("terminal.truecolor.no-other"),
      ],
      Step::Mouse => vec![
        MenuListItem::new("").with_enabled(false),
        item("terminal.mouse.no"),
      ],
      Step::Keyboard => {
        self.finish.set_buttons(
          &mut self.host,
          vec![
            ActionButton::new(t(env, "terminal", "terminal.keyboard.confirm"))
              .with_tone(ActionButtonTone::Primary),
          ],
        );
        vec![]
      }
    };
    self.menu.set_items(&mut self.host, items);
  }
  fn choose(&mut self, ctx: &mut HostContext<'_>, index: usize) {
    let (unicode, color, mouse, next) = match (self.step, index) {
      (Step::Unicode, 0) => (Some(true), None, None, Step::Color),
      (Step::Color, 0 | 1) => (
        None,
        Some(if index == 0 { "truecolor" } else { "256" }.to_owned()),
        None,
        Step::Mouse,
      ),
      (Step::Mouse, 0 | 1) => (None, None, Some(index == 0), Step::Keyboard),
      _ => return self.cancel(ctx),
    };
    ctx.emit_command(HostCommand::ApplyTerminalCapabilities {
      unicode,
      color,
      mouse,
    });
    self.step = next;
    self.refresh(ctx.env());
    self.menu.focus_index(usize::from(next == Step::Mouse));
    ctx.request_render();
  }
  fn cancel(&mut self, ctx: &mut HostContext<'_>) {
    self.finished = true;
    ctx.emit_command(if self.first_setup {
      HostCommand::Quit
    } else {
      HostCommand::PopRoute
    });
  }
  fn complete(&mut self, ctx: &mut HostContext<'_>) {
    self.finished = true;
    // TODO(biz-terminal-profile-persist): persist the completed profile in the host.
    ctx.emit_command(HostCommand::CompleteTerminalCheck {
      first_setup: self.first_setup,
    });
  }
  fn reset(&mut self, ctx: &mut HostContext<'_>, event: &EventEnvelope<UnitEvent<HostEvent>>) {
    self.host.cancel_interactions(event.sequence, event.frame);
    self.lights.clear();
    ctx.set_target_fps(TargetFps::OnDemand);
    ctx.request_render();
  }
  /// Update one lamp, retaining a synthetic press through its immediate release.
  ///
  /// # Arguments
  ///
  /// * `ctx` - Owning unit clock and render handle.
  /// * `lamp` - Input control on the panel.
  /// * `state` - Edge reported by the input service.
  /// * `pulse` - Keep the lamp lit for the fallback interval.
  fn light(&mut self, ctx: &mut HostContext<'_>, lamp: Lamp, state: KeyState, pulse: bool) {
    match state {
      KeyState::Pressed => {
        let deadline = pulse.then(|| ctx.env().tick_now + PULSE);
        self.lights.insert(lamp, deadline);
        if pulse {
          ctx.set_target_fps(TargetFps::limited(60).expect("nonzero diagnostic rate"));
        }
      }
      KeyState::Released if !pulse => {
        self.lights.remove(&lamp);
      }
      _ => return,
    }
    ctx.request_render();
  }
}

// Keep the diagnostic layout independent of the host environment borrow.
struct Canvas<'a, 'r> {
  render: &'a mut UiRenderContext<'r>,
  layer: LayerId,
  body: Rect,
}
impl Canvas<'_, '_> {
  /// Draw a centered sample and return the occupied rows.
  ///
  /// # Arguments
  ///
  /// * `y` - First row in the primary layer.
  /// * `text` - Localized rich text or a literal sample.
  /// * `fg` - Optional default foreground.
  fn line(&mut self, y: u16, text: &str, fg: Option<TextColor>) -> u16 {
    let height = (self.body.y + self.body.height).saturating_sub(y);
    if height == 0 {
      return 0;
    }
    let mut draw = DrawTextParams::new(0, y, text);
    draw.fg = fg;
    draw.text_mode = TextMode::Auto;
    draw.text_direction = self.render.text_direction;
    draw.line_align = TextAlign::Center;
    draw.max_width = Some(self.body.width);
    draw.max_height = Some(height);
    draw.wrap_mode = TextWrapMode::Auto;
    let size = measure_draw_text_size(&draw);
    draw.x = self.render.center_x(size.width);
    self
      .render
      .render
      .draw_text(self.render.layers, self.layer, &draw);
    size.height
  }
  fn gradient(&mut self, y: u16) {
    const STOPS: [[u8; 3]; 8] = [
      [255, 0, 0],
      [255, 128, 0],
      [255, 255, 0],
      [0, 255, 0],
      [0, 255, 255],
      [0, 0, 255],
      [128, 0, 255],
      [255, 0, 255],
    ];
    let inset = self.render.viewport.width / 5;
    let width = self.render.viewport.width - 2 * inset;
    let height = (self.body.y + self.body.height).saturating_sub(y).min(3);
    if height == 0 {
      return;
    }
    for col in 0..width {
      let pos = f32::from(col) * 7.0 / f32::from(width.saturating_sub(1).max(1));
      let i = (pos as usize).min(6);
      let t = pos - i as f32;
      let [r, g, b] = [0, 1, 2].map(|j| {
        (f32::from(STOPS[i][j]) * (1.0 - t) + f32::from(STOPS[i + 1][j]) * t).round() as u8
      });
      self.render.render.draw_filled_rect(
        self.render.layers,
        self.layer,
        inset + col,
        y,
        1,
        height,
        None,
        None,
        Some(TextColor::ForceRgb { r, g, b }),
      );
    }
  }
  /// Draw one row centered within a device panel without spilling into its neighbor.
  ///
  /// # Arguments
  ///
  /// * `row` - Available horizontal bounds and row position.
  /// * `labels` - Keycaps with their illumination states.
  /// * `heading` - Preserve localized direction for a device heading.
  fn caps(&mut self, row: Rect, labels: &[(&str, bool)], heading: bool) {
    if row.width == 0 || row.y >= self.body.y + self.body.height {
      return;
    }
    let width = labels
      .iter()
      .map(|(label, _)| {
        measure_draw_text_width(&DrawTextParams::new(0, 0, *label)).saturating_add(if heading {
          0
        } else {
          2
        })
      })
      .fold(0u16, u16::saturating_add)
      .saturating_add(labels.len().saturating_sub(1) as u16);
    let mut x = row.x + row.width.saturating_sub(width) / 2;
    for &(label, on) in labels {
      if x >= row.x + row.width {
        break;
      }
      let mut draw = DrawTextParams::new(
        x,
        row.y,
        if heading {
          label.into()
        } else {
          format!("[{label}]")
        },
      );
      draw.text_mode = TextMode::Auto;
      draw.text_direction = if heading {
        self.render.text_direction
      } else {
        TextDirection::Ltr
      };
      draw.max_height = Some(1);
      draw.max_width = Some(row.x + row.width - x);
      draw.wrap_mode = TextWrapMode::None;
      if on {
        draw.bg = Some(CYAN);
        draw.fg = Some(TextColor::Terminal(TerminalColor::Black));
      } else if heading {
        draw.fg = Some(CYAN);
      }
      self
        .render
        .render
        .draw_text(self.render.layers, self.layer, &draw);
      x = x
        .saturating_add(measure_draw_text_width(&draw))
        .saturating_add(1);
    }
  }
}
struct Panel {
  status: Vec<String>,
  keyboard: String,
  mouse: String,
}
impl Panel {
  fn new(env: &HostEnv) -> Self {
    let label = |key: &str| t(env, "terminal", key);
    let backend = &env.input_backend_status;
    let caps = backend.capabilities;
    let state = |key, supported| {
      let text = label(if supported {
        "terminal.keyboard.status.supported"
      } else {
        "terminal.keyboard.status.unsupported"
      });
      label(key).replace("{value:state}", text.strip_prefix("f%").unwrap_or(&text))
    };
    let info = label("terminal.keyboard.status.backend").replace(
      "{value:backend}",
      &format!(
        "{:?} · {:?}",
        backend.active_backend, env.keyboard_enhancement_status
      ),
    );
    let tier = label("terminal.keyboard.status.mouse").replace(
      "{value:tier}",
      &format!("L{}", backend.pointer_tier.level()),
    );
    let row = |parts: &[String]| {
      format!(
        "f%{}",
        join_rich_fragments(parts.iter().map(String::as_str), "    ")
      )
    };
    let mut status = vec![
      row(&[info, tier]),
      row(&[
        state("terminal.keyboard.status.release", caps.real_key_release),
        state("terminal.keyboard.status.repeat", caps.key_repeat),
      ]),
      row(&[
        state("terminal.keyboard.status.modifiers", caps.modifier_sides),
        state("terminal.keyboard.status.focus", caps.confirmed_focus),
      ]),
    ];
    if !caps.real_key_release {
      status.push(label("terminal.keyboard.fallback.pulse"));
    }
    Self {
      status,
      keyboard: label("terminal.keyboard.panel.keyboard"),
      mouse: label("terminal.keyboard.panel.mouse"),
    }
  }
  /// Draw the capability summary and fixed physical device diagrams.
  ///
  /// # Arguments
  ///
  /// * `canvas` - Available cells above the completion button.
  /// * `lights` - Held or pulsing input indicators.
  /// * `tip` - Localized test instructions.
  fn draw(&self, canvas: &mut Canvas<'_, '_>, lights: &HashMap<Lamp, Option<Instant>>, tip: &str) {
    let body = canvas.body;
    let mut y = body.y;
    for label in &self.status {
      y = y.saturating_add(canvas.line(y, label, None));
    }
    y = y.saturating_add(canvas.line(y, tip, None));
    let extra = (body.y + body.height).saturating_sub(y).saturating_sub(6);
    y += extra / 2;
    let keyboard_width = (u32::from(body.width) * 2 / 3) as u16;
    let mouse_width = body.width - keyboard_width;
    let rtl = canvas.render.text_direction == TextDirection::Rtl;
    let keyboard = Rect {
      x: body.x + if rtl { mouse_width } else { 0 },
      y,
      width: keyboard_width,
      height: 1,
    };
    let mouse = Rect {
      x: body.x + if rtl { 0 } else { keyboard_width },
      y,
      width: mouse_width,
      height: 1,
    };
    canvas.caps(keyboard, &[(&self.keyboard, false)], true);
    canvas.caps(mouse, &[(&self.mouse, false)], true);
    for (i, row) in KEYS.iter().enumerate() {
      let caps = row
        .iter()
        .map(|&(key, label)| (label, lights.contains_key(&Lamp::Key(key))))
        .collect::<Vec<_>>();
      canvas.caps(
        Rect {
          y: y.saturating_add(1 + i as u16),
          ..keyboard
        },
        &caps,
        false,
      );
    }
    let button = |key, name| (name, lights.contains_key(&Lamp::Mouse(key)));
    canvas.caps(
      Rect {
        y: y.saturating_add(1),
        ..mouse
      },
      &[
        button(MouseButton::Left, "L"),
        button(MouseButton::Middle, "M"),
        button(MouseButton::Right, "R"),
      ],
      false,
    );
    canvas.caps(
      Rect {
        y: y.saturating_add(2),
        ..mouse
      },
      &[
        ("↑", lights.contains_key(&Lamp::WheelUp)),
        ("↓", lights.contains_key(&Lamp::WheelDown)),
      ],
      false,
    );
    canvas.caps(
      Rect {
        y: y.saturating_add(3),
        ..mouse
      },
      &[
        button(MouseButton::Back, "4"),
        button(MouseButton::Forward, "5"),
      ],
      false,
    );
  }
}

#[cfg(test)]
mod tests {
  use super::super::confirm::test_support::Scene;
  use super::*;
  use crate::host_engine::{
    app::host::tests::input,
    services::{FunnelInputEvent, KeyTransitionKind, PointerEvent},
  };
  fn wizard(first: bool) -> Scene {
    let mut s = Scene::new();
    s.mount(TerminalCheckUnit::spec, TerminalCheckUnit::new(first));
    s
  }
  fn lit(s: &Scene, label: &str) -> bool {
    let (x, y) = s.locate(label);
    s.services
      .layers
      .layer_cell(s.primary(), x, y)
      .unwrap()
      .style
      .background
      == Some(CYAN)
  }
  #[test]
  fn keyboard_only_setup_tests_the_enter_cap_and_completes_only_on_f10() {
    let mut s = wizard(true);
    assert!(s.text().contains("你好 World"));
    assert!(matches!(
      s.key(Key::Enter).commands.as_slice(),
      [(
        _,
        HostCommand::ApplyTerminalCapabilities {
          unicode: Some(true),
          ..
        }
      )]
    ));
    let layer = s.services.layers.layer(s.primary()).unwrap();
    let colors = layer
      .buffer
      .cells_slice()
      .iter()
      .filter(|cell| matches!(cell.style.background, Some(TextColor::ForceRgb { .. })))
      .count();
    assert_eq!(colors, 3 * 72);
    s.key(Key::Down);
    assert!(
      matches!(s.key(Key::Space).commands.as_slice(),[(_,HostCommand::ApplyTerminalCapabilities{color:Some(mode),..})]if mode=="256")
    );
    s.key(Key::Up);
    assert!(matches!(
      s.key(Key::Enter).commands.as_slice(),
      [(
        _,
        HostCommand::ApplyTerminalCapabilities {
          mouse: Some(false),
          ..
        }
      )]
    ));
    let text = s.text();
    for value in [
      "Keyboard & Input Check",
      "pulse fallback",
      "[LShift]",
      "[F4]",
      "[5]",
      "Mouse Tier:",
    ] {
      assert!(text.contains(value), "{text}");
    }
    assert!(!text.contains("f%") && !text.contains("{value:"));
    assert!(s.key(Key::Enter).commands.is_empty());
    assert!(lit(&s, "[Enter]"));
    s.tick(160);
    assert!(lit(&s, "[Enter]"));
    s.tick(20);
    assert!(!lit(&s, "[Enter]"));
    assert!(s.tick(20).next_wakeup_deadline.is_none());
    assert!(s.key(Key::Space).commands.is_empty());
    assert!(matches!(
      s.key(Key::Fn(10)).commands.as_slice(),
      [(_, HostCommand::CompleteTerminalCheck { first_setup: true })]
    ));
    s.tiny();
  }
  #[test]
  fn mouse_evidence_native_edges_wheel_pulse_and_finish_button() {
    let mut s = wizard(false);
    s.services
      .env
      .input_backend_status
      .capabilities
      .real_key_release = true;
    s.key(Key::Enter);
    s.key(Key::Enter);
    let point = s.locate("Click here");
    assert!(matches!(
      s.pointer(point, MouseEventKind::Move, None)
        .commands
        .as_slice(),
      [(
        _,
        HostCommand::ApplyTerminalCapabilities {
          mouse: Some(true),
          ..
        }
      )]
    ));
    s.edge(Key::W, KeyTransitionKind::Press);
    s.tick(20);
    assert!(lit(&s, "[W]"));
    s.tick(240);
    assert!(lit(&s, "[W]"));
    s.edge(Key::W, KeyTransitionKind::Release);
    s.tick(20);
    assert!(!lit(&s, "[W]"));
    s.pointer((8, 8), MouseEventKind::Press, Some(MouseButton::Back));
    assert!(lit(&s, "[4]"));
    s.pointer((8, 8), MouseEventKind::Release, Some(MouseButton::Back));
    assert!(!lit(&s, "[4]"));
    input(
      &mut s.services,
      FunnelInputEvent::Pointer(PointerEvent {
        kind: MouseEventKind::Scroll,
        scroll: Some(ScrollDirection::Up),
        button: None,
        position: Some((8, 8)),
        modifiers: Default::default(),
      }),
    );
    s.tick(20);
    assert!(s.tick(20).next_wakeup_deadline.is_some());
    s.tick(180);
    assert!(s.tick(20).next_wakeup_deadline.is_none());
    let point = s.locate("Confirm & Finish");
    assert!(matches!(
      s.click(point).commands.as_slice(),
      [(_, HostCommand::CompleteTerminalCheck { first_setup: false })]
    ));
  }
  #[test]
  fn declining_or_cancelling_obeys_the_entry_mode() {
    let mut first = wizard(true);
    first.key(Key::Down);
    assert!(matches!(
      first.key(Key::Enter).commands.as_slice(),
      [(_, HostCommand::Quit)]
    ));
    assert!(matches!(
      wizard(false).key(Key::Esc).commands.as_slice(),
      [(_, HostCommand::PopRoute)]
    ));
    assert!(matches!(
      wizard(true)
        .pointer((0, 0), MouseEventKind::Press, Some(MouseButton::Right))
        .commands
        .as_slice(),
      [(_, HostCommand::Quit)]
    ));
  }
}
