//! Production home screen unit with dynamic logo effects, 60Hz repeat navigation, and local pointers.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tg_core_unicode::{display_width, graphemes};

use crate::host_engine::app::host::{HostCommand, HostContext, HostEnv, HostEvent, on_demand};
use crate::host_engine::core::{HostFaultDomain, with_fault_domain};
use crate::host_engine::services::EventEnvelope;
use crate::host_engine::services::app_shell::{
  AppUnit, CursorAnchor, FixedRate, NavRepeater, OcclusionPolicy, OcclusionScope, RenderSurface,
  TargetFps, UnitEvent, UnitSpec,
};
use crate::host_engine::services::ui_nav::FocusRing;
use crate::host_engine::services::{
  ActionMapEntry, DisplayLogoMode, DrawTextParams, HOST_VERSION, KeyState, LayerBand,
  LayoutService, LogSource, MouseButton, MouseEventKind, Rect, RichTextParams, RichTextSegment,
  RichTextService, RuntimeObjectPool, Size, TerminalColor, TextColor, TextStyle, ViewportId,
  measure_text_size, measure_text_width, text_layout, translate_action_bindings,
};
use crate::host_engine::ui::home_logo::{HomeLogo, dynamic_mode_for_cursor};

const HOME_MENU_LEN: usize = 5;
const CONTINUE_MENU_INDEX: usize = 1;
const EXIT_MENU_INDEX: usize = 4;

const REPEAT_INITIAL_DELAY: Duration = Duration::from_millis(350);
const REPEAT_INTERVAL: Duration = Duration::from_millis(70);

const ACTION_UP: &str = "home.up";
const ACTION_DOWN: &str = "home.down";
const ACTION_CONFIRM: &str = "home.confirm";
const ACTION_EXIT: &str = "home.exit";
const ACTION_FOCUS_START: &str = "home.focus_start_game";
const ACTION_FOCUS_CONTINUE: &str = "home.focus_continue_game";
const ACTION_FOCUS_SETTINGS: &str = "home.focus_settings";
const ACTION_FOCUS_ABOUT: &str = "home.focus_about";

const LOGO_LINES: &[&str] = &[
  "████████╗██╗   ██╗██╗     ██████╗  █████╗ ███╗   ███╗███████╗",
  "╚══██╔══╝██║   ██║██║    ██╔════╝ ██╔══██╗████╗ ████║██╔════╝",
  "   ██║   ██║   ██║██║    ██║  ███╗███████║██╔████╔██║█████╗  ",
  "   ██║   ██║   ██║██║    ██║   ██║██╔══██║██║╚██╔╝██║██╔══╝  ",
  "   ██║   ╚██████╔╝██║    ╚██████╔╝██║  ██║██║ ╚═╝ ██║███████╗",
  "   ╚═╝    ╚═════╝ ╚═╝     ╚═════╝ ╚═╝  ╚═╝╚═╝     ╚═╝╚══════╝",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavDirection {
  Up,
  Down,
}

/// Main-slot landing page unit with dynamic logo animations, focus navigation, and local hit rects.
pub(crate) struct HomeUnit {
  focus: FocusRing,
  repeater: NavRepeater<NavDirection>,
  continue_game_name: Option<String>,
  continue_segments: Vec<RichTextSegment>,
  logo: Option<HomeLogo>,
  logo_objects: RuntimeObjectPool,
  menu_rects: [Rect; HOME_MENU_LEN],
}

impl Default for HomeUnit {
  fn default() -> Self {
    Self::new()
  }
}

impl HomeUnit {
  /// Create a home unit ready to be initialized inside an `AppShell`.
  pub(crate) fn new() -> Self {
    Self {
      focus: FocusRing::new(HOME_MENU_LEN, true),
      repeater: NavRepeater::new(REPEAT_INITIAL_DELAY, REPEAT_INTERVAL),
      continue_game_name: None,
      continue_segments: Vec::new(),
      logo: None,
      logo_objects: RuntimeObjectPool::new(),
      menu_rects: [Rect::default(); HOME_MENU_LEN],
    }
  }

  /// Configure the main-slot home unit specification.
  pub(crate) fn spec(region: ViewportId) -> UnitSpec {
    UnitSpec::new("home", region, LayerBand::Session, 100)
      .with_occlusion(OcclusionPolicy::Transparent)
      .with_occlusion_scope(OcclusionScope::Region(region))
      .with_timing(on_demand())
  }

  fn action_entries() -> Vec<ActionMapEntry> {
    vec![
      ActionMapEntry {
        action: ACTION_UP.to_string(),
        description: "Focus previous menu item".to_string(),
        keys: vec![vec!["up".to_string()], vec!["w".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_DOWN.to_string(),
        description: "Focus next menu item".to_string(),
        keys: vec![vec!["down".to_string()], vec!["s".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_CONFIRM.to_string(),
        description: "Confirm selected menu item".to_string(),
        keys: vec![vec!["enter".to_string()], vec!["space".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_EXIT.to_string(),
        description: "Quit application".to_string(),
        keys: vec![vec!["esc".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_FOCUS_START.to_string(),
        description: "Focus start game".to_string(),
        keys: vec![vec!["1".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_FOCUS_CONTINUE.to_string(),
        description: "Focus continue game".to_string(),
        keys: vec![vec!["2".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_FOCUS_SETTINGS.to_string(),
        description: "Focus settings".to_string(),
        keys: vec![vec!["3".to_string()]],
        priority: 0,
      },
      ActionMapEntry {
        action: ACTION_FOCUS_ABOUT.to_string(),
        description: "Focus about".to_string(),
        keys: vec![vec!["4".to_string()]],
        priority: 0,
      },
    ]
  }

  fn hint_params() -> RichTextParams {
    let mut keys = HashMap::new();
    keys.insert("home.focus_start_game".into(), vec![vec!["1".into()]]);
    keys.insert("home.focus_continue_game".into(), vec![vec!["2".into()]]);
    keys.insert("home.focus_settings".into(), vec![vec!["3".into()]]);
    keys.insert("home.focus_about".into(), vec![vec!["4".into()]]);
    keys.insert("home.focus_exit".into(), vec![vec!["esc".into()]]);
    keys.insert(
      "home.focus_up".into(),
      vec![vec!["up".into()], vec!["w".into()]],
    );
    keys.insert(
      "home.focus_down".into(),
      vec![vec!["down".into()], vec!["s".into()]],
    );
    keys.insert(
      "home.confirm".into(),
      vec![vec!["enter".into()], vec!["space".into()]],
    );
    RichTextParams::from_key_actions(&keys)
  }

  fn is_item_enabled(&self, index: usize) -> bool {
    index < HOME_MENU_LEN && (index != CONTINUE_MENU_INDEX || self.continue_game_name.is_some())
  }

  fn selected_index(&self) -> usize {
    self.focus.current().unwrap_or(0)
  }

  fn move_focus(&mut self, direction: NavDirection) {
    let can_continue = self.continue_game_name.is_some();
    let predicate = |idx: usize| idx != CONTINUE_MENU_INDEX || can_continue;
    match direction {
      NavDirection::Up => {
        self.focus.prev_matching(predicate);
      }
      NavDirection::Down => {
        self.focus.next_matching(predicate);
      }
    }
  }

  fn focus_item(&mut self, index: usize, ctx: &mut HostContext<'_>) {
    if self.is_item_enabled(index) && self.focus.current() != Some(index) {
      self.focus.focus(index);
      ctx.request_render();
    }
  }

  fn activate_selected(&self, ctx: &mut HostContext<'_>) {
    let selected = self.selected_index();
    if !self.is_item_enabled(selected) {
      return;
    }
    let i18n = &ctx.env().i18n;
    match selected {
      0 => {
        let label = i18n.get_runtime_text("home", "home.game_list");
        ctx.emit_command(HostCommand::ShowNotice {
          text: format!("{label}: rebuilding in the new UI architecture."),
        });
      }
      CONTINUE_MENU_INDEX => {
        let label = i18n.get_runtime_text("home", "home.countinue");
        ctx.emit_command(HostCommand::ShowNotice {
          text: format!("{label}: rebuilding in the new UI architecture."),
        });
      }
      2 => {
        let label = i18n.get_runtime_text("home", "home.settings");
        ctx.emit_command(HostCommand::ShowNotice {
          text: format!("{label}: rebuilding in the new UI architecture."),
        });
      }
      3 => {
        let label = i18n.get_runtime_text("home", "home.about");
        ctx.emit_command(HostCommand::ShowNotice {
          text: format!("{label}: rebuilding in the new UI architecture."),
        });
      }
      _ => ctx.emit_command(HostCommand::Quit),
    }
  }

  fn refresh_continue_save(&mut self, env: &HostEnv) {
    let resolved = env.storage.continue_game_save().and_then(|slot| {
      let entry = env.package.entry_by_id(&slot.package)?;
      if !entry.enabled {
        return None;
      }
      let title_source = if entry.game_name.is_empty() {
        entry.title
      } else {
        entry.game_name
      };
      let params =
        RichTextParams::from_key_action_maps(&entry.key_actions, &entry.key_default_actions);
      let segments = RichTextService::new()
        .parse(&title_source, Some(&params))
        .segments;
      Some((title_source, segments))
    });

    match resolved {
      Some((name, segments)) => {
        self.continue_game_name = Some(name);
        self.continue_segments = segments;
      }
      None => {
        self.continue_game_name = None;
        self.continue_segments.clear();
        if self.focus.current() == Some(CONTINUE_MENU_INDEX) {
          self.focus.focus(0);
        }
      }
    }
  }

  fn menu_items(&self, env: &HostEnv) -> [String; HOME_MENU_LEN] {
    let i18n = &env.i18n;
    let labels = [
      i18n.get_runtime_text("home", "home.game_list"),
      i18n.get_runtime_text("home", "home.countinue"),
      i18n.get_runtime_text("home", "home.settings"),
      i18n.get_runtime_text("home", "home.about"),
      i18n.get_runtime_text("home", "home.exit"),
    ];
    let selected = self.selected_index();
    std::array::from_fn(|index| {
      if index == CONTINUE_MENU_INDEX && self.continue_game_name.is_none() {
        format!("f%<fg:rgb(85,87,83)>{}</fg>", labels[index])
      } else if index == selected {
        let fg = if index >= EXIT_MENU_INDEX {
          "bright_red"
        } else {
          "bright_cyan"
        };
        format!("f%<fg:{fg}>❯ {} ❮</fg>", labels[index])
      } else {
        labels[index].clone()
      }
    })
  }
}

impl AppUnit<HostEnv, HostEvent, HostCommand> for HomeUnit {
  fn init(&mut self, ctx: &mut HostContext<'_>) {
    let bindings =
      translate_action_bindings(&Self::action_entries()).expect("valid home action bindings");
    ctx.set_actions(bindings);

    let configured_mode = {
      let env = ctx.env_mut();
      let mut profile = env.storage.display_settings_profile().clone();
      if profile.logo_mode == DisplayLogoMode::Order {
        let mode = dynamic_mode_for_cursor(profile.logo_sequence_cursor);
        profile.logo_sequence_cursor = profile.logo_sequence_cursor.wrapping_add(1);
        if let Err(error) = env
          .storage
          .write_display_settings_profile(&profile, &mut env.log)
        {
          env.log.warn_operation_failed(
            LogSource::Storage,
            "advance_logo_cursor",
            "display_settings",
            error.to_string(),
          );
        }
        mode
      } else {
        profile.logo_mode
      }
    };

    let seed = SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .map(|duration| duration.as_nanos() as u64)
      .unwrap_or(0);
    let logo = {
      let env = ctx.env();
      HomeLogo::new(
        configured_mode,
        seed,
        &env.animation,
        &env.random,
        &mut self.logo_objects,
      )
    };
    let is_classic = logo.mode() == DisplayLogoMode::Classic;
    self.logo = Some(logo);

    ctx.set_fixed_rate(Some(FixedRate::hz(60).expect("nonzero home repeat rate")));
    if is_classic {
      ctx.set_target_fps(TargetFps::OnDemand);
    } else {
      ctx.set_target_fps(TargetFps::limited(60).expect("nonzero home dynamic fps"));
    }

    self.refresh_continue_save(ctx.env());
    ctx.request_render();
  }

  fn handle_event(
    &mut self,
    ctx: &mut HostContext<'_>,
    event: &EventEnvelope<UnitEvent<HostEvent>>,
  ) {
    match &event.payload {
      UnitEvent::Action(action) => match (action.action.as_str(), action.state) {
        (ACTION_UP, KeyState::Pressed) => {
          if self.repeater.press(NavDirection::Up) {
            self.move_focus(NavDirection::Up);
            ctx.request_render();
          }
        }
        (ACTION_UP, KeyState::Released) => {
          self.repeater.release(&NavDirection::Up);
        }
        (ACTION_DOWN, KeyState::Pressed) => {
          if self.repeater.press(NavDirection::Down) {
            self.move_focus(NavDirection::Down);
            ctx.request_render();
          }
        }
        (ACTION_DOWN, KeyState::Released) => {
          self.repeater.release(&NavDirection::Down);
        }
        (ACTION_CONFIRM, KeyState::Pressed) => self.activate_selected(ctx),
        (ACTION_EXIT, KeyState::Pressed) => ctx.emit_command(HostCommand::Quit),
        (ACTION_FOCUS_START, KeyState::Pressed) => self.focus_item(0, ctx),
        (ACTION_FOCUS_CONTINUE, KeyState::Pressed) => self.focus_item(CONTINUE_MENU_INDEX, ctx),
        (ACTION_FOCUS_SETTINGS, KeyState::Pressed) => self.focus_item(2, ctx),
        (ACTION_FOCUS_ABOUT, KeyState::Pressed) => self.focus_item(3, ctx),
        _ => {}
      },
      UnitEvent::Pointer(pointer) => {
        let Some((local_x, local_y)) = pointer.local else {
          return;
        };
        let Some(index) = self.menu_rects.iter().enumerate().find_map(|(idx, rect)| {
          (self.is_item_enabled(idx) && rect.contains(local_x, local_y)).then_some(idx)
        }) else {
          return;
        };
        match pointer.event.kind {
          MouseEventKind::Move => self.focus_item(index, ctx),
          MouseEventKind::Press if pointer.event.button == Some(MouseButton::Left) => {
            if self.focus.current() != Some(index) {
              self.focus.focus(index);
              ctx.request_render();
            }
            self.activate_selected(ctx);
          }
          _ => {}
        }
      }
      UnitEvent::OcclusionChanged { current, .. } => {
        if current.input_blocked {
          self.repeater.clear();
        }
      }
      UnitEvent::ViewportChanged { .. }
      | UnitEvent::RouteActiveChanged { active: true }
      | UnitEvent::Custom(HostEvent::PackageScanFinished) => {
        self.refresh_continue_save(ctx.env());
        ctx.request_render();
      }
      _ => {}
    }
  }

  fn update(&mut self, ctx: &mut HostContext<'_>, fixed_dt: Duration) {
    let steps = self.repeater.advance(fixed_dt);
    if steps > 0
      && let Some(direction) = self.repeater.active().copied()
    {
      for _ in 0..steps {
        self.move_focus(direction);
      }
      ctx.request_render();
    }
  }

  fn update_frame(&mut self, ctx: &mut HostContext<'_>, frame_dt: Duration, _alpha: f64) {
    let Some(logo) = self.logo.as_mut() else {
      return;
    };
    if logo.mode() == DisplayLogoMode::Classic {
      return;
    }
    let env = ctx.env();
    // HomeLogo::update advances self.logo_objects.animation on AnimationClock::Ui internally.
    logo.update(
      frame_dt,
      &env.animation,
      &env.random,
      &mut self.logo_objects,
    );
    ctx.request_render();
  }

  fn render(
    &mut self,
    ctx: &mut HostContext<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let viewport = surface.viewport;
    if viewport.width == 0 || viewport.height == 0 {
      self.menu_rects = [Rect::default(); HOME_MENU_LEN];
      return None;
    }

    let bounds = Size {
      width: viewport.width,
      height: viewport.height,
    };
    let env = ctx.env();
    let logo_template = self
      .logo
      .as_ref()
      .map(|logo| logo.template_text(LOGO_LINES))
      .unwrap_or_else(|| LOGO_LINES.join("\n"));
    let logo_size = measure_text_size(&logo_template, None);

    let menu_items = self.menu_items(env);
    let continue_prefix = env.i18n.get_runtime_text("home", "home.countinue");
    let continue_segments = continue_row(
      &continue_prefix,
      &self.continue_segments,
      usize::from(viewport.width),
      self.selected_index() == CONTINUE_MENU_INDEX,
    );

    let mut menu_widths: [u16; HOME_MENU_LEN] =
      std::array::from_fn(|idx| measure_text_width(&menu_items[idx], None));
    if self.continue_game_name.is_some() {
      menu_widths[CONTINUE_MENU_INDEX] = continue_segments
        .iter()
        .map(|segment| display_width(segment.text.as_str()).min(usize::from(u16::MAX)) as u16)
        .sum();
    }
    let menu_xs: [u16; HOME_MENU_LEN] = std::array::from_fn(|idx| {
      LayoutService::resolve_x_in(bounds, LayoutService::ALIGN_CENTER, menu_widths[idx], 0)
    });

    let version_text = format!("f%<fg:rgb(85,87,83)>TUI GAME v{HOST_VERSION}</fg>");
    let version_width = measure_text_width(&version_text, None);
    let hint_params = Self::hint_params();
    let action_hint = format!(
      "f%<fg:rgb(85,87,83)>{}  {}  {}</fg>",
      env.i18n.get_runtime_text("home", "home.action.focus"),
      env.i18n.get_runtime_text("home", "home.action.select"),
      env.i18n.get_runtime_text("home", "home.action.confirm"),
    );
    let hint_width = measure_text_width(&action_hint, Some(&hint_params));

    let menu_height = HOME_MENU_LEN as u16;
    let total_height = logo_size
      .height
      .saturating_add(2)
      .saturating_add(menu_height)
      .saturating_add(2)
      .saturating_add(1)
      .saturating_add(2);
    let start_y = LayoutService::resolve_y_in(bounds, LayoutService::ALIGN_MIDDLE, total_height, 0);
    let logo_x =
      LayoutService::resolve_x_in(bounds, LayoutService::ALIGN_CENTER, logo_size.width, 0);
    let logo_y = self
      .logo
      .as_ref()
      .map_or(start_y, |logo| logo.render_y(start_y));
    let menu_y = start_y.saturating_add(logo_size.height).saturating_add(2);
    let version_y = menu_y.saturating_add(menu_height).saturating_add(2);
    let version_x =
      LayoutService::resolve_x_in(bounds, LayoutService::ALIGN_CENTER, version_width, 0);
    let hint_y = version_y.saturating_add(2);
    let hint_x = LayoutService::resolve_x_in(bounds, LayoutService::ALIGN_CENTER, hint_width, 0);

    self.menu_rects = std::array::from_fn(|idx| {
      if idx == CONTINUE_MENU_INDEX && self.continue_game_name.is_none() {
        Rect::default()
      } else {
        Rect {
          x: menu_xs[idx],
          y: menu_y.saturating_add(idx as u16),
          width: menu_widths[idx],
          height: 1,
        }
      }
    });

    let logo_text = self
      .logo
      .as_ref()
      .map(|logo| logo.render_text(|| style_classic_logo(LOGO_LINES)))
      .unwrap_or_else(|| style_classic_logo(LOGO_LINES));
    let classic_logo = self
      .logo
      .as_ref()
      .is_none_or(|logo| logo.mode() == DisplayLogoMode::Classic);
    let has_continue = self.continue_game_name.is_some();

    with_fault_domain(HostFaultDomain::TerminalRender, || {
      let (group, band) = (surface.layer_group, surface.band);
      let layers = surface.layers_mut();
      let layer = layers.ensure_primary_layer(group, band, 0, true, None);
      layers.clear_layer(layer);

      let renderer = &mut ctx.env_mut().render;
      renderer.draw_text(
        layers,
        layer,
        &DrawTextParams {
          x: logo_x,
          y: logo_y,
          text: logo_text,
          fg: classic_logo.then_some(TextColor::Rgb {
            r: 255,
            g: 165,
            b: 0,
          }),
          ..Default::default()
        },
      );

      for (idx, item) in menu_items.into_iter().enumerate() {
        let row_y = menu_y.saturating_add(idx as u16);
        if row_y >= viewport.height {
          continue;
        }
        if idx == CONTINUE_MENU_INDEX && has_continue {
          let params = DrawTextParams {
            x: menu_xs[idx],
            y: row_y,
            ..Default::default()
          };
          let lines = text_layout::layout_rich_text_segments(&continue_segments, &params);
          renderer.draw_layout_lines(
            layers,
            layer,
            i32::from(params.x),
            i32::from(params.y),
            params.line_align,
            &lines,
          );
          continue;
        }
        renderer.draw_text(
          layers,
          layer,
          &DrawTextParams {
            x: menu_xs[idx],
            y: row_y,
            text: item,
            ..Default::default()
          },
        );
      }

      if version_y < viewport.height {
        renderer.draw_text(
          layers,
          layer,
          &DrawTextParams {
            x: version_x,
            y: version_y,
            text: version_text,
            ..Default::default()
          },
        );
      }

      if hint_y < viewport.height {
        renderer.draw_text(
          layers,
          layer,
          &DrawTextParams {
            x: hint_x,
            y: hint_y,
            text: action_hint,
            params: Some(hint_params),
            ..Default::default()
          },
        );
      }
    });
    None
  }
}

fn style_classic_logo(lines: &[&str]) -> String {
  let plain = lines.join("\n");
  let mut result = String::from("f%");
  let mut in_box = false;

  for ch in plain.chars() {
    let is_box = ch != '█' && ch != ' ' && ch != '\n';
    if is_box && !in_box {
      result.push_str("<fg:white>");
      in_box = true;
    } else if !is_box && in_box {
      result.push_str("</fg>");
      in_box = false;
    }
    result.push(ch);
  }
  if in_box {
    result.push_str("</fg>");
  }
  result
}

fn continue_row(
  prefix: &str,
  title: &[RichTextSegment],
  width: usize,
  selected: bool,
) -> Vec<RichTextSegment> {
  let color = TextColor::Terminal(if selected {
    TerminalColor::BrightCyan
  } else {
    TerminalColor::White
  });
  let host = |text: String| RichTextSegment {
    text,
    style: TextStyle {
      foreground: Some(color),
      ..Default::default()
    },
  };
  let prefix_width = display_width(prefix);
  let markers = selected && width >= prefix_width + 4;
  let mut row = vec![host(if markers {
    format!("❯ {prefix}")
  } else {
    prefix.to_owned()
  })];
  // Reserve marker columns even when unselected so the truncated title width stays stable.
  let budget = width.saturating_sub(prefix_width + 7).min(12);
  let plain = title
    .iter()
    .map(|segment| segment.text.as_str())
    .collect::<String>();
  let line = plain.split(['\r', '\n']).next().unwrap_or_default();
  if budget >= 3 && !line.is_empty() {
    row.push(host(" - ".into()));
    let clipped = display_width(line) > budget;
    let mut remaining = budget - if clipped { 3 } else { 0 };
    let mut end = 0;
    for cluster in graphemes(line) {
      if cluster.display_width > remaining {
        break;
      }
      remaining -= cluster.display_width;
      end += cluster.text.len();
    }
    for segment in title {
      if end == 0 {
        break;
      }
      let mut part = segment.clone();
      part.text.truncate(end.min(part.text.len()));
      end -= part.text.len();
      part.style.foreground.get_or_insert(color);
      row.push(part);
    }
    if clipped {
      row.push(host("...".into()));
    }
  }
  if markers {
    row.push(host(" ❮".into()));
  }
  row
}

#[cfg(test)]
mod tests {
  use std::time::{Duration, Instant};

  use super::*;
  use crate::host_engine::app::EngineServices;
  use crate::host_engine::app::host::{HostRegions, HostShell, close_scene, spawn};
  use crate::host_engine::services::app_shell::{ShellServices, UnitId};
  use crate::host_engine::services::{
    EventSeq, FrameService, FunnelInputEvent, InputBackendKind, InputFrameEvent, Key,
    KeyTransition, KeyTransitionKind, ModifiersState, PackageId, PackageSource, PackageType,
    PointerEvent, Sequenced, next_event_seq,
  };
  use crate::host_engine::ui::units::WindowSizeWarningUnit;

  fn with_home(
    logo_mode: DisplayLogoMode,
    setup: impl FnOnce(&mut EngineServices, &std::path::Path),
    test: impl FnOnce(&mut EngineServices, HostRegions, &mut HostShell, UnitId, Instant),
  ) {
    let root = std::env::temp_dir().join(format!(
      "tg-home-unit-{}-{}",
      std::process::id(),
      next_event_seq(),
    ));
    std::fs::create_dir_all(root.join("data/profiles")).unwrap();
    let mut services = EngineServices::for_test(root.clone());
    let mut profile = services.env.storage.display_settings_profile().clone();
    profile.logo_mode = logo_mode;
    services
      .env
      .storage
      .write_display_settings_profile(&profile, &mut services.env.log)
      .unwrap();
    setup(&mut services, &root);

    let now = Instant::now();
    services.frames = FrameService::new(now);
    services.layout.resize_physical(120, 40);
    let regions = HostRegions::initialize(&mut services.layout, false);
    let mut shell = HostShell::new();
    let home = spawn(
      &mut shell,
      &mut services,
      HomeUnit::spec(regions.main_slot),
      HomeUnit::new(),
    );
    test(&mut services, regions, &mut shell, home, now);
    close_scene(&mut shell, &mut services);
    drop(services);
    std::fs::remove_dir_all(root).unwrap();
  }

  fn push_key(
    services: &mut EngineServices,
    shell: &mut HostShell,
    key: Key,
    kind: KeyTransitionKind,
  ) {
    services.input.begin_frame();
    services.input.push_funnel_event(Sequenced {
      seq: EventSeq(next_event_seq()),
      event: FunnelInputEvent::Key(KeyTransition {
        key,
        kind,
        modifiers: ModifiersState::default(),
        source: InputBackendKind::Mock,
        synthetic: false,
      }),
    });
    services.input.poll();
    shell.sync_input_actions(
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &services.input,
    );
  }

  fn step(
    services: &mut EngineServices,
    shell: &mut HostShell,
    at: Instant,
    frame_events: &[Sequenced<InputFrameEvent>],
  ) -> crate::host_engine::services::app_shell::StepOutcome<HostCommand> {
    shell.step_tick(
      at,
      &mut ShellServices {
        layout: &mut services.layout,
        layers: &mut services.layers,
        actions: &mut services.actions,
        frames: &mut services.frames,
      },
      &mut services.env,
      frame_events,
      vec![],
      &[],
    )
  }

  fn rendered_rows(services: &EngineServices, shell: &HostShell, id: UnitId) -> Vec<String> {
    let group = shell.unit_layer_group(id).unwrap();
    let layer = services
      .layers
      .layer(services.layers.primary_layer(group).unwrap())
      .unwrap();
    (0..layer.buffer.height())
      .map(|y| {
        (0..layer.buffer.width())
          .filter_map(|x| services.layers.layer_cell(layer.id, x, y))
          .map(|cell| cell.text.as_str())
          .collect::<String>()
      })
      .collect()
  }

  fn selected_marker_row(services: &EngineServices, shell: &HostShell, id: UnitId) -> usize {
    rendered_rows(services, shell, id)
      .iter()
      .position(|row| row.contains('❯'))
      .expect("one selected menu row")
  }

  #[test]
  fn skips_unavailable_continue_item_and_selects_it_when_save_exists() {
    // Without a continue save, Down from StartGame (row 0) skips Continue (row 1) to Settings (row 2).
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home);

        push_key(services, shell, Key::Down, KeyTransitionKind::Press);
        step(services, shell, now + Duration::from_millis(10), &[]);
        push_key(services, shell, Key::Down, KeyTransitionKind::Release);
        step(services, shell, now + Duration::from_millis(20), &[]);

        let after_down = selected_marker_row(services, shell, home);
        assert_eq!(after_down, start_row + 2);
      },
    );

    // With a valid scanned package and continue save, Down moves directly to Continue (row 1).
    with_home(
      DisplayLogoMode::Classic,
      |services, root| {
        let dir = root.join("scripts/game/probe");
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        std::fs::write(
          dir.join("package.json"),
          r#"{"mod_id":"probe","manifest_version":[1],"type":"game","version":"1.0","version_code":1,"api_version":"1.0"}"#,
        )
        .unwrap();
        std::fs::write(
          dir.join("display.json"),
          r#"{"title":"Probe","description":"Test","author":"Tester"}"#,
        )
        .unwrap();
        std::fs::write(
          dir.join("game.json"),
          r#"{"name":"Probe","detail":"Test","command":"probe","entry":"main","save_game":true,"language":["en_us"]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("scripts/main.lua"), "return {}").unwrap();
        services
          .env
          .package
          .scan_all(root, &mut services.env.log, "en_us", "missing: {key}");
        let id = PackageId::new(PackageSource::Official, PackageType::Game, "probe").unwrap();
        services
          .env
          .storage
          .write_continue_game_save(&id, serde_json::json!({"ok": true}), &mut services.env.log)
          .unwrap();
      },
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home);

        push_key(services, shell, Key::Down, KeyTransitionKind::Press);
        step(services, shell, now + Duration::from_millis(10), &[]);
        push_key(services, shell, Key::Down, KeyTransitionKind::Release);
        step(services, shell, now + Duration::from_millis(20), &[]);

        let after_down = selected_marker_row(services, shell, home);
        assert_eq!(after_down, start_row + 1);
        assert!(rendered_rows(services, shell, home)[after_down].contains("Probe"));
      },
    );
  }

  #[test]
  fn repeats_navigation_at_60hz_and_clears_repeater_on_input_occlusion() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, regions, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home);

        // Hold Down: immediate move lands on Settings (+2), then 60Hz fixed updates repeat after 350ms.
        push_key(services, shell, Key::Down, KeyTransitionKind::Press);
        step(services, shell, now + Duration::from_millis(16), &[]);
        assert_eq!(selected_marker_row(services, shell, home), start_row + 2);

        // Advance in 16ms ticks past the 350ms initial delay so one repeat moves to About (+3).
        let mut cursor = now + Duration::from_millis(16);
        for _ in 0..23 {
          cursor += Duration::from_millis(16);
          step(services, shell, cursor, &[]);
        }
        assert_eq!(selected_marker_row(services, shell, home), start_row + 3);

        // Spawn an opaque global overlay to block input; HomeUnit must clear its repeater.
        let overlay = spawn(
          shell,
          services,
          WindowSizeWarningUnit::spec(regions.global_overlay),
          WindowSizeWarningUnit::new(95, 24),
        );
        cursor += Duration::from_millis(16);
        step(services, shell, cursor, &[]);
        // Advance well past multiple repeat intervals while occluded.
        for _ in 0..10 {
          cursor += Duration::from_millis(16);
          step(services, shell, cursor, &[]);
        }

        // Removing the overlay leaves selection unchanged at About (+3) with no stale repeat firing.
        let (mut parts, env) = (
          ShellServices {
            layout: &mut services.layout,
            layers: &mut services.layers,
            actions: &mut services.actions,
            frames: &mut services.frames,
          },
          &mut services.env,
        );
        shell.despawn_unit(overlay, &mut parts, env);
        for _ in 0..10 {
          cursor += Duration::from_millis(16);
          step(services, shell, cursor, &[]);
        }
        assert_eq!(selected_marker_row(services, shell, home), start_row + 3);
      },
    );
  }

  #[test]
  fn local_pointer_hover_and_click_emit_notice_and_quit() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        step(services, shell, now, &[]);
        let start_row = selected_marker_row(services, shell, home) as u16;
        let settings_y = start_row + 2;
        let exit_y = start_row + 4;

        // Hover over Settings row (centered at x = 60 in 120-column viewport).
        let hover = Sequenced {
          seq: EventSeq(next_event_seq()),
          event: InputFrameEvent::Pointer(PointerEvent {
            kind: MouseEventKind::Move,
            button: None,
            position: Some((60, settings_y)),
            scroll: None,
            modifiers: ModifiersState::default(),
          }),
        };
        let outcome = step(services, shell, now + Duration::from_millis(16), &[hover]);
        assert!(outcome.commands.is_empty());
        assert_eq!(
          selected_marker_row(services, shell, home),
          usize::from(settings_y)
        );

        // Left-click Settings emits ShowNotice.
        let click_settings = Sequenced {
          seq: EventSeq(next_event_seq()),
          event: InputFrameEvent::Pointer(PointerEvent {
            kind: MouseEventKind::Press,
            button: Some(MouseButton::Left),
            position: Some((60, settings_y)),
            scroll: None,
            modifiers: ModifiersState::default(),
          }),
        };
        let outcome = step(
          services,
          shell,
          now + Duration::from_millis(32),
          &[click_settings],
        );
        assert!(matches!(
          outcome.commands.as_slice(),
          [(id, HostCommand::ShowNotice { .. })] if *id == home
        ));

        // Left-click Exit row emits Quit.
        let click_exit = Sequenced {
          seq: EventSeq(next_event_seq()),
          event: InputFrameEvent::Pointer(PointerEvent {
            kind: MouseEventKind::Press,
            button: Some(MouseButton::Left),
            position: Some((60, exit_y)),
            scroll: None,
            modifiers: ModifiersState::default(),
          }),
        };
        let outcome = step(
          services,
          shell,
          now + Duration::from_millis(48),
          &[click_exit],
        );
        assert_eq!(outcome.commands, vec![(home, HostCommand::Quit)]);
      },
    );
  }

  #[test]
  fn classic_logo_uses_on_demand_and_dynamic_logo_runs_at_60fps() {
    with_home(
      DisplayLogoMode::Classic,
      |_, _| {},
      |services, _, shell, home, now| {
        assert!(step(services, shell, now, &[]).should_present);
        let clock = shell.unit_clock(home).unwrap();
        assert_eq!(
          services.frames.policy(clock).unwrap().target_fps,
          TargetFps::OnDemand
        );
        // Idle Classic home does not redraw when no events occur.
        assert!(!step(services, shell, now + Duration::from_millis(50), &[]).should_present);
      },
    );

    with_home(
      DisplayLogoMode::Neon,
      |_, _| {},
      |services, _, shell, home, now| {
        assert!(step(services, shell, now, &[]).should_present);
        let clock = shell.unit_clock(home).unwrap();
        assert_eq!(
          services.frames.policy(clock).unwrap().target_fps,
          TargetFps::limited(60).unwrap()
        );
        // Dynamic logo advances and requests presentation at 60 FPS cadence.
        assert!(step(services, shell, now + Duration::from_millis(20), &[]).should_present);
      },
    );
  }
}
