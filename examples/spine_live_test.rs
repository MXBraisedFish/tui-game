//! Standalone real-machine verification harness for the overhauled TUI GAME core/service spine.
//!
//! Disconnects all unreviewed legacy services (`storage`, `package`, `i18n`, `lua`, `widget`,
//! `popup`, `animation`, `copy_mode`, `file`, `export`, `image`, `time`, `code_highlight`, `log`)
//! and all existing host UI pages. Exercises all five layers of the refactored input funnel plus
//! the visual, async, and peripheral spines end-to-end:
//! - Layer 1 (Core primitives): `tg-core-input` (re-exported via input/action services),
//!   `tg-core-fault`, `tg-core-geometry`, `tg-core-cache` (via rich text & text layout)
//! - Layer 2 (Capture & degradation): `tg-service-terminal`, `tg-service-input-capture` (L3-L0
//!   pointer tiers, native-first keyboard + side-button supplement)
//! - Layer 3 (Input state machine): `tg-service-input` (single funnel queue, focus guard,
//!   cross-frame key/mouse hold, text-mode single-frame leak suppression)
//! - Layer 4 (Scoped action resolution): `tg-service-action` (`System > Overlay > Page` scopes,
//!   3-key & key+mouse combos, strict preemption without combo-release phantom triggers, overlay
//!   masking & anti-Esc-bleed)
//! - Layer 5 (Cross-source `#seq` merge): `tg-service-async::poll_sequenced_events()` merged with
//!   `InputFrameEvent` and `ActionEvent` by `(EventSeq, phase_rank)`
//! - Visual & desktop boundaries: `tg-service-rich-text`, `tg-service-text-layout`,
//!   `tg-service-layout`, `tg-service-canvas`, `tg-service-layer`, `tg-service-render`,
//!   `tg-service-compositor`, `tg-service-presenter`, `tg-service-clipboard`,
//!   `tg-service-input-method`, `tg-service-system-open`
//!
//! Run with:
//! `cargo run --example spine_live_test --release --locked -- [--hook auto|on|off]`

use std::collections::{BTreeSet, VecDeque};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use tg_core_fault::{
  HostFault, HostFaultDomain, LifecyclePhase, ProcessExitCode, catch_host_fault,
  finalize_host_fault, install_panic_hook, set_lifecycle_phase, with_fault_domain,
};
use tg_core_geometry::{Rect, Size};
use tg_service_action::{
  ActionBinding, ActionEvent, ActionScope, ActionService, InputTrigger, TriggerPattern,
};
use tg_service_async::{
  AsyncJob, AsyncRuntime, TaskCancellation, TaskEmitter, TaskHandle, TaskId, TaskLane,
  TaskStatusEvent, next_event_seq,
};
use tg_service_clipboard::ClipboardService;
use tg_service_compositor::FrameCompositor;
use tg_service_input::{
  EditCommand, EventSeq, InputBackendKind, InputFrameEvent, InputService, Key, KeyState,
  MouseButton, MouseEventKind, PointerTier, ScrollDirection, TextInputEvent, WindowEvent,
  key_token,
};
use tg_service_input_capture::{GlobalHookPolicy, InputCaptureService};
use tg_service_input_method::{ImPolicy, InputMethodService};
use tg_service_layer::{LayerBand, LayerGroupId, LayerId, LayerService, LayerSpec};
use tg_service_layout::LayoutService;
use tg_service_presenter::FramePresenter;
use tg_service_render::{BorderStyle, RenderService};
use tg_service_rich_text::{
  RichTextParams, RichTextService, TextColor, TextMode, TextStyle, parse_text_color,
};
use tg_service_system_open::SystemOpenService;
use tg_service_terminal::TerminalService;
use tg_service_text_layout::{
  DrawTextParams, TextAlign, TextWrapMode, cache_stats as text_layout_cache_stats,
  evict_cache_owner as evict_text_layout_cache,
};

const MAX_LOG_LINES: usize = 12;
const TEXT_SANDBOX_PREFIX_ON: &str = "[打字/IME 沙箱 ON | Esc退出] 缓冲: ";
const TEXT_SANDBOX_PREFIX_OFF: &str = "[按 T 进打字沙箱(首帧抑制't')] 缓冲: ";
const TAB_TITLES: [&str; 4] = [
  "1 漏斗与作用域",
  "2 视觉与缓存",
  "3 异步与序号",
  "4 外设与恢复",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
  Input = 0,
  Visual = 1,
  Async = 2,
  Peripherals = 3,
}

impl Tab {
  fn from_index(index: usize) -> Self {
    match index % 4 {
      0 => Self::Input,
      1 => Self::Visual,
      2 => Self::Async,
      _ => Self::Peripherals,
    }
  }

  fn prev(self) -> Self {
    Self::from_index((self as usize + 3) % 4)
  }

  fn next(self) -> Self {
    Self::from_index((self as usize + 1) % 4)
  }
}

#[derive(Debug)]
enum HarnessEvent {
  Progress {
    id: TaskId,
    percent: u8,
    detail: String,
  },
  Done {
    id: TaskId,
    summary: String,
    finished_at: Instant,
  },
  Status(TaskStatusEvent),
}

impl From<TaskStatusEvent> for HarnessEvent {
  fn from(event: TaskStatusEvent) -> Self {
    Self::Status(event)
  }
}

struct SimulatedJob {
  lane: TaskLane,
  label: &'static str,
  steps: u8,
  step_delay: Duration,
}

impl AsyncJob<HarnessEvent> for SimulatedJob {
  fn lane(&self) -> TaskLane {
    self.lane
  }

  fn run(
    self: Box<Self>,
    id: TaskId,
    events: &TaskEmitter<HarnessEvent>,
    cancellation: &TaskCancellation,
  ) -> Result<(), String> {
    let steps = self.steps.max(1);
    for step in 1..=steps {
      if cancellation.is_cancelled() {
        return Ok(());
      }
      thread::sleep(self.step_delay);
      if cancellation.is_cancelled() {
        return Ok(());
      }
      let percent = ((u16::from(step) * 100) / u16::from(steps)) as u8;
      let _ = events.try_emit_progress(HarnessEvent::Progress {
        id,
        percent,
        detail: format!("{} {step}/{steps}", self.label),
      });
    }
    if !cancellation.is_cancelled() {
      events.emit(HarnessEvent::Done {
        id,
        summary: format!("{} 完成", self.label),
        finished_at: Instant::now(),
      });
    }
    Ok(())
  }
}

#[derive(Clone, Debug)]
struct TrackedTask {
  id: TaskId,
  lane: &'static str,
  label: String,
  state: String,
  percent: u8,
  last_seq: Option<u64>,
}

struct TimelineEntry {
  seq: EventSeq,
  phase_rank: u8,
  text: String,
}

struct SpineServices {
  async_runtime: AsyncRuntime<HarnessEvent>,
  terminal: TerminalService,
  input_capture: InputCaptureService,
  input: InputService,
  actions: ActionService,
  input_method: InputMethodService,
  clipboard: ClipboardService,
  rich_text: RichTextService,
  layout: LayoutService,
  layers: LayerService,
  render: RenderService,
  compositor: FrameCompositor,
  presenter: FramePresenter,
}

struct HarnessState {
  hook_policy: GlobalHookPolicy,
  active_tab: Tab,
  running: bool,
  pointer_enabled: bool,
  basic_clicks_only: bool,
  text_sandbox_mode: bool,
  overlay_open: bool,
  overlay_confirm_count: u32,
  page_ping_count: u32,
  page_esc_count: u32,
  side_button_hits: u32,
  last_side_button: String,
  last_action_summary: String,
  truecolor: bool,
  animate_visual: bool,
  anim_tick: u64,
  clip_child_x: i16,
  clip_child_y: i16,
  dragging_child: bool,
  frame_count: u64,
  last_dirty_rows: usize,
  last_total_rows: usize,
  last_compose_us: u128,
  last_present_us: u128,
  fps_window_start: Instant,
  fps_window_frames: u32,
  measured_fps: f64,
  wakeups: u64,
  last_wakeup_latency_us: Option<u128>,
  held_keys: BTreeSet<String>,
  event_log: VecDeque<String>,
  text_buffer: String,
  text_cursor: usize,
  text_sandbox_line: Option<(u16, u16, u16)>,
  last_mouse: String,
  focus_transitions: u32,
  resize_count: u32,
  capture_errors: VecDeque<String>,
  tasks: VecDeque<TrackedTask>,
  active_handle: Option<(u64, TaskHandle<String>)>,
  next_handle_seq: u64,
  handle_status: String,
  clipboard_preview: String,
  open_link_status: String,
  panic_armed_until: Option<Instant>,
  pending_panic: bool,
  header_layer: Option<LayerId>,
  footer_layer: Option<LayerId>,
  content_layer: Option<LayerId>,
  clip_parent_layer: Option<LayerId>,
  clip_child_layer: Option<LayerId>,
  anim_layer: Option<LayerId>,
  overlay_layer: Option<LayerId>,
  chrome_dirty: bool,
  content_dirty: bool,
  anim_dirty: bool,
  tab_rects: [Rect; 4],
  exit_rect: Rect,
}

impl HarnessState {
  fn new(hook_policy: GlobalHookPolicy, truecolor: bool) -> Self {
    Self {
      hook_policy,
      active_tab: Tab::Input,
      running: true,
      pointer_enabled: true,
      basic_clicks_only: false,
      text_sandbox_mode: false,
      overlay_open: false,
      overlay_confirm_count: 0,
      page_ping_count: 0,
      page_esc_count: 0,
      side_button_hits: 0,
      last_side_button: "尚未命中 (Back/Forward/Extra)".to_string(),
      last_action_summary: "尚无动作事件".to_string(),
      truecolor,
      animate_visual: false,
      anim_tick: 0,
      clip_child_x: 2,
      clip_child_y: 1,
      dragging_child: false,
      frame_count: 0,
      last_dirty_rows: 0,
      last_total_rows: 0,
      last_compose_us: 0,
      last_present_us: 0,
      fps_window_start: Instant::now(),
      fps_window_frames: 0,
      measured_fps: 0.0,
      wakeups: 0,
      last_wakeup_latency_us: None,
      held_keys: BTreeSet::new(),
      event_log: VecDeque::new(),
      text_buffer: String::new(),
      text_cursor: 0,
      text_sandbox_line: None,
      last_mouse: "尚无鼠标事件".to_string(),
      focus_transitions: 0,
      resize_count: 0,
      capture_errors: VecDeque::new(),
      tasks: VecDeque::new(),
      active_handle: None,
      next_handle_seq: 1,
      handle_status: "未创建 TaskHandle".to_string(),
      clipboard_preview: "按 [R] 读取 / [W] 写入测试文本".to_string(),
      open_link_status: "按 [O] 异步打开 https://example.com".to_string(),
      panic_armed_until: None,
      pending_panic: false,
      header_layer: None,
      footer_layer: None,
      content_layer: None,
      clip_parent_layer: None,
      clip_child_layer: None,
      anim_layer: None,
      overlay_layer: None,
      chrome_dirty: true,
      content_dirty: true,
      anim_dirty: true,
      tab_rects: [Rect::default(); 4],
      exit_rect: Rect::default(),
    }
  }

  fn push_log(&mut self, entry: impl Into<String>) {
    if self.event_log.len() >= MAX_LOG_LINES {
      self.event_log.pop_front();
    }
    self.event_log.push_back(entry.into());
  }

  fn mark_all_dirty(&mut self) {
    self.chrome_dirty = true;
    self.content_dirty = true;
    self.anim_dirty = true;
  }

  fn upsert_task(&mut self, task: TrackedTask) {
    if let Some(existing) = self.tasks.iter_mut().find(|item| item.id == task.id) {
      *existing = task;
      return;
    }
    if self.tasks.len() >= 10 {
      self.tasks.pop_front();
    }
    self.tasks.push_back(task);
  }

  fn text_char_len(&self) -> usize {
    self.text_buffer.chars().count()
  }

  fn byte_index_at_char(&self, char_index: usize) -> usize {
    self
      .text_buffer
      .char_indices()
      .nth(char_index)
      .map_or(self.text_buffer.len(), |(idx, _)| idx)
  }

  fn insert_text(&mut self, raw: &str) {
    let sanitized = raw.replace("\r\n", "↵").replace(['\r', '\n'], "↵");
    let insert_chars = sanitized.chars().count();
    let idx = self.byte_index_at_char(self.text_cursor.min(self.text_char_len()));
    self.text_buffer.insert_str(idx, &sanitized);
    self.text_cursor = self.text_cursor.saturating_add(insert_chars);
    let total = self.text_char_len();
    if total > 64 {
      let drop_count = total - 64;
      let start = self.byte_index_at_char(drop_count);
      self.text_buffer.drain(..start);
      self.text_cursor = self.text_cursor.saturating_sub(drop_count);
    }
  }

  fn delete_before_cursor(&mut self) {
    if self.text_cursor == 0 {
      return;
    }
    let end = self.byte_index_at_char(self.text_cursor);
    let start = self.byte_index_at_char(self.text_cursor - 1);
    self.text_buffer.replace_range(start..end, "");
    self.text_cursor -= 1;
  }

  fn delete_at_cursor(&mut self) {
    let total = self.text_char_len();
    if self.text_cursor >= total {
      return;
    }
    let start = self.byte_index_at_char(self.text_cursor);
    let end = self.byte_index_at_char(self.text_cursor + 1);
    self.text_buffer.replace_range(start..end, "");
  }

  fn render_text_with_cursor(&self) -> String {
    if !self.text_sandbox_mode {
      return self.text_buffer.clone();
    }
    let idx = self.byte_index_at_char(self.text_cursor.min(self.text_char_len()));
    let mut out = String::with_capacity(self.text_buffer.len() + 3);
    out.push_str(&self.text_buffer[..idx]);
    out.push('▏');
    out.push_str(&self.text_buffer[idx..]);
    out
  }
}

fn single_binding(trigger: InputTrigger, action: &str, priority: u64) -> ActionBinding {
  ActionBinding {
    pattern: TriggerPattern::single(trigger),
    action: action.to_string(),
    priority,
  }
}

fn combo_binding(triggers: &[InputTrigger], action: &str, priority: u64) -> ActionBinding {
  ActionBinding {
    pattern: TriggerPattern::from_triggers(triggers).expect("valid static combo pattern"),
    action: action.to_string(),
    priority,
  }
}

fn install_system_bindings(actions: &mut ActionService) {
  let mut bindings = vec![
    single_binding(InputTrigger::Key(Key::Fn(4)), "system_exit", 100),
    combo_binding(
      &[InputTrigger::Key(Key::LeftCtrl), InputTrigger::Key(Key::Q)],
      "system_exit",
      100,
    ),
    combo_binding(
      &[InputTrigger::Key(Key::RightCtrl), InputTrigger::Key(Key::Q)],
      "system_exit",
      100,
    ),
    combo_binding(
      &[
        InputTrigger::Key(Key::LeftCtrl),
        InputTrigger::Mouse(MouseButton::Back),
      ],
      "system_prev_tab",
      90,
    ),
    combo_binding(
      &[
        InputTrigger::Key(Key::RightCtrl),
        InputTrigger::Mouse(MouseButton::Back),
      ],
      "system_prev_tab",
      90,
    ),
  ];

  // Register all 4 left/right modifier combinations for the 3-key Ctrl+Shift+P binding.
  for ctrl in [Key::LeftCtrl, Key::RightCtrl] {
    for shift in [Key::LeftShift, Key::RightShift] {
      bindings.push(combo_binding(
        &[
          InputTrigger::Key(ctrl),
          InputTrigger::Key(shift),
          InputTrigger::Key(Key::P),
        ],
        "system_toggle_pointer",
        90,
      ));
    }
  }

  actions.set_bindings(ActionScope::System, bindings);
}

fn install_overlay_bindings(actions: &mut ActionService) {
  actions.set_bindings(
    ActionScope::Overlay,
    vec![
      single_binding(InputTrigger::Key(Key::Esc), "overlay_close", 50),
      single_binding(InputTrigger::Key(Key::Enter), "overlay_confirm", 50),
      single_binding(InputTrigger::Key(Key::NumpadEnter), "overlay_confirm", 50),
    ],
  );
}

fn sync_page_bindings(actions: &mut ActionService, tab: Tab) {
  let mut bindings = vec![
    single_binding(InputTrigger::Key(Key::Num(1)), "tab_1", 10),
    single_binding(InputTrigger::Key(Key::Numpad(1)), "tab_1", 10),
    single_binding(InputTrigger::Key(Key::Num(2)), "tab_2", 10),
    single_binding(InputTrigger::Key(Key::Numpad(2)), "tab_2", 10),
    single_binding(InputTrigger::Key(Key::Num(3)), "tab_3", 10),
    single_binding(InputTrigger::Key(Key::Numpad(3)), "tab_3", 10),
    single_binding(InputTrigger::Key(Key::Num(4)), "tab_4", 10),
    single_binding(InputTrigger::Key(Key::Numpad(4)), "tab_4", 10),
    single_binding(InputTrigger::Key(Key::Q), "page_ping", 5),
    single_binding(InputTrigger::Key(Key::Esc), "page_esc_probe", 5),
    single_binding(InputTrigger::Mouse(MouseButton::Back), "page_prev_tab", 10),
    single_binding(
      InputTrigger::Mouse(MouseButton::Forward),
      "page_next_tab",
      10,
    ),
  ];

  match tab {
    Tab::Input => {
      bindings.extend([
        single_binding(InputTrigger::Key(Key::P), "toggle_pointer", 10),
        single_binding(InputTrigger::Key(Key::B), "toggle_basic_clicks", 10),
        single_binding(InputTrigger::Key(Key::T), "enter_text_sandbox", 10),
        single_binding(InputTrigger::Key(Key::O), "open_overlay_demo", 10),
        single_binding(InputTrigger::Key(Key::C), "clear_input_log", 10),
      ]);
    }
    Tab::Visual => {
      bindings.extend([
        single_binding(InputTrigger::Key(Key::Left), "clip_left", 10),
        single_binding(InputTrigger::Key(Key::Right), "clip_right", 10),
        single_binding(InputTrigger::Key(Key::Up), "clip_up", 10),
        single_binding(InputTrigger::Key(Key::Down), "clip_down", 10),
        single_binding(InputTrigger::Key(Key::M), "visual_toggle_anim", 10),
        single_binding(InputTrigger::Key(Key::C), "visual_toggle_color", 10),
        single_binding(InputTrigger::Key(Key::X), "visual_clear_cache", 10),
      ]);
    }
    Tab::Async => {
      bindings.extend([
        single_binding(InputTrigger::Key(Key::I), "async_io", 10),
        single_binding(InputTrigger::Key(Key::K), "async_compute_burst", 10),
        single_binding(InputTrigger::Key(Key::W), "async_wake_sleep", 10),
        single_binding(InputTrigger::Key(Key::H), "async_handle", 10),
        single_binding(InputTrigger::Key(Key::U), "async_cancel_handle", 10),
        single_binding(InputTrigger::Key(Key::X), "async_cancel_all", 10),
      ]);
    }
    Tab::Peripherals => {
      bindings.extend([
        single_binding(InputTrigger::Key(Key::R), "periph_clip_read", 10),
        single_binding(InputTrigger::Key(Key::W), "periph_clip_write", 10),
        single_binding(InputTrigger::Key(Key::E), "periph_ime_toggle", 10),
        single_binding(InputTrigger::Key(Key::N), "periph_ime_reconcile", 10),
        single_binding(InputTrigger::Key(Key::O), "periph_open_link", 10),
        single_binding(InputTrigger::Key(Key::P), "periph_panic", 10),
      ]);
    }
  }

  actions.set_bindings(ActionScope::Page, bindings);
}

fn switch_tab(services: &mut SpineServices, state: &mut HarnessState, tab: Tab) {
  if state.active_tab == tab {
    return;
  }
  state.active_tab = tab;
  if state.text_sandbox_mode {
    state.text_sandbox_mode = false;
    services.input.set_text_input_active(false);
    let _ = services.actions.set_scope_enabled(ActionScope::Page, true);
  }
  if state.overlay_open {
    close_overlay_demo(services, state);
  }
  state.dragging_child = false;
  state.panic_armed_until = None;
  sync_page_bindings(&mut services.actions, tab);
  state.mark_all_dirty();
}

fn open_overlay_demo(services: &mut SpineServices, state: &mut HarnessState) {
  if state.overlay_open {
    return;
  }
  state.overlay_open = true;
  install_overlay_bindings(&mut services.actions);
  state.mark_all_dirty();
}

fn close_overlay_demo(services: &mut SpineServices, state: &mut HarnessState) {
  state.overlay_open = false;
  services.actions.clear_scope(ActionScope::Overlay);
  if let Some(layer_id) = state.overlay_layer.take() {
    services.layers.remove_layer(layer_id);
  }
  state.mark_all_dirty();
}

fn parse_hook_policy() -> Result<GlobalHookPolicy, String> {
  let mut args = std::env::args().skip(1);
  let mut policy = GlobalHookPolicy::Auto;
  while let Some(arg) = args.next() {
    match arg.as_str() {
      "--help" | "-h" => {
        println!(
          "TUI GAME 新底座 5 层实机验证台\n用法: tg-spine-test [--hook auto|on|off]\n  --hook auto  默认策略（本机 Windows 自动尝试全局钩子，收到证据后切换）\n  --hook on    显式开启全局钩子\n  --hook off   禁用全局钩子（强制走终端原生/基础降级路径）"
        );
        std::process::exit(0);
      }
      "--hook" => {
        let Some(value) = args.next() else {
          return Err("缺少 --hook 参数值（可选 auto | on | off）".to_string());
        };
        policy = match value.to_ascii_lowercase().as_str() {
          "auto" => GlobalHookPolicy::Auto,
          "on" | "enabled" => GlobalHookPolicy::Enabled,
          "off" | "disabled" => GlobalHookPolicy::Disabled,
          other => {
            return Err(format!(
              "无效的 --hook 值 '{other}'（可选 auto | on | off）"
            ));
          }
        };
      }
      other => {
        return Err(format!("未知参数 '{other}'（使用 --help 查看用法）"));
      }
    }
  }
  Ok(policy)
}

fn crash_log_path() -> PathBuf {
  std::env::current_exe()
    .ok()
    .and_then(|exe| exe.parent().map(PathBuf::from))
    .unwrap_or_else(|| PathBuf::from("."))
    .join("spine_live_test_crash.log")
}

fn restore_idle_terminal() {
  if let Some(_exclusive) = TerminalService::new().take_event_reader() {
    TerminalService::force_restore();
  }
}

fn boot_spine(hook_policy: GlobalHookPolicy) -> Result<(SpineServices, HarnessState), HostFault> {
  set_lifecycle_phase(LifecyclePhase::Boot);
  let (width, height) = TerminalService::query_physical_size().unwrap_or((100, 30));
  let mut async_runtime = AsyncRuntime::new();
  let mut input_capture = InputCaptureService::new(async_runtime.wake_handle());
  let mut terminal = TerminalService::new();
  let truecolor = true;
  terminal.apply_capability_profile(Some(true), Some("truecolor"), Some(true));

  with_fault_domain(HostFaultDomain::TerminalRender, || {
    terminal.enter()?;
    terminal.set_title("TUI GAME · 5 层漏斗实机验证台")
  })
  .map_err(|error| {
    HostFault::error(
      HostFaultDomain::TerminalRender,
      format!("进入终端模式失败: {error}"),
    )
  })?;

  let reader = terminal.take_event_reader().ok_or_else(|| {
    HostFault::error(
      HostFaultDomain::TerminalRender,
      "无法获取独占终端事件读锁（可能已被占用）",
    )
  })?;
  input_capture.restrict_terminal_shortcut_repeats(true);
  if !input_capture.start(
    &mut async_runtime,
    reader,
    terminal.keyboard_enhancement_status(),
    hook_policy,
  ) {
    return Err(HostFault::error(
      HostFaultDomain::Boot,
      "输入采集服务启动失败",
    ));
  }

  let layout = LayoutService::with_physical_size(Size { width, height });
  let mut layers = LayerService::new();
  layers.resize_physical(width, height);
  layers.begin_frame(&layout);
  layers.set_background(parse_text_color("#10141c"));

  let mut actions = ActionService::new();
  install_system_bindings(&mut actions);
  sync_page_bindings(&mut actions, Tab::Input);

  let mut state = HarnessState::new(hook_policy, truecolor);
  state.push_log(format!(
    "#{} [Boot] {}x{}, keyboard={:?}, policy={:?}",
    next_event_seq(),
    width,
    height,
    terminal.keyboard_enhancement_status(),
    hook_policy
  ));

  let services = SpineServices {
    async_runtime,
    terminal,
    input_capture,
    input: InputService::new(),
    actions,
    input_method: InputMethodService::new(),
    clipboard: ClipboardService::new(),
    rich_text: RichTextService::new(),
    layout,
    layers,
    render: RenderService::new(),
    compositor: FrameCompositor::new(),
    presenter: FramePresenter::new(),
  };

  Ok((services, state))
}

fn shutdown_spine(services: &mut SpineServices) -> Result<bool, HostFault> {
  set_lifecycle_phase(LifecyclePhase::Shutdown);
  let deadline = Instant::now() + Duration::from_secs(5);
  let mut complete = true;

  if !services
    .input_capture
    .stop(&mut services.async_runtime, deadline)
  {
    complete = false;
  }
  if !services.input_method.release_input_method() {
    complete = false;
  }
  if let Some(_exclusive) = services.terminal.take_event_reader() {
    if !services.terminal.try_exit() {
      TerminalService::force_restore();
      complete = false;
    }
  } else {
    complete = false;
    services
      .input_capture
      .defer_terminal_restore(std::mem::take(&mut services.terminal));
    let _ = writeln!(
      io::stderr(),
      "Shutdown warning: terminal reader timed out; restoration deferred."
    );
  }
  services.async_runtime.stop_admission();
  if !services.async_runtime.shutdown_until(deadline) {
    complete = false;
  }
  set_lifecycle_phase(LifecyclePhase::Stopped);
  Ok(complete)
}

fn color(hex: &str) -> Option<TextColor> {
  parse_text_color(hex)
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
  render: &mut RenderService,
  layers: &mut LayerService,
  layer: LayerId,
  x: u16,
  y: u16,
  max_width: u16,
  text: impl Into<String>,
  mode: TextMode,
  fg: Option<TextColor>,
  bg: Option<TextColor>,
  bold: bool,
) {
  if max_width == 0 {
    return;
  }
  let params = DrawTextParams {
    x,
    y,
    text: text.into(),
    text_mode: mode,
    fg,
    bg,
    wrap_mode: TextWrapMode::Normal,
    max_width: Some(max_width),
    max_height: Some(1),
    overflow_marker: Some("…".to_string()),
    bold,
    ..DrawTextParams::default()
  };
  render.draw_text(layers, layer, &params);
}

fn pointer_tier_label(tier: PointerTier) -> &'static str {
  match tier {
    PointerTier::FullWithSideButtons => "L3 (FullWithSideButtons)",
    PointerTier::TerminalStandard => "L2 (TerminalStandard)",
    PointerTier::BasicClicks => "L1 (BasicClicks)",
    PointerTier::Unavailable => "L0 (Unavailable)",
  }
}

fn render_header(services: &mut SpineServices, state: &mut HarnessState) {
  let width = services.layout.physical_width();
  let height = services.layout.physical_height();
  if width < 20 || height < 8 {
    return;
  }
  let header_bg = color("#1c2433");
  let mut spec = LayerSpec::new(
    LayerGroupId::HOST_CHROME,
    LayerBand::HostChrome,
    Rect {
      x: 0,
      y: 0,
      width,
      height: 3,
    },
  );
  spec.band_priority = 10;
  spec.layer_order = 1;
  spec.opaque = true;
  spec.background = header_bg;
  let layer = match state.header_layer {
    Some(id) => services.layers.upsert_layer(id, spec),
    None => services.layers.create_layer(spec),
  };
  state.header_layer = Some(layer);
  services.layers.clear_layer(layer);

  let status = services.input.backend_status();
  let title = format!(
    " TUI GAME 5层漏斗实机台 | {}x{} | {} | {:?}(g={}) | {}",
    width,
    height,
    if state.truecolor { "RGB" } else { "256" },
    status.active_backend,
    status.generation,
    pointer_tier_label(status.pointer_tier),
  );
  let exit_label = " [F4/Ctrl+Q 退出] ";
  let exit_w = 18u16.min(width);
  let exit_x = width.saturating_sub(exit_w);
  state.exit_rect = Rect {
    x: exit_x,
    y: 0,
    width: exit_w,
    height: 1,
  };

  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    0,
    0,
    exit_x,
    title,
    TextMode::Plain,
    color("#7ee787"),
    header_bg,
    true,
  );
  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    exit_x,
    0,
    exit_w,
    exit_label,
    TextMode::Plain,
    color("#ff7b72"),
    header_bg,
    true,
  );

  let mut cursor_x = 1u16;
  for (index, label) in TAB_TITLES.iter().enumerate() {
    let active = state.active_tab as usize == index;
    let display = format!(" [{}] ", label);
    let measure = DrawTextParams {
      text: display.clone(),
      text_mode: TextMode::Plain,
      ..DrawTextParams::default()
    };
    let (measured_w, _) = tg_service_text_layout::measure_draw_text(&measure);
    let tab_w = measured_w.min(width.saturating_sub(cursor_x));
    state.tab_rects[index] = Rect {
      x: cursor_x,
      y: 1,
      width: tab_w,
      height: 1,
    };
    let fg = if active {
      color("#0d1117")
    } else {
      color("#c9d1d9")
    };
    let bg = if active {
      color("#58a6ff")
    } else {
      color("#263247")
    };
    services.render.draw_filled_rect(
      &mut services.layers,
      layer,
      i32::from(cursor_x),
      1,
      tab_w,
      1,
      None,
      fg,
      bg,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      cursor_x,
      1,
      tab_w,
      display,
      TextMode::Plain,
      fg,
      bg,
      active,
    );
    cursor_x = cursor_x.saturating_add(tab_w + 1);
  }

  let sep = "─".repeat(usize::from(width));
  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    0,
    2,
    width,
    sep,
    TextMode::Plain,
    color("#30363d"),
    header_bg,
    false,
  );
}

fn render_footer(services: &mut SpineServices, state: &mut HarnessState) {
  let width = services.layout.physical_width();
  let height = services.layout.physical_height();
  if width < 20 || height < 8 {
    return;
  }
  let footer_bg = color("#161d2a");
  let mut spec = LayerSpec::new(
    LayerGroupId::HOST_CHROME,
    LayerBand::HostChrome,
    Rect {
      x: 0,
      y: height.saturating_sub(2),
      width,
      height: 2,
    },
  );
  spec.band_priority = 10;
  spec.layer_order = 2;
  spec.opaque = true;
  spec.background = footer_bg;
  let layer = match state.footer_layer {
    Some(id) => services.layers.upsert_layer(id, spec),
    None => services.layers.create_layer(spec),
  };
  state.footer_layer = Some(layer);
  services.layers.clear_layer(layer);

  let status_line_1 = format!(
    " 帧:#{}  FPS:{:.1}  脏行:{}/{}  合成:{}us  呈现:{}us  唤醒:{}次{}",
    state.frame_count,
    state.measured_fps,
    state.last_dirty_rows,
    state.last_total_rows,
    state.last_compose_us,
    state.last_present_us,
    state.wakeups,
    state
      .last_wakeup_latency_us
      .map(|us| format!(" (后台唤醒延迟 {}us)", us))
      .unwrap_or_default()
  );
  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    0,
    0,
    width,
    status_line_1,
    TextMode::Plain,
    color("#8b949e"),
    footer_bg,
    false,
  );

  let hint = if state.overlay_open {
    " [Overlay 模态中] Page 动作已遮蔽 | [Enter] 模态确认计数  [Esc] 关闭(不穿透 Page)  [F4/Ctrl+Q] 仍可退出"
  } else {
    match state.active_tab {
      Tab::Input => {
        if state.text_sandbox_mode {
          " [打字/IME 沙箱 ON] 支持中英文/括号粘贴/方向/Home/End/Del/Ctrl+C/V/X/A | [Esc] 退出  [F4/Ctrl+Q] 退出程序"
        } else {
          " [1-4/侧键] 切页 [P] L0指针开关 [B] L1点击降级 [T] 打字沙箱 [O] Overlay演示 [Q] Ping [Ctrl+Shift+P] 3键 [Ctrl+侧退] 键鼠组合"
        }
      }
      Tab::Visual => {
        " [方向键/鼠标拖动] 移动裁剪子层  [M] 动画开关(测脏行差分)  [C] 真彩/256色切换  [X] 清空运行时缓存  [1-4/侧键] 切页"
      }
      Tab::Async => {
        " [I] 发 Io 任务  [K] 8路 Compute 洪峰(上限4)  [H] TaskHandle  [U] 取消 Handle  [W] 3s 休眠唤醒  [X] 取消全部"
      }
      Tab::Peripherals => {
        " [R] 读剪贴板  [W] 写剪贴板  [E] 切 IME 策略  [N] 立即调和 IME  [O] 异步打开链接  [P] 两次触发受控 Panic 恢复"
      }
    }
  };
  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    0,
    1,
    width,
    hint,
    TextMode::Plain,
    color("#d2a8ff"),
    footer_bg,
    false,
  );
}

fn render_chrome(services: &mut SpineServices, state: &mut HarnessState) {
  render_header(services, state);
  render_footer(services, state);
  state.chrome_dirty = false;
}

fn clear_visual_overlays(services: &mut SpineServices, state: &mut HarnessState) {
  for id in [
    state.clip_parent_layer.take(),
    state.clip_child_layer.take(),
    state.anim_layer.take(),
  ]
  .into_iter()
  .flatten()
  {
    services.layers.remove_layer(id);
  }
}

fn render_overlay_modal(services: &mut SpineServices, state: &mut HarnessState) {
  if !state.overlay_open {
    if let Some(id) = state.overlay_layer.take() {
      services.layers.remove_layer(id);
    }
    return;
  }

  let width = services.layout.physical_width();
  let height = services.layout.physical_height();
  if width < 36 || height < 12 {
    return;
  }

  let modal_w = width.saturating_sub(12).clamp(34, 66);
  let modal_h = 9u16.min(height.saturating_sub(6));
  let rect = Rect {
    x: (width.saturating_sub(modal_w)) / 2,
    y: (height.saturating_sub(modal_h)) / 2,
    width: modal_w,
    height: modal_h,
  };

  let modal_bg = color("#1f2438");
  let mut spec = LayerSpec::new(LayerGroupId::OVERLAY, LayerBand::Overlay, rect);
  spec.band_priority = 50;
  spec.layer_order = 100;
  spec.opaque = true;
  spec.background = modal_bg;

  let layer = match state.overlay_layer {
    Some(id) => services.layers.upsert_layer(id, spec),
    None => services.layers.create_layer(spec),
  };
  state.overlay_layer = Some(layer);
  services.layers.clear_layer(layer);
  services.render.draw_border_rect(
    &mut services.layers,
    layer,
    0,
    0,
    rect.width,
    rect.height,
    &BorderStyle::Double,
    color("#d2a8ff"),
    modal_bg,
    modal_bg,
    None,
  );

  let inner = rect.width.saturating_sub(4);
  let masked = services.actions.is_page_masked_by_overlay();
  let lines = [
    (
      " Overlay 模态层演示 (LayerBand::Overlay + ActionScope::Overlay) ".to_string(),
      color("#f2cc60"),
      true,
    ),
    (
      format!(
        "is_page_masked_by_overlay() = {}  (下层 Page 动作已自动抑制)",
        masked
      ),
      color("#7ee787"),
      true,
    ),
    (
      format!(
        "Overlay 确认计数: {}  |  下层 Page Ping(Q): {}  |  Page Esc 命中: {}",
        state.overlay_confirm_count, state.page_ping_count, state.page_esc_count
      ),
      color("#e6edf3"),
      false,
    ),
    (
      "测试: 按 [Q]/[1-4] 应被遮蔽无反应；按 [Enter] 累加模态确认计数；".to_string(),
      color("#a5d6ff"),
      false,
    ),
    (
      "按 [Esc] 关闭模态层，关闭瞬间 [Page Esc 命中] 不得增加（防 Esc 穿透）！".to_string(),
      color("#ffa657"),
      false,
    ),
    (
      "System 作用域 ([F4]/[Ctrl+Q]/[Ctrl+Shift+P]/[Ctrl+MouseBack]) 仍高优生效。".to_string(),
      color("#8b949e"),
      false,
    ),
  ];

  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    2,
    0,
    inner,
    lines[0].0.clone(),
    TextMode::Plain,
    lines[0].1,
    modal_bg,
    lines[0].2,
  );
  for (offset, (text, fg, bold)) in lines.iter().skip(1).enumerate() {
    let row = 2 + offset as u16;
    if row + 1 >= rect.height {
      break;
    }
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      row,
      inner,
      text.clone(),
      TextMode::Plain,
      *fg,
      modal_bg,
      *bold,
    );
  }
}

fn render_content(services: &mut SpineServices, state: &mut HarnessState) {
  let width = services.layout.physical_width();
  let height = services.layout.physical_height();
  if width < 24 || height < 10 {
    return;
  }
  let base_bg = color("#10141c");
  let layer = services.layers.ensure_primary_layer(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    0,
    true,
    base_bg,
  );
  state.content_layer = Some(layer);
  services.layers.clear_layer(layer);

  if state.active_tab != Tab::Visual {
    clear_visual_overlays(services, state);
  }

  let body_top = 3u16;
  let body_bottom = height.saturating_sub(2);
  let body_h = body_bottom.saturating_sub(body_top);
  let inner_w = width.saturating_sub(4);

  match state.active_tab {
    Tab::Input => render_tab_input(services, state, layer, body_top, body_h, inner_w),
    Tab::Visual => render_tab_visual(services, state, layer, body_top, body_h, width),
    Tab::Async => render_tab_async(services, state, layer, body_top, body_h, inner_w),
    Tab::Peripherals => render_tab_peripherals(services, state, layer, body_top, body_h, inner_w),
  }

  render_overlay_modal(services, state);
  state.content_dirty = false;
}

fn render_tab_input(
  services: &mut SpineServices,
  state: &mut HarnessState,
  layer: LayerId,
  top: u16,
  height: u16,
  inner_w: u16,
) {
  state.text_sandbox_line = None;
  let status = services.input.backend_status().clone();
  let ptr = status.pointer_capabilities;
  let kb_status = services.terminal.keyboard_enhancement_status();
  let mut y = top;
  let max_y = top.saturating_add(height);

  let lines = [
    (
      format!(
        "f%<fg:#58a6ff><b>[② 键盘后端与协商]</b></fg>  协商=<fg:#7ee787>{:?}</fg>  策略=<fg:#f2cc60>{:?}</fg>  后端=<fg:#79c0ff><b>{:?}</b></fg>  gen={}  hook(开/观)={}/{}  错误={}",
        kb_status,
        state.hook_policy,
        status.active_backend,
        status.generation,
        flag(status.global_hook_enabled),
        flag(status.global_hook_observed),
        state.capture_errors.len()
      ),
      TextMode::Auto,
      color("#e6edf3"),
    ),
    (
      format!(
        "f%<fg:#58a6ff><b>[② 鼠标降级面板]</b></fg>  等级=<fg:#ffa657><b>{}</b></fg>  move={} drag={} scroll={} side_buttons={}  |  开关:[P]指针={} [B]基础点击={}",
        pointer_tier_label(status.pointer_tier),
        flag(ptr.hover_motion),
        flag(ptr.drag),
        flag(ptr.scroll),
        flag(ptr.extra_buttons),
        on_off(state.pointer_enabled),
        on_off(state.basic_clicks_only)
      ),
      TextMode::Auto,
      color("#e6edf3"),
    ),
    (
      format!(
        "f%<fg:#8b949e>焦点与降级:</fg> focused={} confirmed={} 切换={}次 Resize={}次  |  降级原因: {}",
        flag(services.input.is_focused()),
        flag(services.input.has_confirmed_focus()),
        state.focus_transitions,
        state.resize_count,
        status.fallback_reason.as_deref().unwrap_or("无")
      ),
      TextMode::Auto,
      color("#c9d1d9"),
    ),
    (
      format!(
        "f%<fg:#58a6ff><b>[④ 动作作用域]</b></fg>  System={} Overlay={} Page={} masked_page={}  |  PagePing(Q)={} Overlay确认={} PageEsc={}  最近: <fg:#f2cc60>{}</fg>",
        on_off(services.actions.is_scope_enabled(ActionScope::System)),
        if state.overlay_open { "OPEN" } else { "EMPTY" },
        on_off(services.actions.is_scope_enabled(ActionScope::Page)),
        services.actions.is_page_masked_by_overlay(),
        state.page_ping_count,
        state.overlay_confirm_count,
        state.page_esc_count,
        state.last_action_summary
      ),
      TextMode::Auto,
      color("#e6edf3"),
    ),
  ];

  for (line, mode, fg) in lines {
    if y >= max_y {
      return;
    }
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      line,
      mode,
      fg,
      None,
      false,
    );
    y += 1;
  }

  if y < max_y {
    let held = if state.held_keys.is_empty() {
      "(空)".to_string()
    } else {
      state
        .held_keys
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join(", ")
    };
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      format!(
        "按住键: {held}  |  侧键命中({}次): {}",
        state.side_button_hits, state.last_side_button
      ),
      TextMode::Plain,
      color("#ffa657"),
      None,
      true,
    );
    y += 1;
  }
  if y < max_y {
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      format!("最近鼠标状态: {}", state.last_mouse),
      TextMode::Plain,
      color("#a5d6ff"),
      None,
      false,
    );
    y += 1;
  }
  if y < max_y {
    state.text_sandbox_line = Some((2, y, inner_w));
    let text_prefix = if state.text_sandbox_mode {
      TEXT_SANDBOX_PREFIX_ON
    } else {
      TEXT_SANDBOX_PREFIX_OFF
    };
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      format!("{text_prefix}{}", state.render_text_with_cursor()),
      TextMode::Plain,
      if state.text_sandbox_mode {
        color("#7ee787")
      } else {
        color("#c9d1d9")
      },
      None,
      state.text_sandbox_mode,
    );
    y += 1;
  }

  if y + 2 < max_y {
    y += 1;
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      "── ⑤ 跨源统一 #seq 事件时间线（Window / Key / Pointer / Text / Action / Async）──",
      TextMode::Plain,
      color("#58a6ff"),
      None,
      true,
    );
    y += 1;
    for item in &state.event_log {
      if y >= max_y {
        break;
      }
      draw_line(
        &mut services.render,
        &mut services.layers,
        layer,
        3,
        y,
        inner_w.saturating_sub(1),
        item.clone(),
        TextMode::Plain,
        color("#c9d1d9"),
        None,
        false,
      );
      y += 1;
    }
  }
}

fn render_tab_visual(
  services: &mut SpineServices,
  state: &mut HarnessState,
  layer: LayerId,
  top: u16,
  height: u16,
  width: u16,
) {
  let inner_w = width.saturating_sub(4);
  let left_w = (inner_w / 2).max(24).min(inner_w);
  let right_x = 2 + left_w + 2;
  let right_w = width.saturating_sub(right_x + 2);

  let mut y = top;
  let max_y = top.saturating_add(height);

  let mut rich_params = RichTextParams::default();
  rich_params
    .values
    .insert("engine".to_string(), "TUI GAME".to_string());
  let rich_samples = [
    (
      "Plain 模式(原样字面): f%<b>不应解析</b> <fg:#ff7b72>红</fg>",
      TextMode::Plain,
      None,
    ),
    (
      "Rich 模式: <fg:#7ee787><b>粗体绿</b></fg> <fg:#79c0ff><i>斜体蓝</i></fg> <bg:#3b2654><fg:#f2cc60>背景块</fg></bg> <u>下划</u> <s>删除</s>",
      TextMode::Rich,
      None,
    ),
    (
      "f%Auto(f%+参数): <fg:#f2cc60>{value:engine}</fg> <fg:#a5d6ff>中文宽字符</fg> + 🚀🎨🧪 Emoji 折行",
      TextMode::Auto,
      Some(rich_params),
    ),
    (
      "Auto(无f%字面): <b>原样显示尖括号</b>，验证自动模式零误伤",
      TextMode::Auto,
      None,
    ),
  ];

  for (sample, mode, params_map) in rich_samples {
    if y >= max_y {
      break;
    }
    let params = DrawTextParams {
      x: 2,
      y,
      text: sample.to_string(),
      text_mode: mode,
      params: params_map,
      fg: color("#e6edf3"),
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(left_w),
      max_height: Some(2),
      overflow_marker: Some("…".to_string()),
      ..DrawTextParams::default()
    };
    services
      .render
      .draw_text(&mut services.layers, layer, &params);
    let (_, h) = tg_service_text_layout::measure_draw_text(&params);
    y = y.saturating_add(h.max(1));
  }

  let aligned_samples = [
    (
      "──────── 多行对齐参照基准行 ────────\n短行居中 (TextAlign::Center)",
      TextAlign::Center,
    ),
    (
      "──────── 多行对齐参照基准行 ────────\n短行右对齐 (TextAlign::Right)",
      TextAlign::Right,
    ),
  ];
  for (sample, align) in aligned_samples {
    if y + 1 >= max_y {
      break;
    }
    let params = DrawTextParams {
      x: 2,
      y,
      text: sample.to_string(),
      text_mode: TextMode::Plain,
      fg: color("#8b949e"),
      line_align: align,
      wrap_mode: TextWrapMode::Normal,
      max_width: Some(left_w),
      max_height: Some(2),
      ..DrawTextParams::default()
    };
    services
      .render
      .draw_text(&mut services.layers, layer, &params);
    y += 2;
  }

  if y + 2 < max_y {
    y += 1;
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      left_w,
      format!(
        "RGB 色阶条（按 [C] 切换：当前 {}）",
        if state.truecolor {
          "真彩 TrueColor"
        } else {
          "256色 CIEDE2000 量化"
        }
      ),
      TextMode::Plain,
      color("#a5d6ff"),
      None,
      true,
    );
    y += 1;
    let bar_w = left_w.min(48);
    for col in 0..bar_w {
      let t = f32::from(col) / f32::from(bar_w.saturating_sub(1).max(1));
      let r = ((1.0 - t) * 255.0) as u8;
      let g = ((1.0 - (2.0 * t - 1.0).abs()) * 255.0) as u8;
      let b = (t * 255.0) as u8;
      let hex = format!("#{r:02x}{g:02x}{b:02x}");
      services.render.draw_styled_text(
        &mut services.layers,
        layer,
        i32::from(2 + col),
        i32::from(y),
        "▀",
        TextStyle {
          foreground: parse_text_color(&hex),
          background: parse_text_color(&format!("#{b:02x}{r:02x}{g:02x}")),
          ..Default::default()
        },
      );
    }
    y += 2;
  }

  if y + 4 <= max_y {
    let rt_stats = services.rich_text.cache_stats();
    let tl_stats = text_layout_cache_stats();
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      left_w,
      "── tg-core-cache 运行时缓存实时统计（按 [X] 清理）──",
      TextMode::Plain,
      color("#7ee787"),
      None,
      true,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y + 1,
      left_w,
      format!(
        "RichText 模板: 条数={} 字节={} 命中={}/{} ({:.1}%)",
        rt_stats.templates.entries,
        rt_stats.templates.bytes,
        rt_stats.templates.hits,
        rt_stats.templates.hits + rt_stats.templates.misses,
        rt_stats.templates.hit_rate() * 100.0
      ),
      TextMode::Plain,
      color("#c9d1d9"),
      None,
      false,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y + 2,
      left_w,
      format!(
        "RichText 结果: 条数={} 字节={} 命中={}/{} ({:.1}%)",
        rt_stats.results.entries,
        rt_stats.results.bytes,
        rt_stats.results.hits,
        rt_stats.results.hits + rt_stats.results.misses,
        rt_stats.results.hit_rate() * 100.0
      ),
      TextMode::Plain,
      color("#c9d1d9"),
      None,
      false,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y + 3,
      left_w,
      format!(
        "TextLayout 布局: 条数={} 字节={} 命中={}/{} ({:.1}%)",
        tl_stats.entries,
        tl_stats.bytes,
        tl_stats.hits,
        tl_stats.hits + tl_stats.misses,
        tl_stats.hit_rate() * 100.0
      ),
      TextMode::Plain,
      color("#c9d1d9"),
      None,
      false,
    );
  }

  if right_w >= 20 && height >= 10 {
    let clip_h = (height.saturating_sub(5)).min(12);
    let parent_rect = Rect {
      x: right_x,
      y: top,
      width: right_w,
      height: clip_h,
    };

    let mut parent_spec = LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      parent_rect,
    );
    parent_spec.layer_order = 10;
    parent_spec.opaque = true;
    parent_spec.background = color("#161f2e");

    let parent_id = match state.clip_parent_layer {
      Some(id) => services.layers.upsert_layer(id, parent_spec),
      None => services.layers.create_layer(parent_spec),
    };
    state.clip_parent_layer = Some(parent_id);
    services.layers.clear_layer(parent_id);
    services.render.draw_border_rect(
      &mut services.layers,
      parent_id,
      0,
      0,
      parent_rect.width,
      parent_rect.height,
      &BorderStyle::Bold,
      color("#58a6ff"),
      color("#161f2e"),
      color("#161f2e"),
      None,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      parent_id,
      2,
      0,
      parent_rect.width.saturating_sub(4),
      format!(
        " 父层裁剪框 ({},{}) 方向键移动子层 ",
        state.clip_child_x, state.clip_child_y
      ),
      TextMode::Plain,
      color("#79c0ff"),
      color("#161f2e"),
      true,
    );

    let child_w = 24u16.min(parent_rect.width);
    let child_h = 5u16.min(parent_rect.height);
    let child_x = i32::from(parent_rect.x) + i32::from(state.clip_child_x);
    let child_y = i32::from(parent_rect.y) + i32::from(state.clip_child_y);
    let child_rect = Rect {
      x: child_x.max(0) as u16,
      y: child_y.max(0) as u16,
      width: child_w,
      height: child_h,
    };
    let mut child_spec = LayerSpec::new(
      LayerGroupId::DEFAULT_SESSION,
      LayerBand::Session,
      child_rect,
    );
    child_spec.parent = Some(parent_id);
    child_spec.layer_order = 20;
    child_spec.opaque = true;
    child_spec.background = color("#2d1f3d");

    let child_id = match state.clip_child_layer {
      Some(id) => services.layers.upsert_layer(id, child_spec),
      None => services.layers.create_layer(child_spec),
    };
    state.clip_child_layer = Some(child_id);
    services.layers.clear_layer(child_id);
    services.render.draw_border_rect(
      &mut services.layers,
      child_id,
      0,
      0,
      child_w,
      child_h,
      &BorderStyle::Double,
      color("#d2a8ff"),
      color("#2d1f3d"),
      color("#2d1f3d"),
      None,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      child_id,
      2,
      1,
      child_w.saturating_sub(4),
      "可移动子图层 (Clip)",
      TextMode::Plain,
      color("#f2cc60"),
      color("#2d1f3d"),
      true,
    );
    draw_line(
      &mut services.render,
      &mut services.layers,
      child_id,
      2,
      2,
      child_w.saturating_sub(4),
      "越界部分自动裁剪！",
      TextMode::Plain,
      color("#e6edf3"),
      color("#2d1f3d"),
      false,
    );

    render_visual_anim_layer(services, state, right_x, top + clip_h + 1, right_w);
  }
}

fn render_visual_anim_layer(
  services: &mut SpineServices,
  state: &mut HarnessState,
  x: u16,
  y: u16,
  width: u16,
) {
  let height = services.layout.physical_height();
  if width < 16 || y + 3 >= height.saturating_sub(2) {
    return;
  }
  let rect = Rect {
    x,
    y,
    width,
    height: 3,
  };
  let mut spec = LayerSpec::new(LayerGroupId::OVERLAY, LayerBand::Overlay, rect);
  spec.layer_order = 30;
  spec.opaque = true;
  spec.background = color("#142322");

  let anim_id = match state.anim_layer {
    Some(id) => services.layers.upsert_layer(id, spec),
    None => services.layers.create_layer(spec),
  };
  state.anim_layer = Some(anim_id);
  services.layers.clear_layer(anim_id);
  services.render.draw_border_rect(
    &mut services.layers,
    anim_id,
    0,
    0,
    width,
    3,
    &BorderStyle::Line,
    color("#3fb950"),
    color("#142322"),
    color("#142322"),
    None,
  );

  let track_w = width.saturating_sub(4).max(1) as usize;
  let pos = (state.anim_tick as usize) % track_w;
  let mut track = String::with_capacity(track_w);
  for i in 0..track_w {
    if i == pos || (i + 1) % track_w == pos {
      track.push('█');
    } else {
      track.push('·');
    }
  }
  draw_line(
    &mut services.render,
    &mut services.layers,
    anim_id,
    2,
    0,
    width.saturating_sub(4),
    format!(
      " Overlay 差分动画 [M]: {} ",
      if state.animate_visual {
        "运行中"
      } else {
        "已暂停"
      }
    ),
    TextMode::Plain,
    color("#7ee787"),
    color("#142322"),
    true,
  );
  draw_line(
    &mut services.render,
    &mut services.layers,
    anim_id,
    2,
    1,
    width.saturating_sub(4),
    track,
    TextMode::Plain,
    color("#56d364"),
    color("#142322"),
    false,
  );
  state.anim_dirty = false;
}

fn render_tab_async(
  services: &mut SpineServices,
  state: &HarnessState,
  layer: LayerId,
  top: u16,
  height: u16,
  inner_w: u16,
) {
  let mut y = top;
  let max_y = top.saturating_add(height);

  draw_line(
    &mut services.render,
    &mut services.layers,
    layer,
    2,
    y,
    inner_w,
    "f%<fg:#58a6ff><b>[tg-service-async 并发隔离、poll_sequenced_events #seq 序号与跨源唤醒]</b></fg>",
    TextMode::Auto,
    color("#e6edf3"),
    None,
    false,
  );
  y += 1;

  if y < max_y {
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      format!("TaskHandle 状态: {}", state.handle_status),
      TextMode::Plain,
      color("#f2cc60"),
      None,
      false,
    );
    y += 1;
  }

  if y < max_y {
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      "提示: 按 [K] 发 8 路 Compute(上限4) 后立刻按 [I]，切回 Tab1 可见键鼠与异步共享单调 #seq 时间线",
      TextMode::Plain,
      color("#8b949e"),
      None,
      false,
    );
    y += 2;
  }

  if y < max_y {
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      2,
      y,
      inner_w,
      "── 最近提交的异步作业（含最新 #seq 序号，最多展示 10 条）──",
      TextMode::Plain,
      color("#7ee787"),
      None,
      true,
    );
    y += 1;
  }

  if state.tasks.is_empty() && y < max_y {
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      3,
      y,
      inner_w.saturating_sub(1),
      "（暂无任务 — 按 [I] Io / [K] 8xCompute / [H] TaskHandle / [W] 3s 休眠唤醒）",
      TextMode::Plain,
      color("#8b949e"),
      None,
      false,
    );
    return;
  }

  for task in &state.tasks {
    if y >= max_y {
      break;
    }
    let filled = usize::from(task.percent) / 10;
    let bar = format!(
      "[{}{}] {:3}%",
      "#".repeat(filled),
      "-".repeat(10usize.saturating_sub(filled)),
      task.percent
    );
    let fg = match task.state.as_str() {
      "已完成" => color("#7ee787"),
      "已取消" => color("#f2cc60"),
      "失败" => color("#ff7b72"),
      _ => color("#79c0ff"),
    };
    let seq_text = task
      .last_seq
      .map_or_else(|| "#-".to_string(), |seq| format!("#{seq}"));
    draw_line(
      &mut services.render,
      &mut services.layers,
      layer,
      3,
      y,
      inner_w.saturating_sub(1),
      format!(
        "Task#{:<3} {:<6} [{:<7}] {}  {:<6}  {}",
        task.id.0, seq_text, task.lane, bar, task.state, task.label
      ),
      TextMode::Plain,
      fg,
      None,
      false,
    );
    y += 1;
  }
}

fn render_tab_peripherals(
  services: &mut SpineServices,
  state: &HarnessState,
  layer: LayerId,
  top: u16,
  height: u16,
  inner_w: u16,
) {
  let mut y = top;
  let max_y = top.saturating_add(height);

  let panic_line = match state.panic_armed_until {
    Some(until) if Instant::now() < until => {
      "f%<fg:#ff7b72><b>[二次确认中!] 再次按 [P] 立即触发受控 Panic，验证终端恢复与崩溃日志落盘!</b></fg>".to_string()
    }
    _ => "按 [P] 预备受控 Panic（需 3 秒内再按一次确认），实测 panic 后终端光标/回显/交替屏干净复原".to_string(),
  };

  let blocks = [
    (
      "── 1. tg-service-clipboard（系统剪贴板）──".to_string(),
      color("#58a6ff"),
      true,
      TextMode::Plain,
    ),
    (
      format!(
        "可用={}  最近错误={}  结果: {}",
        flag(services.clipboard.is_available()),
        services.clipboard.last_error().unwrap_or("无"),
        state.clipboard_preview
      ),
      color("#e6edf3"),
      false,
      TextMode::Plain,
    ),
    (String::new(), None, false, TextMode::Plain),
    (
      "── 2. tg-service-input-method（输入法策略与冷却调和）──".to_string(),
      color("#58a6ff"),
      true,
      TextMode::Plain,
    ),
    (
      format!(
        "策略={:?}  已限制={}  ASCII输入法={}  错误={}",
        services.input_method.policy(),
        flag(services.input_method.is_input_method_restricted()),
        services
          .input_method
          .ascii_input_method()
          .unwrap_or("未检测到"),
        services.input_method.last_error().unwrap_or("无")
      ),
      color("#e6edf3"),
      false,
      TextMode::Plain,
    ),
    (String::new(), None, false, TextMode::Plain),
    (
      "── 3. tg-service-system-open（异步系统默认程序打开）──".to_string(),
      color("#58a6ff"),
      true,
      TextMode::Plain,
    ),
    (
      state.open_link_status.clone(),
      color("#7ee787"),
      false,
      TextMode::Plain,
    ),
    (String::new(), None, false, TextMode::Plain),
    (
      "── 4. tg-core-fault（受控 Panic 终端恢复实测）──".to_string(),
      color("#ff7b72"),
      true,
      TextMode::Plain,
    ),
    (panic_line, color("#ffa657"), false, TextMode::Auto),
  ];

  for (line, fg, bold, mode) in blocks {
    if y >= max_y {
      break;
    }
    if !line.is_empty() {
      draw_line(
        &mut services.render,
        &mut services.layers,
        layer,
        2,
        y,
        inner_w,
        line,
        mode,
        fg,
        None,
        bold,
      );
    }
    y += 1;
  }
}

fn flag(value: bool) -> &'static str {
  if value { "是" } else { "否" }
}

fn on_off(value: bool) -> &'static str {
  if value { "ON" } else { "OFF" }
}

fn count_dirty_rows(mask: &[u64]) -> usize {
  mask.iter().map(|word| word.count_ones() as usize).sum()
}

fn measure_plain_columns(text: &str) -> u16 {
  let params = DrawTextParams {
    text: text.to_string(),
    text_mode: TextMode::Plain,
    ..DrawTextParams::default()
  };
  tg_service_text_layout::measure_draw_text(&params).0
}

fn sandbox_final_cursor(services: &SpineServices, state: &HarnessState) -> Option<(u16, u16)> {
  if state.active_tab != Tab::Input || !state.text_sandbox_mode || state.overlay_open {
    return None;
  }
  let (line_x, line_y, inner_w) = state.text_sandbox_line?;
  if inner_w == 0 {
    return None;
  }
  let (origin_x, origin_y) = state
    .content_layer
    .and_then(|id| services.layers.layer(id))
    .map_or((0, 0), |layer| (layer.spec.rect.x, layer.spec.rect.y));
  let byte_idx = state.byte_index_at_char(state.text_cursor.min(state.text_char_len()));
  let before_cursor = &state.text_buffer[..byte_idx];
  let prefix_cols = measure_plain_columns(TEXT_SANDBOX_PREFIX_ON);
  let text_cols = measure_plain_columns(before_cursor);
  let clamped_offset = prefix_cols
    .saturating_add(text_cols)
    .min(inner_w.saturating_sub(1));

  let max_x = services.layout.physical_width().saturating_sub(1);
  let max_y = services.layout.physical_height().saturating_sub(1);
  let cursor_x = origin_x
    .saturating_add(line_x)
    .saturating_add(clamped_offset)
    .min(max_x);
  let cursor_y = origin_y.saturating_add(line_y).min(max_y);
  Some((cursor_x, cursor_y))
}

fn present_frame(services: &mut SpineServices, state: &mut HarnessState) -> io::Result<()> {
  if state.active_tab == Tab::Visual && state.anim_dirty && !state.content_dirty {
    let width = services.layout.physical_width();
    let height = services.layout.physical_height();
    let inner_w = width.saturating_sub(4);
    let left_w = (inner_w / 2).max(24).min(inner_w);
    let right_x = 2 + left_w + 2;
    let right_w = width.saturating_sub(right_x + 2);
    let body_h = height.saturating_sub(5);
    let clip_h = body_h.saturating_sub(5).min(12);
    render_visual_anim_layer(services, state, right_x, 3 + clip_h + 1, right_w);
    render_footer(services, state);
    state.chrome_dirty = false;
  } else {
    if state.content_dirty {
      render_content(services, state);
    }
    if state.chrome_dirty {
      render_chrome(services, state);
    }
  }

  let force_redraw = services.layers.take_render_requested();
  let compose_start = Instant::now();
  let dirty_rows = services.compositor.dirty_rows(&services.layers);
  let composed = services.compositor.compose(&services.layers);
  state.last_compose_us = compose_start.elapsed().as_micros();
  state.last_dirty_rows = count_dirty_rows(&dirty_rows);
  state.last_total_rows = usize::from(services.layout.physical_height());
  services.layers.clear_dirty_tracking();

  let final_cursor = sandbox_final_cursor(services, state);
  let present_start = Instant::now();
  services.presenter.present_with_dirty_rows(
    &composed,
    &dirty_rows,
    &mut services.terminal,
    force_redraw,
    final_cursor,
  )?;
  state.last_present_us = present_start.elapsed().as_micros();

  state.frame_count = state.frame_count.saturating_add(1);
  state.fps_window_frames = state.fps_window_frames.saturating_add(1);
  let elapsed = state.fps_window_start.elapsed();
  if elapsed >= Duration::from_millis(500) {
    state.measured_fps = f64::from(state.fps_window_frames) / elapsed.as_secs_f64();
    state.fps_window_frames = 0;
    state.fps_window_start = Instant::now();
  }
  Ok(())
}

fn toggle_pointer_capture(services: &mut SpineServices, state: &mut HarnessState) {
  state.pointer_enabled = !state.pointer_enabled;
  services
    .input_capture
    .set_pointer_enabled(state.pointer_enabled);
  state.mark_all_dirty();
}

fn toggle_basic_clicks(services: &mut SpineServices, state: &mut HarnessState) {
  state.basic_clicks_only = !state.basic_clicks_only;
  services
    .input_capture
    .set_basic_clicks_only(state.basic_clicks_only);
  state.mark_all_dirty();
}

fn enter_text_sandbox(services: &mut SpineServices, state: &mut HarnessState) {
  state.text_sandbox_mode = true;
  services.input.set_text_input_active(true);
  services.input.suppress_text_for_current_frame();
  let _ = services.actions.set_scope_enabled(ActionScope::Page, false);
  state.mark_all_dirty();
}

fn exit_text_sandbox(services: &mut SpineServices, state: &mut HarnessState) {
  if !state.text_sandbox_mode {
    return;
  }
  state.text_sandbox_mode = false;
  services.input.set_text_input_active(false);
  let _ = services.actions.set_scope_enabled(ActionScope::Page, true);
  state.mark_all_dirty();
}

fn execute_action(services: &mut SpineServices, state: &mut HarnessState, event: &ActionEvent) {
  state.last_action_summary = format!("{:?}:{}({:?})", event.scope, event.action, event.state);
  state.content_dirty = true;
  if event.state != KeyState::Pressed {
    return;
  }

  match (event.scope, event.action.as_str()) {
    (ActionScope::System, "system_exit") => {
      state.running = false;
    }
    (ActionScope::System, "system_toggle_pointer") => {
      toggle_pointer_capture(services, state);
    }
    (ActionScope::System, "system_prev_tab") => {
      switch_tab(services, state, state.active_tab.prev());
    }
    (ActionScope::Overlay, "overlay_close") => {
      close_overlay_demo(services, state);
    }
    (ActionScope::Overlay, "overlay_confirm") => {
      state.overlay_confirm_count = state.overlay_confirm_count.saturating_add(1);
      state.content_dirty = true;
    }
    (ActionScope::Page, "tab_1") => switch_tab(services, state, Tab::Input),
    (ActionScope::Page, "tab_2") => switch_tab(services, state, Tab::Visual),
    (ActionScope::Page, "tab_3") => switch_tab(services, state, Tab::Async),
    (ActionScope::Page, "tab_4") => switch_tab(services, state, Tab::Peripherals),
    (ActionScope::Page, "page_prev_tab") => switch_tab(services, state, state.active_tab.prev()),
    (ActionScope::Page, "page_next_tab") => switch_tab(services, state, state.active_tab.next()),
    (ActionScope::Page, "page_ping") => {
      state.page_ping_count = state.page_ping_count.saturating_add(1);
      state.content_dirty = true;
    }
    (ActionScope::Page, "page_esc_probe") => {
      state.page_esc_count = state.page_esc_count.saturating_add(1);
      state.content_dirty = true;
    }
    (ActionScope::Page, "toggle_pointer") => toggle_pointer_capture(services, state),
    (ActionScope::Page, "toggle_basic_clicks") => toggle_basic_clicks(services, state),
    (ActionScope::Page, "enter_text_sandbox") => enter_text_sandbox(services, state),
    (ActionScope::Page, "open_overlay_demo") => open_overlay_demo(services, state),
    (ActionScope::Page, "clear_input_log") => {
      state.event_log.clear();
      state.text_buffer.clear();
      state.text_cursor = 0;
      state.content_dirty = true;
    }
    (ActionScope::Page, "clip_left") => {
      state.clip_child_x = state.clip_child_x.saturating_sub(2).max(-12);
    }
    (ActionScope::Page, "clip_right") => {
      state.clip_child_x = state.clip_child_x.saturating_add(2).min(40);
    }
    (ActionScope::Page, "clip_up") => {
      state.clip_child_y = state.clip_child_y.saturating_sub(1).max(-3);
    }
    (ActionScope::Page, "clip_down") => {
      state.clip_child_y = state.clip_child_y.saturating_add(1).min(14);
    }
    (ActionScope::Page, "visual_toggle_anim") => {
      state.animate_visual = !state.animate_visual;
      if !state.animate_visual {
        state.measured_fps = 0.0;
        state.fps_window_frames = 0;
        state.fps_window_start = Instant::now();
      }
      state.anim_dirty = true;
      state.chrome_dirty = true;
    }
    (ActionScope::Page, "visual_toggle_color") => {
      state.truecolor = !state.truecolor;
      services.terminal.apply_capability_profile(
        Some(true),
        Some(if state.truecolor { "truecolor" } else { "256" }),
        Some(true),
      );
      services.presenter.request_render();
      state.mark_all_dirty();
    }
    (ActionScope::Page, "visual_clear_cache") => {
      let rt_removed = services.rich_text.evict_cache_owner(0);
      let tl_removed = evict_text_layout_cache(0);
      state.push_log(format!(
        "#{} [Cache] 清空缓存: rich_text={rt_removed}, text_layout={tl_removed}",
        next_event_seq()
      ));
      state.content_dirty = true;
    }
    (ActionScope::Page, "async_io") => {
      let id = services.async_runtime.submit(SimulatedJob {
        lane: TaskLane::Io,
        label: "Io 模拟读盘",
        steps: 10,
        step_delay: Duration::from_millis(120),
      });
      state.upsert_task(TrackedTask {
        id,
        lane: "Io",
        label: "Io 模拟读盘".to_string(),
        state: "运行中".to_string(),
        percent: 0,
        last_seq: None,
      });
      state.content_dirty = true;
    }
    (ActionScope::Page, "async_compute_burst") => {
      for idx in 1..=8 {
        let id = services.async_runtime.submit(SimulatedJob {
          lane: TaskLane::Compute,
          label: "Compute 重算",
          steps: 12,
          step_delay: Duration::from_millis(150),
        });
        state.upsert_task(TrackedTask {
          id,
          lane: "Compute",
          label: format!("Compute#{idx} 重算"),
          state: "排队中".to_string(),
          percent: 0,
          last_seq: None,
        });
      }
      state.content_dirty = true;
    }
    (ActionScope::Page, "async_wake_sleep") => {
      let id = services.async_runtime.submit(SimulatedJob {
        lane: TaskLane::Io,
        label: "3s 空闲休眠唤醒",
        steps: 1,
        step_delay: Duration::from_secs(3),
      });
      state.upsert_task(TrackedTask {
        id,
        lane: "Wake",
        label: "3s 后跨源唤醒主循环（请松开键鼠观察）".to_string(),
        state: "等待中".to_string(),
        percent: 0,
        last_seq: None,
      });
      state.content_dirty = true;
    }
    (ActionScope::Page, "async_handle") => {
      let seq = state.next_handle_seq;
      state.next_handle_seq += 1;
      match services.async_runtime.submit_handle(move |cancel| {
        for step in 1..=25 {
          if cancel.is_cancelled() {
            return format!("Handle#{seq} 在步骤 {step}/25 被取消");
          }
          thread::sleep(Duration::from_millis(100));
        }
        format!("Handle#{seq} 2.5s 计算完成")
      }) {
        Ok(handle) => {
          state.active_handle = Some((seq, handle));
          state.handle_status = format!("Handle#{seq} 运行中（按 [U] 中途取消）");
        }
        Err(rejection) => {
          state.handle_status = format!("Handle#{seq} 准入拒绝: {rejection:?}");
        }
      }
      state.content_dirty = true;
    }
    (ActionScope::Page, "async_cancel_handle") => {
      if let Some((seq, handle)) = state.active_handle.take() {
        handle.cancel();
        state.handle_status = format!("Handle#{seq} 已显式 cancel() 并 Drop");
      } else {
        state.handle_status = "当前没有进行中的 TaskHandle".to_string();
      }
      state.content_dirty = true;
    }
    (ActionScope::Page, "async_cancel_all") => {
      let ids: Vec<TaskId> = state.tasks.iter().map(|t| t.id).collect();
      services.async_runtime.cancel_tasks(ids);
      if let Some((seq, handle)) = state.active_handle.take() {
        handle.cancel();
        state.handle_status = format!("全部任务与 Handle#{seq} 已发送取消信号");
      }
      state.content_dirty = true;
    }
    (ActionScope::Page, "periph_clip_read") => {
      match services.clipboard.read_text() {
        Some(text) => {
          let preview: String = text.chars().take(60).collect();
          state.clipboard_preview = format!("读到 ({} 字符): {:?}", text.chars().count(), preview);
        }
        None => {
          state.clipboard_preview = "读取失败或剪贴板为空".to_string();
        }
      }
      state.content_dirty = true;
    }
    (ActionScope::Page, "periph_clip_write") => {
      let sample = format!("TUI GAME 5层实机剪贴板测试 #{}", state.frame_count);
      let ok = services.clipboard.write_text(&sample);
      state.clipboard_preview = if ok {
        format!("已写入剪贴板: {sample}")
      } else {
        "写入剪贴板失败".to_string()
      };
      state.content_dirty = true;
    }
    (ActionScope::Page, "periph_ime_toggle") => {
      let next = match services.input_method.policy() {
        ImPolicy::Free => ImPolicy::ForceAscii,
        ImPolicy::ForceAscii => ImPolicy::Free,
      };
      let _ = services.input_method.set_policy(next);
      state.content_dirty = true;
    }
    (ActionScope::Page, "periph_ime_reconcile") => {
      let _ = services.input_method.reconcile_now();
      state.content_dirty = true;
    }
    (ActionScope::Page, "periph_open_link") => {
      let id = SystemOpenService::open_link_async(
        &services.async_runtime,
        PathBuf::from("."),
        "https://example.com".to_string(),
        Some(&mut services.clipboard),
      );
      state.open_link_status = format!(
        "已异步提交 Task#{} 打开 https://example.com（并复制链接）",
        id.0
      );
      state.content_dirty = true;
    }
    (ActionScope::Page, "periph_panic") => {
      if state
        .panic_armed_until
        .is_some_and(|until| Instant::now() < until)
      {
        state.pending_panic = true;
      } else {
        state.panic_armed_until = Some(Instant::now() + Duration::from_secs(3));
        state.content_dirty = true;
      }
    }
    _ => {}
  }
}

fn fallback_basic_terminal_action(tab: Tab, ch: char) -> Option<&'static str> {
  match ch.to_ascii_lowercase() {
    '1' => Some("tab_1"),
    '2' => Some("tab_2"),
    '3' => Some("tab_3"),
    '4' => Some("tab_4"),
    'q' => Some("page_ping"),
    'p' if tab == Tab::Input => Some("toggle_pointer"),
    'b' if tab == Tab::Input => Some("toggle_basic_clicks"),
    't' if tab == Tab::Input => Some("enter_text_sandbox"),
    'o' if tab == Tab::Input => Some("open_overlay_demo"),
    'c' if tab == Tab::Input => Some("clear_input_log"),
    'm' if tab == Tab::Visual => Some("visual_toggle_anim"),
    'c' if tab == Tab::Visual => Some("visual_toggle_color"),
    'x' if tab == Tab::Visual => Some("visual_clear_cache"),
    'i' if tab == Tab::Async => Some("async_io"),
    'k' if tab == Tab::Async => Some("async_compute_burst"),
    'w' if tab == Tab::Async => Some("async_wake_sleep"),
    'h' if tab == Tab::Async => Some("async_handle"),
    'u' if tab == Tab::Async => Some("async_cancel_handle"),
    'x' if tab == Tab::Async => Some("async_cancel_all"),
    'r' if tab == Tab::Peripherals => Some("periph_clip_read"),
    'w' if tab == Tab::Peripherals => Some("periph_clip_write"),
    'e' if tab == Tab::Peripherals => Some("periph_ime_toggle"),
    'n' if tab == Tab::Peripherals => Some("periph_ime_reconcile"),
    'o' if tab == Tab::Peripherals => Some("periph_open_link"),
    'p' if tab == Tab::Peripherals => Some("periph_panic"),
    _ => None,
  }
}

fn format_scroll(dir: Option<ScrollDirection>) -> &'static str {
  match dir {
    Some(ScrollDirection::Up) => "Up",
    Some(ScrollDirection::Down) => "Down",
    Some(ScrollDirection::Left) => "Left",
    Some(ScrollDirection::Right) => "Right",
    None => "-",
  }
}

fn apply_sandbox_edit(
  services: &mut SpineServices,
  state: &mut HarnessState,
  command: EditCommand,
) {
  match command {
    EditCommand::Escape => exit_text_sandbox(services, state),
    EditCommand::Backspace => state.delete_before_cursor(),
    EditCommand::Delete => state.delete_at_cursor(),
    EditCommand::Enter => state.insert_text("↵"),
    EditCommand::MoveLeft { .. } => {
      state.text_cursor = state.text_cursor.saturating_sub(1);
    }
    EditCommand::MoveRight { .. } => {
      let max = state.text_char_len();
      state.text_cursor = (state.text_cursor + 1).min(max);
    }
    EditCommand::Home { .. } => {
      state.text_cursor = 0;
    }
    EditCommand::End { .. } => {
      state.text_cursor = state.text_char_len();
    }
    EditCommand::Copy => {
      let _ = services.clipboard.write_text(&state.text_buffer);
    }
    EditCommand::Cut => {
      let _ = services.clipboard.write_text(&state.text_buffer);
      state.text_buffer.clear();
      state.text_cursor = 0;
    }
    EditCommand::Paste => {
      if let Some(clip) = services.clipboard.read_text() {
        state.insert_text(&clip);
      }
    }
    EditCommand::SelectAll | EditCommand::MoveUp { .. } | EditCommand::MoveDown { .. } => {}
    EditCommand::Tab => state.insert_text("  "),
  }
  state.content_dirty = true;
}

fn sync_actions_from_input(services: &mut SpineServices) {
  services.actions.begin_frame();
  if services.input.backend_generation_changed_in_frame() {
    services.actions.on_backend_generation_changed();
  }
  if services.input.focus_lost_in_frame() {
    services.actions.on_focus_lost();
  }
  for &trigger in services.input.unfocused_trigger_releases() {
    services
      .actions
      .on_trigger_released_while_unfocused(trigger);
  }
  services
    .actions
    .apply_transitions(services.input.trigger_transitions());
  services.actions.advance_held();
}

fn process_frame_events(services: &mut SpineServices, state: &mut HarnessState) {
  let drained_input = services.input_capture.drain_funnel_events();
  let had_capture = !drained_input.is_empty();
  let prev_gen = services.input.backend_status().generation;
  let was_sandbox = state.text_sandbox_mode;

  services.input.begin_frame();
  services
    .input
    .set_text_input_active(state.text_sandbox_mode);
  services.input.ingest_funnel_events(drained_input);
  for error in services.input_capture.drain_errors() {
    if state.capture_errors.len() >= 8 {
      state.capture_errors.pop_front();
    }
    state.capture_errors.push_back(error.0.clone());
    state.push_log(format!("#{} [CaptureErr] {}", next_event_seq(), error.0));
    state.content_dirty = true;
  }

  services.input.poll();
  sync_actions_from_input(services);

  let mut timeline = Vec::<TimelineEntry>::new();

  let action_seq = services
    .input
    .frame_events()
    .last()
    .map_or_else(|| EventSeq(next_event_seq()), |item| item.seq);
  let actions = services.actions.drain_events();
  for event in &actions {
    timeline.push(TimelineEntry {
      seq: action_seq,
      phase_rank: 2,
      text: format!(
        "#{} [Action] {:?}:{} ({:?})",
        action_seq.0, event.scope, event.action, event.state
      ),
    });
    execute_action(services, state, event);
    if !state.running {
      return;
    }
  }

  // Re-read after action execution so `suppress_text_for_current_frame()` takes immediate effect.
  let frame_events = services.input.frame_events().to_vec();
  let is_basic_terminal =
    services.input.backend_status().active_backend == InputBackendKind::TerminalBasic;
  let mut saw_physical_key = false;

  for sequenced in frame_events {
    let seq = sequenced.seq;
    match sequenced.event {
      InputFrameEvent::Window(WindowEvent::Resized { width, height }) => {
        services.layout.resize_physical(width, height);
        services.layers.resize_physical(width, height);
        services.layers.begin_frame(&services.layout);
        services.presenter.request_render();
        state.resize_count += 1;
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 0,
          text: format!("#{} [Window] Resized {}x{}", seq.0, width, height),
        });
        state.mark_all_dirty();
      }
      InputFrameEvent::Window(WindowEvent::FocusChanged { focused }) => {
        state.focus_transitions += 1;
        if !focused {
          state.held_keys.clear();
          state.dragging_child = false;
        }
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 0,
          text: format!(
            "#{} [Window] Focus -> {}",
            seq.0,
            if focused {
              "获得焦点"
            } else {
              "失焦(闭合键鼠)"
            }
          ),
        });
        state.mark_all_dirty();
      }
      InputFrameEvent::Window(WindowEvent::BackendChanged(status)) => {
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 0,
          text: format!(
            "#{} [Window] Backend {:?} gen={} ptr={}",
            seq.0,
            status.active_backend,
            status.generation,
            pointer_tier_label(status.pointer_tier)
          ),
        });
        state.mark_all_dirty();
      }
      InputFrameEvent::Key {
        key,
        state: key_state,
        modifiers,
        synthetic,
        ..
      } => {
        saw_physical_key = true;
        if modifiers.ctrl && key == Key::Q && key_state == KeyState::Pressed {
          state.running = false;
          return;
        }
        let label = key_token(key).to_string();
        match key_state {
          KeyState::Pressed => {
            state.held_keys.insert(label.clone());
            if was_sandbox && key == Key::Esc {
              exit_text_sandbox(services, state);
            }
          }
          KeyState::Held => {
            state.held_keys.insert(label.clone());
          }
          KeyState::Released => {
            state.held_keys.remove(&label);
          }
        }
        let syn_tag = if synthetic { " [syn]" } else { "" };
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 1,
          text: format!("#{} [Key] {label} {:?}{syn_tag}", seq.0, key_state),
        });
        state.content_dirty = true;
      }
      InputFrameEvent::Text(TextInputEvent::Commit { text, is_paste }) => {
        let tag = if is_paste { " Paste" } else { "" };
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 1,
          text: format!("#{} [Text] Commit{tag} {:?}", seq.0, text),
        });
        if state.text_sandbox_mode {
          state.insert_text(&text);
        } else if is_basic_terminal
          && !is_paste
          && !state.overlay_open
          && !saw_physical_key
          && text.chars().count() == 1
          && let Some(ch) = text.chars().next()
          && let Some(action) = fallback_basic_terminal_action(state.active_tab, ch)
        {
          let synthetic_action = ActionEvent {
            scope: ActionScope::Page,
            event_type: tg_service_action::InputEventType::Keyboard,
            action: action.to_string(),
            state: KeyState::Pressed,
          };
          execute_action(services, state, &synthetic_action);
        }
        state.content_dirty = true;
      }
      InputFrameEvent::Text(TextInputEvent::Edit(command)) => {
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 1,
          text: format!("#{} [Text] Edit {:?}", seq.0, command),
        });
        if state.text_sandbox_mode {
          apply_sandbox_edit(services, state, command);
        }
      }
      InputFrameEvent::Pointer(mouse) => {
        let pos_label = mouse
          .position
          .map_or_else(|| "(-,-)".to_string(), |(x, y)| format!("({x},{y})"));
        state.last_mouse = format!(
          "{pos_label} kind={:?} btn={:?} scroll={}",
          mouse.kind,
          mouse.button,
          format_scroll(mouse.scroll)
        );
        if matches!(
          mouse.button,
          Some(MouseButton::Back | MouseButton::Forward | MouseButton::Extra(_))
        ) {
          if mouse.kind == MouseEventKind::Press {
            state.side_button_hits = state.side_button_hits.saturating_add(1);
          }
          state.last_side_button = format!("{:?} {:?}", mouse.button.unwrap(), mouse.kind);
        }
        if mouse.kind != MouseEventKind::Move {
          timeline.push(TimelineEntry {
            seq,
            phase_rank: 1,
            text: format!(
              "#{} [Pointer] {pos_label} {:?} {:?} scroll={}",
              seq.0,
              mouse.kind,
              mouse.button,
              format_scroll(mouse.scroll)
            ),
          });
        }
        if let Some((x, y)) = mouse.position {
          if mouse.kind == MouseEventKind::Press && mouse.button == Some(MouseButton::Left) {
            if state.exit_rect.contains(x, y) {
              state.running = false;
              return;
            }
            if !state.overlay_open {
              for (idx, rect) in state.tab_rects.iter().enumerate() {
                if rect.contains(x, y) {
                  switch_tab(services, state, Tab::from_index(idx));
                  break;
                }
              }
              if state.active_tab == Tab::Visual
                && let Some(parent_id) = state.clip_parent_layer
                && let Some(parent) = services.layers.layer(parent_id)
                && parent.spec.rect.contains(x, y)
              {
                state.dragging_child = true;
                state.clip_child_x = i16::try_from(x)
                  .unwrap_or(0)
                  .saturating_sub(i16::try_from(parent.spec.rect.x).unwrap_or(0))
                  .saturating_sub(6);
                state.clip_child_y = i16::try_from(y)
                  .unwrap_or(0)
                  .saturating_sub(i16::try_from(parent.spec.rect.y).unwrap_or(0))
                  .saturating_sub(1);
                state.content_dirty = true;
              }
            }
          } else if matches!(mouse.kind, MouseEventKind::Drag | MouseEventKind::Move)
            && state.dragging_child
            && !state.overlay_open
            && state.active_tab == Tab::Visual
            && let Some(parent_id) = state.clip_parent_layer
            && let Some(parent) = services.layers.layer(parent_id)
          {
            state.clip_child_x = i16::try_from(x)
              .unwrap_or(0)
              .saturating_sub(i16::try_from(parent.spec.rect.x).unwrap_or(0))
              .saturating_sub(6)
              .clamp(-12, 40);
            state.clip_child_y = i16::try_from(y)
              .unwrap_or(0)
              .saturating_sub(i16::try_from(parent.spec.rect.y).unwrap_or(0))
              .saturating_sub(1)
              .clamp(-3, 14);
            state.content_dirty = true;
          } else if mouse.kind == MouseEventKind::Release {
            state.dragging_child = false;
          }
        } else if mouse.kind == MouseEventKind::Release {
          state.dragging_child = false;
        }
        if state.active_tab == Tab::Input {
          state.content_dirty = true;
        }
      }
    }
  }

  let sequenced_async = services.async_runtime.poll_sequenced_events();
  let now = Instant::now();
  for (raw_seq, event) in sequenced_async {
    let seq = EventSeq(raw_seq);
    match event {
      HarnessEvent::Progress {
        id,
        percent,
        detail,
      } => {
        if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
          task.percent = percent;
          task.state = "运行中".to_string();
          task.label = detail.clone();
          task.last_seq = Some(raw_seq);
          state.content_dirty = true;
        }
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 3,
          text: format!("#{} [Async] Task#{} {}%", raw_seq, id.0, percent),
        });
      }
      HarnessEvent::Done {
        id,
        summary,
        finished_at,
      } => {
        state.last_wakeup_latency_us = Some(now.saturating_duration_since(finished_at).as_micros());
        if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
          task.percent = 100;
          task.state = "已完成".to_string();
          task.label = summary.clone();
          task.last_seq = Some(raw_seq);
        }
        timeline.push(TimelineEntry {
          seq,
          phase_rank: 3,
          text: format!("#{} [Async] Task#{} Done: {}", raw_seq, id.0, summary),
        });
        state.mark_all_dirty();
      }
      HarnessEvent::Status(status) => match status {
        TaskStatusEvent::Finished { id } => {
          if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
            task.last_seq = Some(raw_seq);
          }
          if state.open_link_status.contains(&format!("Task#{}", id.0)) {
            state.open_link_status = format!("Task#{} 完成: 系统已接受打开请求", id.0);
            state.content_dirty = true;
          }
          timeline.push(TimelineEntry {
            seq,
            phase_rank: 3,
            text: format!("#{} [Async] Task#{} Finished", raw_seq, id.0),
          });
        }
        TaskStatusEvent::Failed { id, error } => {
          if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
            task.state = "失败".to_string();
            task.label = error.clone();
            task.last_seq = Some(raw_seq);
          }
          if state.open_link_status.contains(&format!("Task#{}", id.0)) {
            state.open_link_status = format!("Task#{} 失败: {error}", id.0);
          }
          timeline.push(TimelineEntry {
            seq,
            phase_rank: 3,
            text: format!("#{} [Async] Task#{} Failed: {error}", raw_seq, id.0),
          });
          state.content_dirty = true;
        }
        TaskStatusEvent::Cancelled { id } => {
          if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
            task.state = "已取消".to_string();
            task.last_seq = Some(raw_seq);
          }
          timeline.push(TimelineEntry {
            seq,
            phase_rank: 3,
            text: format!("#{} [Async] Task#{} Cancelled", raw_seq, id.0),
          });
          state.content_dirty = true;
        }
        TaskStatusEvent::Expired { id } => {
          if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
            task.state = "超时".to_string();
            task.last_seq = Some(raw_seq);
          }
          timeline.push(TimelineEntry {
            seq,
            phase_rank: 3,
            text: format!("#{} [Async] Task#{} Expired", raw_seq, id.0),
          });
          state.content_dirty = true;
        }
        TaskStatusEvent::Panicked { id } => {
          if let Some(task) = state.tasks.iter_mut().find(|item| item.id == id) {
            task.state = "Panic".to_string();
            task.last_seq = Some(raw_seq);
          }
          timeline.push(TimelineEntry {
            seq,
            phase_rank: 3,
            text: format!("#{} [Async] Task#{} Panicked", raw_seq, id.0),
          });
          state.content_dirty = true;
        }
      },
    }
  }

  timeline.sort_by_key(|entry| (entry.seq, entry.phase_rank));
  for entry in timeline {
    state.push_log(entry.text);
  }

  if let Some((seq, handle)) = state.active_handle.as_ref() {
    match handle.poll() {
      Ok(result) => {
        state.handle_status = format!("Handle#{seq} 结果: {result}");
        state.active_handle = None;
        state.content_dirty = true;
      }
      Err(err) if err.is_empty() => {}
      Err(_) => {
        state.handle_status = format!("Handle#{seq} 已断开（无结果/已取消）");
        state.active_handle = None;
        state.content_dirty = true;
      }
    }
  }

  if services.input.backend_status().generation != prev_gen {
    state.mark_all_dirty();
  }
  if had_capture {
    state.chrome_dirty = true;
  }
}

fn run_loop(services: &mut SpineServices, state: &mut HarnessState) -> Result<(), HostFault> {
  set_lifecycle_phase(LifecyclePhase::Runtime);
  let mut last_tick = Instant::now();
  let mut next_anim = Instant::now();

  while state.running {
    let now = Instant::now();
    let dt = now.saturating_duration_since(last_tick);
    last_tick = now;
    services.input_method.update(dt);

    process_frame_events(services, state);
    if !state.running {
      break;
    }
    if state.pending_panic {
      panic!("simulated runtime fault for real-machine terminal recovery test");
    }

    if let Some(until) = state.panic_armed_until
      && now >= until
    {
      state.panic_armed_until = None;
      state.content_dirty = true;
    }

    if state.active_tab == Tab::Visual && state.animate_visual && now >= next_anim {
      state.anim_tick = state.anim_tick.wrapping_add(1);
      state.anim_dirty = true;
      next_anim = now + Duration::from_millis(16);
    }

    if state.chrome_dirty || state.content_dirty || state.anim_dirty {
      with_fault_domain(HostFaultDomain::TerminalRender, || {
        present_frame(services, state)
      })
      .map_err(|error| {
        HostFault::error(
          HostFaultDomain::TerminalRender,
          format!("终端呈现失败: {error}"),
        )
      })?;
    }

    // Sleep until the next animation deadline, panic-arm expiry, IME reconcile, or cross-source wake.
    let wait_budget = if state.active_tab == Tab::Visual && state.animate_visual {
      next_anim.saturating_duration_since(Instant::now())
    } else if let Some(until) = state.panic_armed_until {
      until
        .saturating_duration_since(Instant::now())
        .min(Duration::from_millis(250))
    } else {
      Duration::from_millis(500)
    };
    if !wait_budget.is_zero() {
      services
        .async_runtime
        .wait_until(Instant::now() + wait_budget);
      state.wakeups = state.wakeups.saturating_add(1);
    }
  }
  Ok(())
}

fn main() -> ExitCode {
  let hook_policy = match parse_hook_policy() {
    Ok(policy) => policy,
    Err(message) => {
      eprintln!("{message}");
      return ExitCode::from(2);
    }
  };

  let log_path = crash_log_path();
  install_panic_hook(restore_idle_terminal, log_path.clone());

  let boot_result =
    catch_host_fault(HostFaultDomain::Boot, || boot_spine(hook_policy)).and_then(|inner| inner);
  let (mut services, mut state) = match boot_result {
    Ok(pair) => pair,
    Err(fault) => {
      let _ = finalize_host_fault("spine-live-boot", &fault, &log_path);
      restore_idle_terminal();
      eprintln!("启动失败: {fault}\n崩溃日志: {}", log_path.display());
      return ExitCode::from(fault.exit_code());
    }
  };

  let runtime_result = catch_host_fault(HostFaultDomain::Runtime, || {
    run_loop(&mut services, &mut state)
  })
  .and_then(|inner| inner);

  let shutdown_result =
    catch_host_fault(HostFaultDomain::Shutdown, || shutdown_spine(&mut services))
      .and_then(|inner| inner);

  if let Err(ref fault) = runtime_result {
    let _ = finalize_host_fault("spine-live-runtime", fault, &log_path);
    eprintln!(
      "受控异常已捕获并完成终端恢复: {fault}\n崩溃日志: {}",
      log_path.display()
    );
  }

  match (runtime_result, shutdown_result) {
    (Ok(()), Ok(true)) => {
      println!(
        "TUI GAME 5 层漏斗实机验证台已干净退出（共呈现 {} 帧，跨源唤醒 {} 次）。",
        state.frame_count, state.wakeups
      );
      ExitCode::SUCCESS
    }
    (Err(fault), _) => ExitCode::from(fault.exit_code()),
    (Ok(()), Ok(false)) => {
      eprintln!("退出清理未完全完成，但已尝试恢复终端。");
      ExitCode::from(ProcessExitCode::SHUTDOWN_INCOMPLETE)
    }
    (Ok(()), Err(fault)) => {
      let _ = finalize_host_fault("spine-live-shutdown", &fault, &log_path);
      restore_idle_terminal();
      eprintln!("关机异常: {fault}\n崩溃日志: {}", log_path.display());
      ExitCode::from(fault.exit_code())
    }
  }
}
