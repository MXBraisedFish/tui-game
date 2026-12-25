//! Interactively exercise the Phase 2 UI components in a real terminal.
//!
//! Run with `cargo run --offline --locked --example ui_live_test -- --hook auto`.

use std::{
  io::IsTerminal,
  path::PathBuf,
  process::ExitCode,
  time::{Duration, Instant},
};

use tg_core_fault::{
  HostFault, HostFaultDomain, LifecyclePhase, catch_host_fault, finalize_host_fault,
  install_panic_hook, set_lifecycle_phase,
};
use tg_core_input::{Key, Sequenced};
use tg_service_app_shell::{
  AppShell, AppUnit, CursorAnchor, InputFrameEvent, KeyState, OcclusionPolicy, RenderSurface,
  SessionTimingPolicy, ShellServices, TargetFps, UnitContext, UnitEvent, UnitKeyEvent, UnitSpec,
  UnitTarget, WindowEvent,
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_clipboard::ClipboardService;
use tg_service_compositor::FrameCompositor;
use tg_service_input_capture::{GlobalHookPolicy, InputCaptureService};
use tg_service_input_method::{ImPolicy, InputMethodService};
use tg_service_layout::{DockNode, RegionSize};
use tg_service_presenter::FramePresenter;
use tg_service_terminal::{ForegroundFocusState, TerminalService};
use tg_service_ui::*;

const TICK_FALLBACK: Duration = Duration::from_millis(16);
const MIN_WIDTH: u16 = 60;
const MIN_HEIGHT: u16 = 18;

type Context<'a> = UnitContext<'a, Environment, ()>;
type Shell = AppShell<Environment, Event, ()>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
  RefreshPopup,
}

struct Environment {
  renderer: RenderService,
  effects: EffectService,
  clipboard: ClipboardService,
  popups: PopupService,
  direction: TextDirection,
  popup_dirty: bool,
  quit: bool,
  confirmed_focus: bool,
}

impl Environment {
  fn new() -> Self {
    Self {
      renderer: RenderService::new(),
      effects: EffectService::new(),
      clipboard: ClipboardService::new(),
      popups: PopupService::new(),
      direction: TextDirection::Ltr,
      popup_dirty: false,
      quit: false,
      confirmed_focus: false,
    }
  }

  fn notice(&mut self, spec: PopupSpec) {
    self.popups.enqueue(
      spec
        .with_dismiss_event(PopupDismissEvent::ClickSelf)
        .with_preempt_current(true),
    );
    self.popup_dirty = true;
  }
}

struct Device {
  terminal: TerminalService,
  runtime: AsyncRuntime<TaskStatusEvent>,
  capture: InputCaptureService,
  input: tg_service_input::InputService,
  ime: InputMethodService,
}

impl Device {
  fn new() -> Self {
    let runtime = AsyncRuntime::new();
    Self {
      capture: InputCaptureService::new(runtime.wake_handle()),
      runtime,
      terminal: TerminalService::new(),
      input: tg_service_input::InputService::new(),
      ime: InputMethodService::new(),
    }
  }

  fn start(&mut self, hook: GlobalHookPolicy) -> Result<(), HostFault> {
    self.terminal.enter().map_err(terminal_fault)?;
    self
      .terminal
      .set_title("终端 UI 交互验收")
      .map_err(terminal_fault)?;
    let reader = self
      .terminal
      .take_event_reader()
      .ok_or_else(|| HostFault::error(HostFaultDomain::Boot, "终端事件读取器不可用"))?;
    self
      .capture
      .set_pointer_enabled(self.terminal.capabilities().mouse);
    self.capture.restrict_terminal_shortcut_repeats(true);
    if !self.capture.start(
      &mut self.runtime,
      reader,
      self.terminal.keyboard_enhancement_status(),
      hook,
    ) {
      return Err(HostFault::error(HostFaultDomain::Boot, "输入监听启动失败"));
    }
    match self.terminal.probe_foreground_focus() {
      ForegroundFocusState::Focused => {
        self.input.confirm_initial_focus(true);
      }
      ForegroundFocusState::Unfocused => {
        self.input.confirm_initial_focus(false);
      }
      ForegroundFocusState::Unknown => {}
    }
    Ok(())
  }

  fn close(&mut self) -> Result<(), HostFault> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let capture = catch_host_fault(HostFaultDomain::Shutdown, || {
      self.capture.stop(&mut self.runtime, deadline)
    });
    let ime = catch_host_fault(HostFaultDomain::Shutdown, || {
      self.ime.release_input_method()
    });
    let terminal = catch_host_fault(HostFaultDomain::Shutdown, || {
      if let Some(_reader) = self.terminal.take_event_reader() {
        if !self.terminal.try_exit() {
          TerminalService::force_restore();
        }
        true
      } else {
        self
          .capture
          .defer_terminal_restore(std::mem::take(&mut self.terminal));
        false
      }
    });
    let runtime = catch_host_fault(HostFaultDomain::Shutdown, || {
      self.runtime.shutdown_until(deadline)
    });
    for result in [capture, ime, terminal, runtime] {
      if !result? {
        return Err(HostFault::error(
          HostFaultDomain::Shutdown,
          "终端资源清理未完成",
        ));
      }
    }
    Ok(())
  }
}

fn terminal_fault(error: std::io::Error) -> HostFault {
  HostFault::error(HostFaultDomain::TerminalRender, error.to_string())
}

fn parse_hook(
  args: impl IntoIterator<Item = String>,
) -> Result<Option<GlobalHookPolicy>, &'static str> {
  let mut args = args.into_iter();
  match args.next().as_deref() {
    None => Ok(Some(GlobalHookPolicy::Auto)),
    Some("--help" | "-h") if args.next().is_none() => Ok(None),
    Some("--hook") => {
      let hook = match args.next().as_deref() {
        Some("auto") => GlobalHookPolicy::Auto,
        Some("on") => GlobalHookPolicy::Enabled,
        Some("off") => GlobalHookPolicy::Disabled,
        _ => return Err("--hook 需要 auto、on 或 off"),
      };
      if args.next().is_some() {
        Err("多余的命令行参数")
      } else {
        Ok(Some(hook))
      }
    }
    _ => Err("用法：tg-ui-test [--hook auto|on|off]"),
  }
}

fn main() -> ExitCode {
  let hook = match parse_hook(std::env::args().skip(1)) {
    Ok(Some(hook)) => hook,
    Ok(None) => {
      println!("用法：tg-ui-test [--hook auto|on|off]\nF2 切换方向 · F3 测试弹窗 · F4 退出");
      return ExitCode::SUCCESS;
    }
    Err(error) => {
      eprintln!("{error}");
      return ExitCode::from(2);
    }
  };
  if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
    eprintln!("请在交互式终端运行 UI 验收程序。");
    return ExitCode::from(2);
  }
  let crash_log: PathBuf = std::env::temp_dir().join("tg-ui-live-test-crash.log");
  install_panic_hook(TerminalService::force_restore, crash_log.clone());
  set_lifecycle_phase(LifecyclePhase::Boot);
  let mut device = Device::new();
  let result = catch_host_fault(HostFaultDomain::Boot, || device.start(hook))
    .and_then(|result| result)
    .and_then(|()| {
      set_lifecycle_phase(LifecyclePhase::Runtime);
      catch_host_fault(HostFaultDomain::Runtime, || run(&mut device)).and_then(|result| result)
    });
  set_lifecycle_phase(LifecyclePhase::Shutdown);
  let cleanup = device.close();
  match result.and(cleanup) {
    Ok(()) => ExitCode::SUCCESS,
    Err(fault) => {
      finalize_host_fault("ui-live-test", &fault, &crash_log);
      eprintln!("{fault:?}");
      ExitCode::from(fault.exit_code())
    }
  }
}

fn run(device: &mut Device) -> Result<(), HostFault> {
  let mut env = Environment::new();
  let mut shell = Shell::new();
  let mut layout = LayoutService::new();
  let mut layers = LayerService::new();
  let mut actions = tg_service_action::ActionService::new();
  let mut frames = tg_service_frame::FrameService::new(Instant::now());
  let (width, height) = TerminalService::query_physical_size().map_err(terminal_fault)?;
  layout.resize_physical(width, height);
  layers.resize_physical(width, height);
  let region = layout.allocate_viewport();
  layout.set_dock_tree(Some(DockNode::Slot {
    id: region,
    size: RegionSize::Fill(1),
    visible: true,
  }));
  let mut services = ShellServices {
    layout: &mut layout,
    layers: &mut layers,
    actions: &mut actions,
    frames: &mut frames,
  };
  let timing = SessionTimingPolicy::new().with_target_fps(TargetFps::OnDemand);
  let page = shell.spawn_unit(
    UnitSpec::new("live-page", region, LayerBand::Session, 0)
      .with_timing(timing)
      .with_mouse_enabled(true)
      .with_raw_key_capture(true)
      .with_ime_lock(true),
    Page::new(),
    &mut services,
    &mut env,
  );
  let popup = shell.spawn_unit(
    UnitSpec::new("live-popup", region, LayerBand::SystemPopup, 100)
      .with_timing(timing)
      .with_occlusion(OcclusionPolicy::Transparent)
      .with_mouse_enabled(true)
      .with_pointer_passthrough(true)
      .with_observe_keys(true),
    PopupUnit::default(),
    &mut services,
    &mut env,
  );
  let compositor = FrameCompositor::new();
  let mut presenter = FramePresenter::new();
  let mut previous = Instant::now();
  let result = (|| {
    while !env.quit {
      let now = Instant::now();
      let dt = now.saturating_duration_since(std::mem::replace(&mut previous, now));
      device.input.begin_frame();
      device
        .input
        .ingest_funnel_events(device.capture.drain_funnel_events());
      device.input.poll();
      if let Some(error) = device.capture.drain_errors().into_iter().next() {
        env.notice(PopupSpec::warning(format!("输入监听：{}", error.0)));
      }
      let focus_gained =
        apply_window_events(device.input.frame_events(), &mut services, &mut presenter);
      env.confirmed_focus = device.input.has_confirmed_focus();
      shell.sync_input_actions(&mut services, &device.input);
      let size = services.layout.physical_size();
      let deadline = env.popups.next_deadline_in();
      if deadline.is_some() {
        env.popups.update_with_viewport(dt, size);
      }
      let expires = deadline.is_some_and(|remaining| remaining <= dt);
      let custom = if std::mem::take(&mut env.popup_dirty) || expires {
        vec![(UnitTarget::Unit(popup), Event::RefreshPopup)]
      } else {
        Vec::new()
      };
      let outcome = shell.step_tick(
        now,
        &mut services,
        &mut env,
        device.input.frame_events(),
        custom,
        &[],
      );
      device
        .input
        .set_text_input_active(outcome.text_input_active);
      if outcome.suppress_text_in_frame {
        device.input.suppress_text_for_current_frame();
      }
      let policy = if env.confirmed_focus && outcome.ime_locked {
        ImPolicy::ForceAscii
      } else {
        ImPolicy::Free
      };
      device.ime.set_policy(policy);
      if focus_gained && policy == ImPolicy::ForceAscii {
        device.ime.reconcile_now();
      } else {
        device.ime.update(dt);
      }
      if outcome.should_present && !env.quit {
        let redraw = services.layers.take_render_requested();
        let frame = compositor.compose(services.layers);
        presenter
          .present(
            &frame,
            &mut device.terminal,
            redraw,
            outcome.cursor.filter(|_| device.input.is_focused()),
          )
          .map_err(terminal_fault)?;
        services.layers.clear_dirty_tracking();
        services.frames.record_present(now);
      }
      if !env.quit {
        let external_deadline = [
          Some(if env.popup_dirty {
            now
          } else {
            now + TICK_FALLBACK
          }),
          env
            .popups
            .next_deadline_in()
            .and_then(|delay| now.checked_add(delay)),
          device
            .ime
            .next_retry_in()
            .and_then(|delay| now.checked_add(delay)),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(deadline) = services
          .frames
          .next_wakeup_deadline(now, external_deadline.as_slice())
        {
          device.runtime.wait_until(deadline);
        }
      }
    }
    Ok(())
  })();
  shell.despawn_unit(popup, &mut services, &mut env);
  shell.despawn_unit(page, &mut services, &mut env);
  result
}

fn apply_window_events(
  events: &[Sequenced<InputFrameEvent>],
  services: &mut ShellServices<'_>,
  presenter: &mut FramePresenter,
) -> bool {
  let mut focus_gained = false;
  for event in events {
    match event.event {
      InputFrameEvent::Window(WindowEvent::Resized { width, height }) => {
        services.layout.resize_physical(width, height);
        services.layers.resize_physical(width, height);
        services.frames.mark_global_dirty();
        presenter.request_render();
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused: true }) => focus_gained = true,
      _ => {}
    }
  }
  focus_gained
}

#[derive(Default)]
struct PopupUnit {
  host: UiHost,
  overlay: PopupOverlay,
}

impl AppUnit<Environment, Event, ()> for PopupUnit {
  fn handle_event(&mut self, ctx: &mut Context<'_>, event: &EventEnvelope<UnitEvent<Event>>) {
    match &event.payload {
      UnitEvent::Pointer(pointer) => {
        let pointer = EventEnvelope::new(event.sequence, event.frame, pointer.event);
        let result =
          self
            .overlay
            .handle_pointer(&mut self.host, &pointer, &mut ctx.env_mut().popups);
        if result.consumed {
          ctx.consume_pointer();
        }
        if result.changed {
          ctx.request_render();
        }
      }
      UnitEvent::Key(key) if key.state == KeyState::Pressed => {
        if self.overlay.handle_key_press(&mut ctx.env_mut().popups) {
          ctx.request_render();
        }
      }
      UnitEvent::Custom(Event::RefreshPopup) | UnitEvent::ViewportChanged { .. } => {
        ctx.request_render()
      }
      UnitEvent::Window(WindowEvent::FocusChanged { focused: false }) => {
        self.host.cancel_interactions(event.sequence, event.frame);
      }
      _ => {}
    }
  }

  fn render(
    &mut self,
    ctx: &mut Context<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let (layout, env) = ctx.layout_and_env_mut();
    let mut render = render_context(
      layout,
      &mut env.renderer,
      &mut env.effects,
      surface,
      env.direction,
    );
    self.host.begin_render();
    self
      .overlay
      .render(&mut self.host, &mut render, &env.popups);
    self.host.end_render(EventSeq(0), render.frame_number);
    None
  }

  fn exit(&mut self, _ctx: &mut Context<'_>) {
    self.overlay.dispose(&mut self.host);
  }
}

fn render_context<'a>(
  layout: &'a LayoutService,
  renderer: &'a mut RenderService,
  effects: &'a mut EffectService,
  surface: &'a mut RenderSurface<'_>,
  direction: TextDirection,
) -> UiRenderContext<'a> {
  let (layer_group, band, viewport, frame_number) = (
    surface.layer_group,
    surface.band,
    surface.viewport,
    surface.frame_number,
  );
  UiRenderContext {
    layout,
    layers: surface.layers_mut(),
    render: renderer,
    effect: effects,
    layer_group,
    band,
    viewport,
    frame_number,
    text_direction: direction,
  }
}

const TAB_NAMES: [&str; 4] = [
  "菜单与基础控件",
  "文本输入与输入法",
  "滚动视口",
  "表格与分页",
];
const MODE_NAMES: [&str; 3] = ["确定态", "预览态", "不定态"];
const ORIGINS: [(ProgressFillOrigin, &str); 5] = [
  (ProgressFillOrigin::Start, "逻辑起点"),
  (ProgressFillOrigin::End, "逻辑终点"),
  (ProgressFillOrigin::Left, "左侧"),
  (ProgressFillOrigin::Right, "右侧"),
  (ProgressFillOrigin::Center, "中央"),
];

struct Page {
  host: UiHost,
  scaffold: PageScaffold,
  tabs: TabBar,
  menu: MenuList,
  progress_buttons: ButtonRow,
  progress: f32,
  mode: usize,
  origin: usize,
  phase: f32,
  clicks: u32,
  notices: usize,
  fields: [TextInput; 2],
  field_bounds: [Rect; 2],
  scroll: ScrollView,
  scroll_buttons: ButtonRow,
  table: TablePage,
  recent: String,
}

impl Page {
  fn new() -> Self {
    let mut host = UiHost::new();
    let scaffold = PageScaffold::new(&mut host);
    let tabs = TabBar::new(
      &mut host,
      TAB_NAMES.into_iter().map(TabBarItem::new).collect(),
      TabBarStyle {
        separator: "│".into(),
        ..Default::default()
      },
    );
    let menu = MenuList::new(
      &mut host,
      menu_items(0, 0, 0),
      MenuListStyle {
        align: MenuListAlign::Start,
        ..Default::default()
      },
    );
    let progress_buttons = ButtonRow::new(
      &mut host,
      vec![
        ActionButton::new("-10%"),
        ActionButton::new("+10%").with_tone(ActionButtonTone::Primary),
        ActionButton::new("重置").with_tone(ActionButtonTone::Danger),
        ActionButton::new("禁用按钮").with_enabled(false),
      ],
      Default::default(),
    );
    let field_style = TextInputStyle {
      border: Some(BorderStyle::Circle),
      ..Default::default()
    };
    let fields = [
      TextInput::new(&mut host, TextInputOptions {
        placeholder: "输入中文或英文（最多 40 字）".into(), max_chars: Some(40), ..Default::default()
      }, field_style.clone()),
      TextInput::new(&mut host, TextInputOptions {
        mode: TextInputMode::MultiLine,
        initial_text: "第一行：中文输入演示\nSecond Line: Café 🎮\n第三行：试试 Shift+方向键和鼠标拖拽\n第四行：滚轮跟随编辑光标\n第五行：一条超长内容，按 Home、End 或水平滚轮查看左右两端。".into(),
        ..Default::default()
      }, field_style),
    ];
    let scroll = ScrollView::new(&mut host, Default::default(), Default::default());
    let scroll_buttons = ButtonRow::new(
      &mut host,
      ["定位顶部", "定位底部", "触发弹窗"]
        .into_iter()
        .map(ActionButton::new)
        .collect(),
      Default::default(),
    );
    let table = TablePage::new(&mut host);
    Self {
      host,
      scaffold,
      tabs,
      menu,
      progress_buttons,
      progress: 0.4,
      mode: 0,
      origin: 0,
      phase: 0.0,
      clicks: 0,
      notices: 0,
      fields,
      field_bounds: [Rect::default(); 2],
      scroll,
      scroll_buttons,
      table,
      recent: "等待操作".into(),
    }
  }

  fn focused_field(&self) -> Option<usize> {
    self.fields.iter().position(TextInput::is_focused)
  }

  fn sync_mode(&self, ctx: &mut Context<'_>) {
    ctx.set_text_input_focus(self.focused_field().is_some());
    ctx.set_target_fps(
      if self.tabs.active() == Some(0) && self.mode == 2 && large_enough(ctx.viewport()) {
        TargetFps::Limited(60)
      } else {
        TargetFps::OnDemand
      },
    );
  }

  fn blur(&mut self) {
    for field in &mut self.fields {
      field.set_focused(false);
    }
  }

  fn handle_key(&mut self, ctx: &mut Context<'_>, key: UnitKeyEvent) {
    if key.state != KeyState::Pressed {
      return;
    }
    let direction = ctx.env().direction;
    match key.key {
      Key::Fn(2) => {
        let env = ctx.env_mut();
        env.direction = if direction == TextDirection::Ltr {
          TextDirection::Rtl
        } else {
          TextDirection::Ltr
        };
        env.popup_dirty = true;
      }
      Key::Fn(3) => {
        let (title, message, tone) = [
          ("信息", "可点击关闭的组件通知", PopupTone::Default),
          ("成功", "操作成功完成", PopupTone::Info),
          ("警告", "请检查当前设置", PopupTone::Warning),
          ("错误", "示例错误，无数据受影响", PopupTone::Error),
        ][self.notices % 4];
        self.notices = self.notices.wrapping_add(1);
        ctx
          .env_mut()
          .notice(rich_notice(format!("<b>{title}</b>\n{message}"), tone));
      }
      Key::Fn(4) => ctx.env_mut().quit = true,
      Key::Esc => {
        if self.focused_field().is_some() {
          self.edit(ctx.env_mut(), &TextInputEvent::Edit(EditCommand::Escape));
          ctx.suppress_text_this_frame();
        } else {
          ctx.env_mut().quit = true;
        }
      }
      _ if self.focused_field().is_some() || !large_enough(ctx.viewport()) => return,
      Key::Num(number @ 1..=4) | Key::Numpad(number @ 1..=4) => {
        self.tabs.select(usize::from(number - 1));
      }
      Key::Tab => {
        if key.modifiers.shift {
          self.tabs.select_prev();
        } else {
          self.tabs.select_next();
        }
      }
      other => match self.tabs.active() {
        Some(0) => self.menu_key(other, direction),
        Some(2) => match other {
          Key::Up => {
            self.scroll.scroll_by(0, -1);
          }
          Key::Down => {
            self.scroll.scroll_by(0, 1);
          }
          Key::Left => {
            self.scroll.scroll_by(-2, 0);
          }
          Key::Right => {
            self.scroll.scroll_by(2, 0);
          }
          Key::Home => {
            self.scroll.scroll_to(0, 0);
          }
          Key::End => {
            self.scroll.scroll_to(0, self.scroll.max_scroll().1);
          }
          _ => {}
        },
        Some(3) => self.table.handle_key(other, &mut self.host),
        _ => {}
      },
    }
    self.sync_mode(ctx);
    ctx.request_render();
  }

  fn menu_key(&mut self, key: Key, direction: TextDirection) {
    let previous = matches!(
      (key, direction),
      (Key::Left, TextDirection::Ltr) | (Key::Right, TextDirection::Rtl)
    );
    match key {
      Key::Up => {
        self.menu.focus_prev();
      }
      Key::Down => {
        self.menu.focus_next();
      }
      Key::Left | Key::Right => {
        let item = if previous {
          self.menu.step_prev()
        } else {
          self.menu.step_next()
        };
        if let Some(item) = item {
          self.step_value(item, !previous);
        }
      }
      Key::Enter => {
        if let Some(item) = self.menu.activate_selected() {
          self.activate_menu(item);
        }
      }
      Key::Space => {
        if let Some(button) = self.progress_buttons.activate_selected() {
          self.adjust_progress(button);
        }
      }
      Key::PageUp => {
        self.progress_buttons.focus_prev();
      }
      Key::PageDown => {
        self.progress_buttons.focus_next();
      }
      _ => {}
    }
  }

  fn step_value(&mut self, item: usize, forward: bool) {
    match item {
      4 => self.mode = cycle(self.mode, MODE_NAMES.len(), forward),
      5 => self.origin = cycle(self.origin, ORIGINS.len(), forward),
      _ => return,
    }
    self.menu.set_items(
      &mut self.host,
      menu_items(self.clicks, self.mode, self.origin),
    );
    self.recent = format!("{} / {}", MODE_NAMES[self.mode], ORIGINS[self.origin].1);
  }

  fn activate_menu(&mut self, item: usize) {
    match item {
      0..=2 => {
        self.clicks = self.clicks.saturating_add(1);
        self.menu.set_items(
          &mut self.host,
          menu_items(self.clicks, self.mode, self.origin),
        );
        self.recent = format!("激活菜单第 {} 项", item + 1);
      }
      4 | 5 => self.step_value(item, true),
      _ => {}
    }
  }

  fn adjust_progress(&mut self, index: usize) {
    self.progress = match index {
      0 => (self.progress - 0.1).max(0.0),
      1 => (self.progress + 0.1).min(1.0),
      2 => 0.0,
      _ => return,
    };
    self.recent = format!("进度 {:.0}%", self.progress * 100.0);
  }

  fn edit(&mut self, env: &mut Environment, event: &TextInputEvent) {
    let Some(index) = self.focused_field() else {
      return;
    };
    let field = &mut self.fields[index];
    let outcome = field.handle_text_event(event);
    for action in outcome.actions {
      match action {
        TextInputAction::Submitted(value) => {
          field.commit_edit();
          self.recent = "已提交单行文本".into();
          let mut params = RichTextParams::default();
          params.values.insert("text".into(), value);
          env.notice(PopupSpec::rich(
            "<b>已提交：</b>{value:text}",
            Some(params),
            PopupTone::Info.border_color(),
          ));
        }
        TextInputAction::Cancelled(_) => {
          field.set_focused(false);
          self.recent = "已恢复草稿".into();
        }
        TextInputAction::Copy(text) => {
          let ok = env.clipboard.write_text(&text);
          self.recent = if ok {
            "已复制选区"
          } else {
            "复制失败"
          }
          .into();
          env.notice(if ok {
            PopupSpec::info(&self.recent)
          } else {
            PopupSpec::error(&self.recent)
          });
        }
        TextInputAction::Cut(text) => {
          let ok = env.clipboard.write_text(&text);
          if !ok {
            field.paste(&text);
          }
          self.recent = if ok {
            "已剪切选区"
          } else {
            "剪切失败，已恢复文本"
          }
          .into();
          env.notice(if ok {
            PopupSpec::info(&self.recent)
          } else {
            PopupSpec::error(&self.recent)
          });
        }
        TextInputAction::RequestPaste => {
          let ok = env.clipboard.read_text().is_some_and(|text| {
            field.paste(&text);
            true
          });
          self.recent = if ok {
            "已粘贴"
          } else {
            "没有可读取的剪贴板文本"
          }
          .into();
          env.notice(if ok {
            PopupSpec::info(&self.recent)
          } else {
            PopupSpec::warning(&self.recent)
          });
        }
        TextInputAction::Changed(_) => self.recent = "已编辑".into(),
        TextInputAction::Focused | TextInputAction::Blurred => {}
      }
    }
    if matches!(event, TextInputEvent::Commit { is_paste: true, .. }) {
      self.recent = "已接收终端粘贴".into();
    }
  }

  fn handle_pointer(
    &mut self,
    ctx: &mut Context<'_>,
    event: &EventEnvelope<UnitEvent<Event>>,
    pointer: PointerEvent,
  ) {
    if !large_enough(ctx.viewport()) {
      return;
    }
    let envelope = EventEnvelope::new(event.sequence, event.frame, pointer);
    let hits = self.host.handle_pointer(&envelope);
    let mut redraw = false;
    for event in self.tabs.handle_hit_events(&hits) {
      if matches!(event, TabBarEvent::Selected(_)) {
        self.blur();
        redraw = true;
      }
    }
    if self
      .scaffold
      .handle_hit_events(&hits)
      .contains(&PageScaffoldEvent::Back)
    {
      self.recent = "空白区右键返回".into();
      ctx.env_mut().notice(PopupSpec::info(&self.recent));
      redraw = true;
    }
    match self.tabs.active() {
      Some(0) => {
        for event in self.menu.handle_hit_events(&hits) {
          redraw = true;
          match event {
            MenuListEvent::Activated(index) => self.activate_menu(index),
            MenuListEvent::StepPrev(index) => self.step_value(index, false),
            MenuListEvent::StepNext(index) => self.step_value(index, true),
            MenuListEvent::Hovered(_) => {}
          }
        }
        for event in self.progress_buttons.handle_hit_events(&hits) {
          redraw = true;
          if let ButtonRowEvent::Activated(index) = event {
            self.adjust_progress(index);
          }
        }
      }
      Some(1) => {
        let previous = self.focused_field();
        let mut clicked = None;
        for (index, field) in self.fields.iter_mut().enumerate() {
          let outcome = field.handle_hit_events(&hits);
          if outcome.handled && pointer.kind == MouseEventKind::Press {
            clicked = Some(index);
          }
          redraw |= outcome.redraw;
        }
        if pointer.kind == MouseEventKind::Press && pointer.button == Some(MouseButton::Left) {
          for (index, field) in self.fields.iter_mut().enumerate() {
            if clicked != Some(index) {
              redraw |= field.set_focused(false).redraw;
            }
          }
          if let Some(index) = clicked {
            self.recent = if index == 0 {
              "单行输入已聚焦"
            } else {
              "多行输入已聚焦"
            }
            .into();
          }
        }
        if let Some(direction) = pointer.scroll
          && self.focused_field() == Some(1)
          && pointer.position.is_some_and(|(x, y)| {
            self.field_bounds[1].contains(
              x.saturating_sub(ctx.viewport().x),
              y.saturating_sub(ctx.viewport().y),
            )
          })
        {
          let command = match direction {
            ScrollDirection::Up => EditCommand::MoveUp { select: false },
            ScrollDirection::Down => EditCommand::MoveDown { select: false },
            ScrollDirection::Left => EditCommand::MoveLeft {
              select: false,
              word: false,
            },
            ScrollDirection::Right => EditCommand::MoveRight {
              select: false,
              word: false,
            },
          };
          self.edit(ctx.env_mut(), &TextInputEvent::Edit(command));
          redraw = true;
        }
        if self.focused_field().is_some() && self.focused_field() != previous {
          ctx.suppress_text_this_frame();
        }
      }
      Some(2) => {
        redraw |= !self.scroll.handle_hit_events(&hits).is_empty();
        for event in self.scroll_buttons.handle_hit_events(&hits) {
          redraw = true;
          match event {
            ButtonRowEvent::Activated(0) => {
              self.scroll.scroll_to(0, 0);
            }
            ButtonRowEvent::Activated(1) => {
              self.scroll.scroll_to(0, self.scroll.max_scroll().1);
            }
            ButtonRowEvent::Activated(2) => ctx
              .env_mut()
              .notice(PopupSpec::info("滚动视口中的按钮已命中")),
            _ => {}
          }
        }
      }
      Some(3) => {
        redraw |= self
          .table
          .handle_pointer(&mut self.host, ctx.env_mut(), &hits)
      }
      _ => {}
    }
    if redraw {
      self.sync_mode(ctx);
      ctx.request_render();
    }
  }

  fn draw(&mut self, ctx: &mut UiRenderContext<'_>, confirmed_focus: bool) -> Option<CursorAnchor> {
    self.host.begin_render();
    self
      .host
      .hit_areas_mut()
      .set_blocker_group(Some(ctx.layer_group));
    let layer = ctx.ensure_primary_layer(0, true, None);
    ctx.clear_primary_layer();
    let viewport = ctx.viewport;
    if !large_enough(viewport) {
      self.scroll.release_layer(ctx.layers);
      draw_label(
        ctx,
        layer,
        rect(0, 0, viewport.width, 1),
        "请放大终端窗口（至少 60×18）",
      );
      self.host.end_render(EventSeq(0), ctx.frame_number);
      return None;
    }
    if self.tabs.active() != Some(2) {
      self.scroll.release_layer(ctx.layers);
    }
    let direction = if ctx.text_direction == TextDirection::Ltr {
      "LTR"
    } else {
      "RTL"
    };
    let spec = PageScaffoldSpec::new(format!(
      "组件交互验收 [{direction}]  {}×{}",
      viewport.width, viewport.height
    ))
    .with_body_padding(2, 0)
    .with_footer_hints(vec![
      "f%<b>1–4 / Tab</b> 切页".into(),
      "f%<b>F2</b> 方向".into(),
      "f%<b>F3</b> 弹窗".into(),
      "f%<b>F4 / Esc</b> 退出（编辑时 Esc 还原）".into(),
    ]);
    let body = self
      .scaffold
      .render(&mut self.host, ctx, layer, &spec)
      .body_rect;
    self.tabs.render(
      &mut self.host,
      ctx,
      layer,
      Rect {
        height: body.height.min(2),
        ..body
      },
    );
    let content = rect(
      body.x,
      body.y + body.height.min(2),
      body.width,
      body.height.saturating_sub(2),
    );
    let cursor = if content.height >= 7 {
      match self.tabs.active() {
        Some(0) => {
          self.draw_menu(ctx, layer, content);
          None
        }
        Some(1) => self.draw_fields(ctx, layer, content, confirmed_focus),
        Some(2) => {
          self.draw_scroll(ctx, layer, content);
          None
        }
        Some(3) => {
          self.table.draw(&mut self.host, ctx, layer, content);
          None
        }
        _ => None,
      }
    } else {
      None
    };
    self.host.end_render(EventSeq(0), ctx.frame_number);
    cursor
  }

  fn dispose(&mut self) {
    self.scaffold.dispose(&mut self.host);
    self.tabs.dispose(&mut self.host);
    self.menu.dispose(&mut self.host);
    self.progress_buttons.dispose(&mut self.host);
    self.scroll.dispose(&mut self.host);
    self.scroll_buttons.dispose(&mut self.host);
    for field in &mut self.fields {
      field.dispose(&mut self.host);
    }
    self.table.dispose(&mut self.host);
  }

  fn draw_menu(&mut self, ctx: &mut UiRenderContext<'_>, layer: LayerId, bounds: Rect) {
    self
      .menu
      .render(&mut self.host, ctx, layer, bounds.x, bounds.y);
    if bounds.height < 9 {
      return;
    }
    let bar = ProgressBar::new(ProgressBarStyle {
      origin: ORIGINS[self.origin].0,
      ..Default::default()
    });
    let track = rect(bounds.x, bounds.y + 6, bounds.width, 1);
    if self.mode == 2 {
      bar.render_indeterminate(ctx, layer, track, self.phase);
    } else {
      bar.render(
        ctx,
        layer,
        track,
        self.progress,
        (self.mode == 1).then_some(self.progress + 0.2),
      );
    }
    self.progress_buttons.render(
      &mut self.host,
      ctx,
      layer,
      rect(bounds.x, bounds.y + 7, bounds.width, 1),
      2,
    );
    draw_label(
      ctx,
      layer,
      rect(bounds.x, bounds.y + 8, bounds.width, 1),
      format!(
        "{} · ↑↓ 选菜单，←→ 切值，回车激活 · 翻页键选按钮，空格确认",
        self.recent
      ),
    );
  }

  fn draw_fields(
    &mut self,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    bounds: Rect,
    confirmed_focus: bool,
  ) -> Option<CursorAnchor> {
    self.field_bounds = [
      rect(bounds.x, bounds.y, bounds.width, 3),
      rect(bounds.x, bounds.y + 3, bounds.width, bounds.height - 4),
    ];
    let mut cursor = None;
    for (field, bounds) in self.fields.iter_mut().zip(self.field_bounds) {
      if let Some((x, y)) = field.render(&mut self.host, ctx, layer, bounds) {
        cursor = Some(CursorAnchor::Local { x, y });
      }
    }
    let (focus, policy, detail) = if let Some(index) = self.focused_field() {
      let field = &self.fields[index];
      (
        if index == 0 { "单行" } else { "多行" },
        "Free",
        format!(
          "光标 {} 选区 {:?} 偏移 {:?}",
          field.cursor(),
          field.selection(),
          field.scroll_offset()
        ),
      )
    } else {
      (
        "无",
        if confirmed_focus {
          "ForceAscii"
        } else {
          "Free"
        },
        "光标 — 选区 — 偏移 —".into(),
      )
    };
    draw_label(
      ctx,
      layer,
      rect(bounds.x, bounds.y + bounds.height - 1, bounds.width, 1),
      format!("焦点：{focus} · IME：{policy} · {detail} · {}", self.recent),
    );
    cursor
  }

  fn draw_scroll(&mut self, ctx: &mut UiRenderContext<'_>, layer: LayerId, bounds: Rect) {
    let outer = Rect {
      height: bounds.height - 1,
      ..bounds
    };
    border(ctx, layer, outer);
    let frame = self.scroll.begin_frame(
      &mut self.host,
      ctx,
      layer,
      inset(outer, 1),
      Size {
        width: 96,
        height: 32,
      },
      1,
    );
    let child = frame.content_layer;
    let ruler = "1234567890".repeat(9);
    draw_label(ctx, child, rect(0, 0, 96, 1), format!("列标尺 {ruler}"));
    self
      .scroll_buttons
      .render(&mut self.host, ctx, child, rect(0, 1, 56, 1), 1);
    for row in 2..32 {
      draw_label(
        ctx,
        child,
        rect(0, row, 96, 1),
        format!(
          "f%<fg:cyan>{:02}</fg> · 滚动视口内容：横向滚动查看右端。　标记 {}",
          row - 1,
          row
        ),
      );
    }
    self.scroll.register_wheel_area(&mut self.host, ctx.layers);
    draw_label(
      ctx,
      layer,
      rect(bounds.x, bounds.y + bounds.height - 1, bounds.width, 1),
      format!(
        "滚动偏移 {:?} / {:?} · 滚轮、滚动条或方向键",
        self.scroll.scroll_offset(),
        self.scroll.max_scroll()
      ),
    );
  }
}

impl AppUnit<Environment, Event, ()> for Page {
  fn handle_event(&mut self, ctx: &mut Context<'_>, event: &EventEnvelope<UnitEvent<Event>>) {
    match &event.payload {
      UnitEvent::Key(key) => self.handle_key(ctx, *key),
      UnitEvent::Pointer(pointer) => self.handle_pointer(ctx, event, pointer.event),
      UnitEvent::Text(TextInputEvent::Edit(EditCommand::Escape)) => {}
      UnitEvent::Text(text) => {
        if self.focused_field().is_some() {
          self.edit(ctx.env_mut(), text);
          self.sync_mode(ctx);
          ctx.request_render();
        }
      }
      UnitEvent::ViewportChanged { current, .. } => {
        if !large_enough(*current) {
          self.blur();
        }
        self.sync_mode(ctx);
        ctx.request_render();
      }
      UnitEvent::Window(WindowEvent::FocusChanged { focused }) => {
        if !focused {
          self.host.cancel_interactions(event.sequence, event.frame);
        }
        ctx.request_render();
      }
      _ => {}
    }
  }

  fn update_frame(&mut self, _ctx: &mut Context<'_>, frame_dt: Duration, _alpha: f64) {
    if self.tabs.active() == Some(0) && self.mode == 2 {
      self.phase = (self.phase + frame_dt.as_secs_f32() * 0.65).rem_euclid(1.0);
    }
  }

  fn render(
    &mut self,
    ctx: &mut Context<'_>,
    surface: &mut RenderSurface<'_>,
  ) -> Option<CursorAnchor> {
    let (layout, env) = ctx.layout_and_env_mut();
    let mut render = render_context(
      layout,
      &mut env.renderer,
      &mut env.effects,
      surface,
      env.direction,
    );
    self.draw(&mut render, env.confirmed_focus)
  }

  fn exit(&mut self, _ctx: &mut Context<'_>) {
    self.dispose();
  }
}

fn menu_items(clicks: u32, mode: usize, origin: usize) -> Vec<MenuListItem> {
  let mut values = RichTextParams::default();
  values.values.insert("counter".into(), clicks.to_string());
  vec![
    MenuListItem::new("普通菜单项"),
    MenuListItem::new("f%<fg:cyan><b>彩色粗体项</b></fg>"),
    MenuListItem::new("f%动态计数：{value:counter}").with_rich_params(values),
    MenuListItem::new("禁用菜单项").with_enabled(false),
    MenuListItem::new("进度模式").with_value(MODE_NAMES[mode]),
    MenuListItem::new("填充起点").with_value(ORIGINS[origin].1),
  ]
}

fn rich_notice(text: String, tone: PopupTone) -> PopupSpec {
  PopupSpec::rich(text, None, tone.border_color()).with_line_align(TextAlign::Center)
}

fn cycle(index: usize, count: usize, forward: bool) -> usize {
  if forward {
    (index + 1) % count
  } else {
    (index + count - 1) % count
  }
}

fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
  Rect {
    x,
    y,
    width,
    height,
  }
}

fn inset(rectangle: Rect, amount: u16) -> Rect {
  rect(
    rectangle.x + amount,
    rectangle.y + amount,
    rectangle.width.saturating_sub(amount * 2),
    rectangle.height.saturating_sub(amount * 2),
  )
}

fn large_enough(viewport: Rect) -> bool {
  viewport.width >= MIN_WIDTH && viewport.height >= MIN_HEIGHT
}

fn draw_label(
  ctx: &mut UiRenderContext<'_>,
  layer: LayerId,
  bounds: Rect,
  text: impl Into<String>,
) {
  if bounds.width == 0 || bounds.height == 0 {
    return;
  }
  let params = DrawTextParams {
    text_mode: TextMode::Auto,
    text_direction: ctx.text_direction,
    max_width: Some(bounds.width),
    max_height: Some(bounds.height),
    wrap_mode: TextWrapMode::None,
    ..DrawTextParams::new(bounds.x, bounds.y, text)
  };
  ctx.render.draw_text(ctx.layers, layer, &params);
}

fn border(ctx: &mut UiRenderContext<'_>, layer: LayerId, bounds: Rect) {
  ctx.render.draw_border_rect(
    ctx.layers,
    layer,
    bounds.x,
    bounds.y,
    bounds.width,
    bounds.height,
    &BorderStyle::Circle,
    Some(TextColor::Terminal(TerminalColor::White)),
    None,
    None,
    None,
  );
}

struct TablePage {
  full_rows: Vec<DataTableRow>,
  table: DataTable,
  controls: ButtonRow,
  pager: PaginationBar,
  pages: PageWindow,
  selection: TableSelectionMode,
  overflow: TableOverflow,
  framed: bool,
}

impl TablePage {
  fn new(host: &mut UiHost) -> Self {
    let full_rows: Vec<_> = (0..24)
      .map(|index| {
        let action = ["移动", "旋转", "暂停", "保存", "帮助", "返回"][index % 6];
        let primary = ["左箭头", "空格", "P", "Ctrl+S", "F1", "Esc"][index % 6];
        let mut row = DataTableRow::new([
          format!("{:02}", index + 1),
          format!("f%<fg:cyan>{action}</fg>"),
          primary.into(),
          format!(
            "备用按键 · 动作 {} 的较长说明，用于验证宽字符省略",
            index + 1
          ),
        ]);
        row.enabled = index % 8 != 4;
        row
      })
      .collect();
    let pages = PageWindow::new(full_rows.len(), 6);
    let selection = TableSelectionMode::Row;
    let overflow = TableOverflow::Ellipsis;
    let framed = true;
    let table = make_table(
      &full_rows[pages.current_range()],
      selection,
      overflow,
      framed,
    );
    let controls = ButtonRow::new(
      host,
      ["行 / 单元格", "省略 / 裁切", "表头 / 边框"]
        .into_iter()
        .map(ActionButton::new)
        .collect(),
      Default::default(),
    );
    let pager = PaginationBar::new(host, Default::default());
    Self {
      full_rows,
      table,
      controls,
      pager,
      pages,
      selection,
      overflow,
      framed,
    }
  }

  fn rebuild(&mut self, host: &mut UiHost) {
    let selected = self.table.selected_row();
    let cell = self.table.selected_cell();
    self.table.dispose(host);
    self.table = make_table(
      &self.full_rows[self.pages.current_range()],
      self.selection,
      self.overflow,
      self.framed,
    );
    if let Some((row, col)) = cell
      && self.table.select_cell(row, col)
    {
      return;
    }
    if let Some(row) = selected {
      self.table.select_row(row);
    }
  }

  fn page(&mut self, host: &mut UiHost, forward: bool) {
    let page = self.pages.page_index();
    if forward {
      self.pages.next_page();
    } else {
      self.pages.prev_page();
    }
    if self.pages.page_index() != page {
      self
        .table
        .set_rows(host, self.full_rows[self.pages.current_range()].to_vec());
      self.table.home();
    }
  }

  fn handle_key(&mut self, key: Key, host: &mut UiHost) {
    match key {
      Key::Up => {
        self.table.move_up();
      }
      Key::Down => {
        self.table.move_down();
      }
      Key::Left => {
        self.table.move_left();
      }
      Key::Right => {
        self.table.move_right();
      }
      Key::Home => {
        self.table.home();
      }
      Key::End => {
        self.table.end();
      }
      Key::PageUp => self.page(host, false),
      Key::PageDown => self.page(host, true),
      _ => {}
    }
  }

  fn handle_pointer(
    &mut self,
    host: &mut UiHost,
    env: &mut Environment,
    hits: &[EventEnvelope<HitAreaEvent>],
  ) -> bool {
    let mut redraw = false;
    for event in self.controls.handle_hit_events(hits) {
      redraw = true;
      match event {
        ButtonRowEvent::Activated(0) => {
          self.selection = if self.selection == TableSelectionMode::Row {
            TableSelectionMode::Cell
          } else {
            TableSelectionMode::Row
          };
          self.rebuild(host);
        }
        ButtonRowEvent::Activated(1) => {
          self.overflow = if self.overflow == TableOverflow::Ellipsis {
            TableOverflow::Clip
          } else {
            TableOverflow::Ellipsis
          };
          self.rebuild(host);
        }
        ButtonRowEvent::Activated(2) => {
          self.framed = !self.framed;
          self.rebuild(host);
        }
        _ => {}
      }
    }
    for event in self.pager.handle_hit_events(hits) {
      redraw = true;
      self.page(host, event == PaginationBarEvent::NextPage);
    }
    for event in self.table.handle_hit_events(hits) {
      redraw = true;
      match event {
        DataTableEvent::SecondaryClicked {
          row,
          col: Some(col),
        } if self.selection == TableSelectionMode::Cell => {
          let global = self.pages.current_range().start + row;
          if let Some(cell) = self
            .full_rows
            .get_mut(global)
            .and_then(|row| row.cells.get_mut(col))
          {
            cell.clear();
            self
              .table
              .set_rows(host, self.full_rows[self.pages.current_range()].to_vec());
            self.table.select_cell(row, col);
            env.notice(PopupSpec::info(format!(
              "已清空第 {} 行、第 {} 列",
              global + 1,
              col + 1
            )));
          }
        }
        DataTableEvent::SecondaryClicked { .. } => {
          env.notice(PopupSpec::warning("请切到单元格模式后右键清除"))
        }
        DataTableEvent::Scrolled(ScrollDirection::Up) => {
          self.table.move_up();
        }
        DataTableEvent::Scrolled(ScrollDirection::Down) => {
          self.table.move_down();
        }
        DataTableEvent::Scrolled(ScrollDirection::Left) => {
          self.table.move_left();
        }
        DataTableEvent::Scrolled(ScrollDirection::Right) => {
          self.table.move_right();
        }
        _ => {}
      }
    }
    redraw
  }

  fn draw(
    &mut self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    bounds: Rect,
  ) {
    let table_height = bounds.height - 2;
    let decoration = if self.framed { 3 } else { 0 };
    let available_rows = usize::from(table_height.saturating_sub(decoration)).clamp(1, 8);
    if self.pages.page_size() != available_rows {
      self.pages.set_page_size(available_rows);
      self
        .table
        .set_rows(host, self.full_rows[self.pages.current_range()].to_vec());
    }
    self.controls.render(
      host,
      ctx,
      layer,
      Rect {
        height: 1,
        ..bounds
      },
      1,
    );
    self.table.render(
      host,
      ctx,
      layer,
      rect(bounds.x, bounds.y + 1, bounds.width, table_height),
    );
    self.pager.render(
      host,
      ctx,
      layer,
      rect(bounds.x, bounds.y + bounds.height - 1, bounds.width, 1),
      &self.pages,
    );
  }

  fn dispose(&mut self, host: &mut UiHost) {
    self.controls.dispose(host);
    self.pager.dispose(host);
    self.table.dispose(host);
  }
}

fn make_table(
  rows: &[DataTableRow],
  selection: TableSelectionMode,
  overflow: TableOverflow,
  framed: bool,
) -> DataTable {
  let columns = [
    ("序号", ColumnWidth::Fixed(5)),
    ("动作", ColumnWidth::Fixed(10)),
    ("主按键", ColumnWidth::Weight(1)),
    ("副按键 / 说明", ColumnWidth::Weight(2)),
  ]
  .into_iter()
  .map(|(label, width)| {
    let mut column = DataTableColumn::new(label, width);
    column.overflow = overflow;
    column
  })
  .collect();
  DataTable::new(
    columns,
    rows.to_vec(),
    selection,
    DataTableStyle {
      border: framed.then_some(BorderStyle::Circle),
      show_header: framed,
      ..Default::default()
    },
  )
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hook_flag_is_strict() {
    let parse = |args: &[&str]| parse_hook(args.iter().map(|arg| (*arg).to_string()));
    assert!(matches!(parse(&[]), Ok(Some(GlobalHookPolicy::Auto))));
    assert!(matches!(
      parse(&["--hook", "on"]),
      Ok(Some(GlobalHookPolicy::Enabled))
    ));
    assert!(matches!(
      parse(&["--hook", "off"]),
      Ok(Some(GlobalHookPolicy::Disabled))
    ));
    assert!(matches!(parse(&["--help"]), Ok(None)));
    assert!(parse(&["--hook", "invalid"]).is_err());
    assert!(parse(&["--hook", "auto", "extra"]).is_err());
  }

  #[test]
  fn main_page_cycles_modes_and_pages_and_disposes_every_area() {
    let mut page = Page::new();
    assert_eq!(page.tabs.active(), Some(0));
    page.step_value(4, false);
    assert_eq!(page.mode, 2);
    page.step_value(4, true);
    assert_eq!(page.mode, 0);
    page.step_value(5, false);
    assert_eq!(page.origin, 4);
    page.adjust_progress(2);
    assert_eq!(page.progress, 0.0);
    page.table.page(&mut page.host, true);
    assert_eq!(page.table.pages.current_range(), 6..12);
    page.table.page(&mut page.host, false);
    assert_eq!(page.table.pages.current_range(), 0..6);
    assert!(large_enough(rect(0, 0, 60, 18)));
    assert!(!large_enough(rect(0, 0, 59, 18)));
    page.dispose();
    assert!(page.host.hit_areas().is_empty());
  }

  #[test]
  fn renders_all_tabs_at_minimum_size_in_both_directions() {
    let mut page = Page::new();
    let mut layout = LayoutService::new();
    let mut layers = LayerService::new();
    layout.resize_physical(MIN_WIDTH, MIN_HEIGHT);
    layers.begin_frame(&layout);
    let viewport = rect(0, 0, MIN_WIDTH, MIN_HEIGHT);
    let layer_group = layers.create_group(viewport, 0);
    for text_direction in [TextDirection::Ltr, TextDirection::Rtl] {
      let mut ctx = UiRenderContext {
        layout: &layout,
        layers: &mut layers,
        render: &mut RenderService::new(),
        effect: &mut EffectService::new(),
        layer_group,
        band: LayerBand::Session,
        viewport,
        frame_number: 1,
        text_direction,
      };
      for tab in 0..4 {
        page.tabs.select(tab);
        page.draw(&mut ctx, true);
        assert!(!page.host.hit_areas().is_empty());
      }
      ctx.viewport = rect(0, 0, 0, 0);
      assert!(page.draw(&mut ctx, true).is_none());
      page.dispose();
      assert!(page.host.hit_areas().is_empty());
      page = Page::new();
    }
  }
}
