//! Measure repeatable frame workloads without starting the host or attaching a terminal.
//!
//! Run `cargo run --release --example perf_bench --locked -- --out baseline.json`.
//! Use `--filter <substring>` and `--iters <positive count>` for targeted comparisons.
//! Keep the iteration count fixed when comparing scrolling and alternating frames.
//! Counters include successful Rust allocation, zeroed allocation and reallocation requests
//! (full new size), excluding frees, native Lua heap operations and measurement bookkeeping.

use serde::Serialize;
use serde_json::{Value, json};
use std::{
  alloc::{GlobalAlloc, Layout, System},
  env, fs,
  hint::black_box,
  io::{self, Write},
  num::NonZeroU16,
  path::{Path, PathBuf},
  process::Command,
  sync::atomic::{AtomicU64, Ordering::Relaxed},
  time::{Duration, Instant},
};
use tg_service_async::{AsyncRuntime, TaskStatusEvent};
use tg_service_canvas::{CanvasCell, CellEffectRegion, CellSurface};
use tg_service_compositor::{ComposedCell, ComposedFrame, FrameCompositor};
use tg_service_file::FileEvent;
use tg_service_input::{MouseEvent, MouseEventKind};
use tg_service_layer::{LayerBand, LayerGroupId, LayerId, LayerService, LayerSpec};
use tg_service_layout::{LayoutService, Rect, Size};
use tg_service_log::LogService;
use tg_service_lua::{
  LuaApiConfig, LuaEventBroker, LuaEventData, LuaEventRoute, LuaHostCommand, LuaRoutableEvent,
  LuaService, LuaSession, LuaSessionKind, LuaSessionSpec, LuaSessionToken, LuaTaskOperation,
};
use tg_service_package::PackageService;
use tg_service_presenter::FramePresenter;
use tg_service_render::RenderService;
use tg_service_rich_text::{TextColor, TextStyle};
use tg_service_text_layout::{DrawTextParams, TextWrapMode, layout_text_lines, measure_draw_text};
use tg_service_widget::{
  GridLimit, HitAreaOptions, HitAreaService, MarkdownService, MarkdownViewOptions, SliceService,
  TableGrid, TableGridOptions, TextInputService, UiObjectPool,
};

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
static CALLS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

fn record(ptr: *mut u8, size: usize) -> *mut u8 {
  if !ptr.is_null() {
    CALLS.fetch_add(1, Relaxed);
    BYTES.fetch_add(size as u64, Relaxed);
  }
  ptr
}

// SAFETY: All pointers and layouts pass unchanged to System. Counters never allocate or panic.
unsafe impl GlobalAlloc for CountingAllocator {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    record(unsafe { System.alloc(layout) }, layout.size())
  }
  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    record(unsafe { System.alloc_zeroed(layout) }, layout.size())
  }
  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    unsafe { System.dealloc(ptr, layout) }
  }
  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    record(unsafe { System.realloc(ptr, layout, size) }, size)
  }
}

fn reset() {
  CALLS.store(0, Relaxed);
  BYTES.store(0, Relaxed);
}

fn snapshot() -> (u64, u64) {
  (CALLS.load(Relaxed), BYTES.load(Relaxed))
}

#[derive(Clone, Copy, Serialize)]
struct Sample {
  ns: u64,
  allocs: u64,
  alloc_bytes: u64,
}

impl Sample {
  fn plus(self, other: Self) -> Self {
    Self {
      ns: self.ns + other.ns,
      allocs: self.allocs + other.allocs,
      alloc_bytes: self.alloc_bytes + other.alloc_bytes,
    }
  }
}

fn measure<T>(operation: impl FnOnce() -> T) -> (Sample, T) {
  reset();
  let start = Instant::now();
  let output = black_box(operation());
  let ns = start.elapsed().as_nanos() as u64;
  let (allocs, alloc_bytes) = snapshot();
  (
    Sample {
      ns,
      allocs,
      alloc_bytes,
    },
    output,
  )
}

const WARMUP: usize = 6;

fn series(n: usize, mut run: impl FnMut(usize) -> Sample) -> Value {
  for i in 0..WARMUP {
    run(i);
  }
  let samples: Vec<_> = (0..n).map(&mut run).collect();
  stats(&samples)
}

fn stats(samples: &[Sample]) -> Value {
  let n = samples.len();
  let mut times: Vec<_> = samples.iter().map(|s| s.ns).collect();
  times.sort_unstable();
  json!({
    "iters": n,
    "median_us": (times[(n-1)/2] as f64 + times[n/2] as f64) / 2000.0,
    "p95_us": times[(95*n).div_ceil(100)-1] as f64 / 1000.0,
    "allocs_per_iter": samples.iter().map(|s| s.allocs).sum::<u64>() as f64 / n as f64,
    "alloc_bytes_per_iter": samples.iter().map(|s| s.alloc_bytes).sum::<u64>() as f64 / n as f64,
    "samples": samples,
  })
}

// Hash visible values in row order, independent of struct padding, allocation and layer IDs.
struct Digest(u64);

impl Digest {
  fn new() -> Self {
    Self(0xcbf29ce484222325)
  }

  fn push(&mut self, value: u64) {
    self.0 = (self.0 ^ value).wrapping_mul(0x100000001b3);
  }

  fn styled(&mut self, text: &str, style: TextStyle) {
    self.push(text.len() as u64);
    for byte in text.bytes() {
      self.push(byte as u64);
    }
    for color in [style.foreground, style.background] {
      self.push(match color {
        None => 0,
        Some(TextColor::Transparent) => 1,
        Some(TextColor::Terminal(c)) => 2 + c as u64,
        Some(TextColor::Rgb { r, g, b }) => u32::from_be_bytes([1, r, g, b]) as u64,
        Some(TextColor::ForceRgb { r, g, b }) => u32::from_be_bytes([2, r, g, b]) as u64,
      });
    }
    self.push(u64::from_le_bytes([
      style.bold as u8,
      style.dim as u8,
      style.italic as u8,
      style.underline as u8,
      style.strike as u8,
      style.blink as u8,
      style.reverse as u8,
      style.hidden as u8,
    ]));
  }

  fn cell(&mut self, cell: &CanvasCell) {
    self.push(1 + cell.is_continuation() as u64);
    self.styled(cell.text.as_str(), cell.style);
  }

  fn layer(&mut self, layers: &LayerService, id: LayerId) {
    let buffer = &layers.layer(id).unwrap().buffer;
    assert!(buffer.any_written_row());
    self.push(buffer.width() as u64);
    self.push(buffer.height() as u64);
    for (cell, written) in buffer.cells_slice().iter().zip(buffer.written_slice()) {
      self.push(*written as u64);
      self.cell(cell);
    }
  }

  fn frame(&mut self, frame: &ComposedFrame) {
    self.push(frame.width() as u64);
    self.push(frame.height() as u64);
    for y in 0..frame.height() {
      for cell in frame.row(y).unwrap() {
        match cell {
          ComposedCell::Empty => self.push(0),
          ComposedCell::Text(cell) => self.cell(cell),
        }
      }
    }
  }

  fn hex(&self) -> Value {
    json!(format!("0x{:016x}", self.0))
  }
}

fn geometry(width: u16, height: u16) -> LayoutService {
  let mut layout = LayoutService::new();
  layout.resize_physical(width, height);
  layout.set_developer_viewport(Rect {
    x: 0,
    y: 0,
    width,
    height,
  });
  layout
}

fn text_layout(n: usize) -> Value {
  let inputs: Vec<_> = (0..200)
    .map(|i| DrawTextParams {
      text: match i % 3 {
        0 => format!("Row {i:03}: repeat this ASCII paragraph across the next line."),
        1 => format!("行 {i:03}：中英混排，检查宽字符的折行与标点。Layout example."),
        _ => format!("f%<fg:red>Row {i:03}</fg> styled <b>heading</b> and 世界 in rich text."),
      },
      wrap_mode: TextWrapMode::Auto,
      max_width: Some(32),
      ..Default::default()
    })
    .collect();
  let mut lines = Vec::with_capacity(inputs.len());
  let mut result = series(n, |_| {
    measure(|| {
      lines.clear();
      for params in &inputs {
        lines.push((measure_draw_text(params), layout_text_lines(params)));
      }
    })
    .0
  });
  let mut hash = Digest::new();
  for ((width, height), rows) in lines {
    hash.push(width as u64);
    hash.push(height as u64);
    assert_eq!(height as usize, rows.len());
    for row in rows {
      hash.push(row.width as u64);
      for item in row.items {
        hash.push(item.width as u64);
        hash.push(item.source_offset.unwrap_or(usize::MAX) as u64);
        hash.styled(&item.text, item.style);
      }
    }
  }
  result["checksum"] = hash.hex();
  result
}

const GROUP: LayerGroupId = LayerGroupId::DEFAULT_SESSION;

fn layer(layers: &mut LayerService, order: i32, rect: Rect) -> LayerId {
  let mut spec = LayerSpec::new(GROUP, LayerBand::Session, rect);
  spec.layer_order = order;
  spec.opaque = order == 0;
  layers.create_layer(spec)
}

fn style(i: u8) -> TextStyle {
  TextStyle {
    foreground: Some(TextColor::Rgb {
      r: 198,
      g: 140 + i * 9,
      b: 100,
    }),
    background: Some(if i == 0 {
      TextColor::Rgb {
        r: 10,
        g: 22,
        b: 35,
      }
    } else {
      TextColor::Transparent
    }),
    bold: i % 2 == 1,
    ..Default::default()
  }
}

fn scene(count: u8) -> (LayerService, LayerId) {
  let mut layers = LayerService::new();
  let mut render = RenderService::new();
  layers.begin_frame(&geometry(160, 50));
  let rect = Rect {
    x: 0,
    y: 0,
    width: 160,
    height: 50,
  };
  let base = layer(&mut layers, 0, rect);
  render.draw_filled_rect_styled(&mut layers, base, 0, 0, 160, 50, '.', style(0));
  for i in 1..count {
    let id = layer(&mut layers, i32::from(i), rect);
    for y in 0..50 {
      let x = (y * 7 + i32::from(i) * 31) % 140;
      render.draw_styled_text(&mut layers, id, x, y, "RGB ▸ 画布 ABC 中文", style(i));
    }
  }
  (layers, base)
}

struct Counter(usize);

impl Write for Counter {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.0 += black_box(bytes).len();
    Ok(bytes.len())
  }
  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

fn render_present(n: usize, rows: u16) -> Value {
  let (mut layers, base) = scene(4);
  let mut render = RenderService::new();
  let compositor = FrameCompositor::new();
  let mut presenter = FramePresenter::new();
  let mut hash = Digest::new();
  let mut compose = Vec::with_capacity(n);
  let mut present = Vec::with_capacity(n);
  let mut bytes = Vec::with_capacity(n);
  let mut result = series(n, |i| {
    layers.clear_dirty_tracking();
    let ch = if i.is_multiple_of(2) { 'A' } else { 'B' };
    render.draw_filled_rect_styled(
      &mut layers,
      base,
      0,
      if rows == 3 { 21 } else { 0 },
      160,
      rows,
      ch,
      style(0),
    );
    let (a, (frame, dirty)) =
      measure(|| (compositor.compose(&layers), compositor.dirty_rows(&layers)));
    assert_eq!(dirty[0].count_ones(), u32::from(rows));
    let mut counter = Counter(0);
    let (b, ()) = measure(|| {
      presenter
        .present_to_writer(&frame, &mut counter, false, None, true, Some(&dirty))
        .unwrap()
    });
    if i == 0 {
      compose.clear();
      present.clear();
      bytes.clear();
      hash = Digest::new();
    }
    compose.push(a);
    present.push(b);
    bytes.push(counter.0);
    hash.frame(&frame);
    a.plus(b)
  });
  result["compose"] = stats(&compose);
  result["present"] = stats(&present);
  result["compose_median_us"] = result["compose"]["median_us"].clone();
  result["present_median_us"] = result["present"]["median_us"].clone();
  result["ansi_bytes_per_frame"] = json!(bytes.iter().sum::<usize>() as f64 / n as f64);
  result["ansi_bytes"] = json!(bytes);
  result["checksum"] = hash.hex();
  result
}

fn popup(n: usize) -> Value {
  let (mut layers, _) = scene(5);
  let mut render = RenderService::new();
  let mut popup_spec = LayerSpec::new(
    LayerGroupId::SYSTEM_POPUP,
    LayerBand::SystemPopup,
    Rect {
      x: 45,
      y: 17,
      width: 70,
      height: 16,
    },
  );
  popup_spec.layer_order = 5;
  let id = layers.create_layer(popup_spec);
  let compositor = FrameCompositor::new();
  let mut capture = Digest::new();
  let mut output = Digest::new();
  let mut result = series(n, |i| {
    render.draw_filled_rect_styled(&mut layers, id, 0, 0, 70, 16, ' ', style(0));
    render.draw_styled_text(&mut layers, id, 4, 3, "弹窗 • Confirm", style(2));
    let (sample, (frame, background, _dirty_rows)) =
      measure(|| compositor.compose_with_popup_capture(&layers, true));
    if i == n - 1 {
      capture = Digest::new();
      output = Digest::new();
      capture.frame(background.as_ref().expect("popup-free capture"));
      output.frame(&frame);
    }
    sample
  });
  assert_ne!(capture.0, output.0);
  result["capture_checksum"] = capture.hex();
  result["checksum"] = output.hex();
  result["compose_median_us"] = result["median_us"].clone();
  result
}

fn wide(n: usize) -> Value {
  let (mut layers, base) = scene(1);
  let mut render = RenderService::new();
  let id = layer(
    &mut layers,
    1,
    Rect {
      x: 0,
      y: 0,
      width: 160,
      height: 50,
    },
  );
  let text = "界🙂ABCD".repeat(20);
  for y in 0..50 {
    render.draw_styled_text(&mut layers, base, 0, y, &text, style(0));
    render.draw_styled_text(&mut layers, id, -1, y, "中日", style(1));
    render.draw_styled_text(&mut layers, id, 157, y, "🙂界", style(2));
  }
  let compositor = FrameCompositor::new();
  let mut hash = Digest::new();
  let mut result = series(n, |i| {
    let (s, frame) = measure(|| compositor.compose(&layers));
    if i == n - 1 {
      hash = Digest::new();
      hash.frame(&frame);
    }
    s
  });
  result["checksum"] = hash.hex();
  result["compose_median_us"] = result["median_us"].clone();
  result
}

// Keep a viewport-sized backing buffer and change its logical source offset on scroll.
fn widget_frames(
  n: usize,
  size: Size,
  mut draw: impl FnMut(&mut LayerService, LayerId) -> Sample,
) -> Value {
  let mut layers = LayerService::new();
  layers.begin_frame(&geometry(size.width, size.height));
  let rect = Rect {
    x: 0,
    y: 0,
    width: size.width,
    height: size.height,
  };
  let id = layer(&mut layers, 0, rect);
  let mut spec = layers.layer(id).unwrap().spec.clone();
  let mut phase = |scroll: bool| {
    let mut hash = Digest::new();
    let mut result = series(n, |i| {
      if i == 0 {
        hash = Digest::new();
      }
      spec.source_y = if scroll { (1 + i % 400) as u16 } else { 0 };
      layers.upsert_layer(id, spec.clone());
      let sample = draw(&mut layers, id);
      hash.layer(&layers, id);
      sample
    });
    result["checksum"] = hash.hex();
    result
  };
  let mut steady = phase(false);
  let scrolling = phase(true);
  assert_ne!(steady["checksum"], scrolling["checksum"]);
  steady["scroll"] = scrolling;
  steady
}

fn markdown(n: usize) -> Value {
  let mut document = String::new();
  for section in 0..10 {
    document.push_str(&format!("# Section {section} 文档\n\n"));
    let (language, line) = if section % 2 == 0 {
      ("rust", "let n: usize = items.len(); // 范例")
    } else {
      ("lua", "local n = math.floor(42.5) -- 范例")
    };
    document.push_str(&format!("```{language}\n"));
    for _ in 0..10 {
      document.push_str(line);
      document.push('\n');
    }
    document.push_str("```\n");
    for row in 0..18 {
      document.push_str(&format!(
        "{section}.{row} 中文 **Markdown** [link](https://example.org/{row}) and `code`.\n\n"
      ));
    }
  }
  assert_eq!(document.lines().count(), 500);
  let options = MarkdownViewOptions::new(document);
  let service = MarkdownService::new();
  let mut pool = UiObjectPool::new();
  let id = service.create(&mut pool, options.clone()).unwrap();
  let code = Default::default();
  widget_frames(
    n,
    Size {
      width: 80,
      height: 30,
    },
    |layers, layer| {
      pool.begin_render();
      measure(|| {
        let layout = service.layout(&options, 80, false, &code);
        assert!(service.render_layout(&mut pool, id, layer, &layout, layers));
      })
      .0
    },
  )
}

fn table(n: usize) -> Value {
  let rows = (0..1000)
    .map(|r| {
      (0..8)
        .map(|c| format!("{r:04}/{c} 换行 wrapped value"))
        .collect()
    })
    .collect();
  let grid = TableGrid::new(
    rows,
    TableGridOptions {
      max_width: GridLimit::Uniform(NonZeroU16::new(13)),
      ..Default::default()
    },
  );
  let hits = HitAreaService::new();
  let mut pool = UiObjectPool::new();
  let mut input = TextInputService::new();
  let ids: Vec<_> = (0..200)
    .map(|_| {
      hits.create(
        &mut pool,
        HitAreaOptions {
          hover_move: false,
          drag: false,
          event_passthrough: false,
        },
      )
    })
    .collect();
  let mut scans = Vec::with_capacity(2 * (n + WARMUP));
  let mut result = widget_frames(
    n,
    Size {
      width: 120,
      height: 40,
    },
    |layers, layer| {
      let y = layers.layer(layer).unwrap().spec.source_y;
      pool.begin_render();
      let (draw, ()) = measure(|| {
        grid.draw(layers, layer, (0, 0), Duration::ZERO);
        for &id in &ids {
          assert!(hits.render(
            &mut pool,
            id,
            layer,
            Rect {
              x: 5,
              y,
              width: 100,
              height: 32
            },
            layers
          ));
        }
      });
      let (scan, handled) = measure(|| {
        hits.route_mouse_event(
          &mut pool,
          &mut input,
          layers,
          MouseEvent {
            x: 50,
            y: 16,
            kind: MouseEventKind::Move,
            button: None,
            scroll: None,
          },
        )
      });
      assert!(handled && hits.is_hovered(&pool, *ids.last().unwrap()));
      while pool.pop_event().is_some() {}
      scans.push(scan);
      draw.plus(scan)
    },
  );
  result["hit_scan"] = stats(&scans[WARMUP..WARMUP + n]);
  result["scroll"]["hit_scan"] = stats(&scans[n + 2 * WARMUP..]);
  result
}

const STEP: Duration = Duration::from_nanos(16_666_667);

struct Deployment(PathBuf);

impl Drop for Deployment {
  fn drop(&mut self) {
    fs::remove_dir_all(&self.0).expect("remove synthetic Lua deployment");
  }
}

fn script(source: &str) -> (Deployment, LuaSession) {
  let path = env::temp_dir().join(format!("tg-perf-{}", std::process::id()));
  fs::create_dir(&path).unwrap();
  let deployment = Deployment(path);
  let entry = deployment.0.join("scripts/main.lua");
  fs::create_dir(deployment.0.join("scripts")).unwrap();
  fs::create_dir(deployment.0.join("assets")).unwrap();
  fs::write(&entry,format!("function HandleEvent(e) end\nfunction UpdateFrame(dt,alpha) end\nfunction Update(dt) end\n{source}")).unwrap();
  let session = LuaService::new()
    .create_session(LuaSessionSpec {
      package_id: "perf_bench".into(),
      session_kind: LuaSessionKind::Game,
      entry_path: entry,
      fixed_delta: STEP,
      base_size: Size {
        width: 128,
        height: 128,
      },
      continue_data: None,
      best_data: None,
      save_game_enabled: false,
      save_best_enabled: false,
    })
    .unwrap();
  (deployment, session)
}

fn prepare(session: &mut LuaSession, layers: &mut LayerService, layout: &LayoutService) {
  session.with_objects_mut(|pool| pool.begin_frame()).unwrap();
  session.render().unwrap();
  layers.begin_frame(layout);
  session
    .with_objects_mut(|pool| {
      pool.ui_mut().begin_render();
      pool.ui().prepare_canvas(layers, layout);
    })
    .unwrap();
}

// Six assignments, each with three constants, five arithmetic operations and a move.
const SHADER: &str = r#"
local root, a, b, shader
local nested, extent = NESTED, EXTENT
function Init(ctx)
  root = slice.create(128,128,{layer=3})
  if nested then
    a = slice.create(80,80,{layer=1})
    b = slice.create(80,80,{layer=2})
  end
  shader = effect.compile_shader([[
    fg_r = fg_r * 0.65 + x * 0.25 + y * 0.1;
    fg_g = fg_g * 0.73 + y * 0.20 + x * 0.1;
    fg_b = fg_b * 0.55 + x * 0.30 + y * 0.2;
    bg_r = bg_r * 0.80 + y * 0.14 + x * 0.1;
    bg_g = bg_g * 0.62 + x * 0.18 + y * 0.3;
    bg_b = bg_b * 0.57 + y * 0.27 + x * 0.2;
  ]])
end
function Render()
  draw.fill_rect(0,0,128,128,{char='P',fg=color.WHITE,slice_id=root})
  if nested then
    draw.fill_rect(0,0,80,80,{char='A',fg=color.GREEN,slice_id=a})
    draw.fill_rect(0,0,80,80,{char='B',fg=color.RED,slice_id=b})
    slice.draw(a,8,8)
    slice.draw(b,40,40)
  end
  slice.draw(root,0,0)
  for i=1,2 do
    effect.run_pipeline(0,0,extent,extent,{scope=effect.SLICE,slice_id=root,pattern='radial',tint_fg=color.BLUE,intensity=0.35})
    effect.run_shader(shader,0,0,extent,extent,{scope=effect.SLICE,slice_id=root})
  end
end
function Update(dt)
  if nested then
    local function check(id,x,y,ch)
      local cells = effect.cells(x,y,4,4,{scope=effect.SLICE,slice_id=id})
      debug.assert(cells.n == 16 and cells[1].char == ch)
    end
    check(root,48,48,'P')
    check(a,40,40,'A')
    check(b,8,8,'B')
  end
end
"#;

fn shader(n: usize, extent: u16, nested: bool) -> Value {
  let source = SHADER
    .replace("NESTED", &nested.to_string())
    .replace("EXTENT", &extent.to_string());
  let (_deployment, mut session) = script(&source);
  let layout = geometry(128, 128);
  let mut layers = LayerService::new();
  let mut render = RenderService::new();
  let mut layer_ids = Vec::new();
  let mut queries = Vec::with_capacity(n + WARMUP);
  let mut result = series(n, |_| {
    prepare(&mut session, &mut layers, &layout);
    layer_ids = session
      .with_objects(|pool| {
        let ui = pool.ui();
        SliceService::new()
          .ids(ui)
          .into_iter()
          .map(|id| ui.slice_layer(id).unwrap())
          .collect()
      })
      .unwrap();
    if nested {
      // Lua slice.draw places top-level slices only. Bind the two earlier replay targets
      // under the shader target with the public layer API before the timed replay.
      assert_eq!(layer_ids.len(), 3);
      let parent = layer_ids[0];
      let order = layers.layer(parent).unwrap().spec.layer_order;
      for (index, &child) in layer_ids[1..].iter().enumerate() {
        let mut spec = layers.layer(child).unwrap().spec.clone();
        spec.parent = Some(parent);
        spec.layer_order = order + index as i32 + 1;
        layers.upsert_layer(child, spec);
      }
      assert_eq!(layers.descendant_layers(parent), layer_ids[1..]);
    }
    let sample = measure(|| {
      session
        .replay_draw_commands(&mut render, &mut layers)
        .unwrap()
    })
    .0;
    if nested {
      queries.push(measure(|| session.update().unwrap()).0);
    }
    sample
  });
  let compositor = FrameCompositor::new();
  let mut hash = Digest::new();
  let frame = compositor.compose(&layers);
  hash.frame(&frame);
  if nested {
    assert!(matches!(frame.get(48,48),Some(ComposedCell::Text(c)) if c.text == "B"));
    result["update_with_slice_queries"] = stats(&queries[WARMUP..]);
  }
  result["checksum"] = hash.hex();
  result["replay_median_us"] = result["median_us"].clone();
  let composed = compositor.compose_group(&layers, GROUP);
  let snapshot = layers.snapshot_cells(GROUP, &composed);
  let mut sources = Vec::new();
  let mut buffers = Vec::new();
  for (index, id) in layer_ids.into_iter().enumerate() {
    let mut buffer = Digest::new();
    buffer.layer(&layers, id);
    buffers.push(buffer.hex());
    let cells = snapshot.cells(
      Some(CellSurface(id.0)),
      CellEffectRegion {
        x: 0,
        y: 0,
        width: 128,
        height: 128,
        include_continuation: true,
      },
    );
    assert_eq!(cells.len(), if index == 0 { 128 * 128 } else { 80 * 80 });
    let mut source = Digest::new();
    for c in cells {
      source.push(c.x as u64);
      source.push(c.y as u64);
      source.push(c.written as u64);
      source.cell(&c.cell);
    }
    sources.push(source.hex());
  }
  result["source_checksums"] = json!(sources);
  result["layer_checksums"] = json!(buffers);
  result["l2_ops"] = json!(54);
  result["shader_cell_visits"] = json!(4 * u32::from(extent).pow(2));
  session.stop();
  result
}

const GRID: &str = r#"
local root, child, runs
function Init(ctx)
  root = slice.create(128,128)
  child = widget.scrollbox.create(128,64)
  runs = {}
  for j=1,32 do runs[j] = {x=2*(j-1),y=0,text='AB',fg=color.GREEN} end
end
function Render()
  for i=0,63 do
    local target = i < 32 and root or child
    local y = (i % 32)*2
    draw.grid(0,y,runs,{slice_id=target})
    draw.text(0,y+1,'Text 文字 mixed width',{slice_id=target,fg=color.WHITE})
  end
  widget.scrollbox.draw(child,0,64,{slice_id=root})
  slice.draw(root,0,0)
end
"#;

fn lua_frames(n: usize, mut session: LuaSession, official: bool) -> Value {
  let layout = if official {
    geometry(100, 40)
  } else {
    geometry(128, 128)
  };
  let mut layers = LayerService::new();
  let mut render = RenderService::new();
  let mut result = series(n, |_| {
    measure(|| {
      if official {
        session.update().unwrap();
        session.update_frame(STEP, 0.0).unwrap();
      }
      prepare(&mut session, &mut layers, &layout);
      session
        .replay_draw_commands(&mut render, &mut layers)
        .unwrap();
    })
    .0
  });
  let frame = FrameCompositor::new().compose(&layers);
  if !official {
    for y in [0, 64, 126] {
      assert!(matches!(frame.get(0,y),Some(ComposedCell::Text(c)) if c.text == "A"));
    }
  } else {
    result["phase"] = json!("stop (localized start screen, fixed update at 60 Hz)");
  }
  let mut hash = Digest::new();
  hash.frame(&frame);
  result["checksum"] = hash.hex();
  session.stop();
  result
}

enum Event {
  File(FileEvent),
  Status,
}

impl From<FileEvent> for Event {
  fn from(event: FileEvent) -> Self {
    Self::File(event)
  }
}
impl From<TaskStatusEvent> for Event {
  fn from(_: TaskStatusEvent) -> Self {
    Self::Status
  }
}

// Complete real translation I/O and drop all runtime workers before resetting the counters.
fn tetris_session() -> LuaSession {
  let root = Path::new(env!("CARGO_MANIFEST_DIR"));
  let mut packages = PackageService::new();
  packages.scan_all(root, &mut LogService::new(), "en_us", "{value:missing_key}");
  let games = packages.games();
  let package = games
    .iter()
    .find(|p| p.mod_id == "tui_game_official_tetris")
    .expect("official Tetris package");
  let game = package.game.as_ref().unwrap();
  let entry = packages.validate_for_launch(package).unwrap();
  let keys: std::collections::HashMap<_, _> = game
    .actions
    .iter()
    .map(|(k, v)| (k.clone(), v.keys.clone()))
    .collect();
  let mut session = LuaService::new()
    .create_session_with_api(
      LuaSessionSpec {
        package_id: package.mod_id.clone(),
        session_kind: LuaSessionKind::Game,
        entry_path: entry,
        fixed_delta: STEP,
        base_size: Size {
          width: 100,
          height: 40,
        },
        continue_data: None,
        best_data: None,
        save_game_enabled: game.save,
        save_best_enabled: game.score.as_ref().is_some_and(|score| score.enabled),
      },
      LuaApiConfig {
        key_actions: keys.clone(),
        key_default_actions: keys,
        package_target_fps: game.target_fps.map(|fps| fps as u16),
        language_code: "en_us".into(),
        ..Default::default()
      },
    )
    .unwrap();
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let owner = LuaSessionToken {
    kind: LuaSessionKind::Game,
    generation: 1,
  };
  let mut broker = LuaEventBroker::new();
  broker.synchronize_sessions(Some(owner), None);
  let commands = session.take_host_commands();
  let [
    LuaHostCommand::I18nRequest {
      request_id,
      task,
      kind,
      language_code,
      callback_language_code,
      ..
    },
  ] = commands.as_slice()
  else {
    panic!("expected initial translation request")
  };
  let id = runtime.try_submit(task.clone()).unwrap();
  broker
    .register_task(
      id,
      owner,
      LuaTaskOperation::I18n {
        request_id: *request_id,
        kind: *kind,
        language_code: language_code.clone(),
        callback_language_code: callback_language_code.clone(),
      },
      LuaEventRoute::HandleEvent,
    )
    .unwrap();
  let start = Instant::now();
  loop {
    for event in runtime.poll_events() {
      if let Event::File(file) = event {
        broker
          .route_service_event(1, LuaRoutableEvent::File(&file))
          .unwrap();
      }
    }
    if let Some(delivery) = broker.drain_frame(owner.kind).first() {
      assert!(matches!(delivery.event.data, LuaEventData::I18n(_)));
      session.dispatch_event(delivery).unwrap();
      return session;
    }
    assert!(
      start.elapsed() < Duration::from_secs(5),
      "translation timeout"
    );
    std::thread::yield_now();
  }
}

type Scenario = (&'static str, fn(usize) -> Value);
const SCENARIOS: [Scenario; 12] = [
  ("render_full_160x50", |n| render_present(n, 50)),
  ("render_dirty_6pct_160x50", |n| render_present(n, 3)),
  ("render_popup_capture_160x50", popup),
  ("render_wide_cjk_160x50", wide),
  ("lua_shader_leaf_16x16", |n| shader(n, 16, false)),
  ("lua_shader_leaf_128x128", |n| shader(n, 128, false)),
  ("lua_shader_occluded_subtree_128x128", |n| {
    shader(n, 128, true)
  }),
  ("lua_high_density_grid_text", |n| {
    let (_deployment, session) = script(GRID);
    lua_frames(n, session, false)
  }),
  ("lua_official_tetris_steady", |n| {
    lua_frames(n, tetris_session(), true)
  }),
  ("text_layout_ascii_rich_repeat", text_layout),
  ("widget_markdown_fenced_code", markdown),
  ("widget_table_1000_rows_hit", table),
];

fn summary(name: &str, result: &Value) {
  let mut extra = String::new();
  for (label, metric) in [
    ("compose", &result["compose_median_us"]),
    ("present", &result["present_median_us"]),
    ("ANSI B", &result["ansi_bytes_per_frame"]),
    ("scroll", &result["scroll"]["median_us"]),
    ("hit", &result["hit_scan"]["median_us"]),
    ("visits", &result["shader_cell_visits"]),
  ] {
    if let Some(value) = metric.as_f64() {
      extra.push_str(&format!(" {label}={value:.1}"));
    }
  }
  println!(
    "{name:<36} {:>11.2} {:>11.2} {:>12.2} {:>15.2}  {}{}",
    result["median_us"].as_f64().unwrap(),
    result["p95_us"].as_f64().unwrap(),
    result["allocs_per_iter"].as_f64().unwrap(),
    result["alloc_bytes_per_iter"].as_f64().unwrap(),
    result["checksum"].as_str().unwrap(),
    extra
  );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let mut args = env::args().skip(1);
  let mut filter = String::new();
  let mut out = None;
  let mut n = 150;
  while let Some(flag) = args.next() {
    let value = args
      .next()
      .ok_or("expected --out PATH, --filter TEXT or --iters N")?;
    match flag.as_str() {
      "--out" => out = Some(PathBuf::from(value)),
      "--filter" => filter = value,
      "--iters" => n = value.parse::<std::num::NonZeroUsize>()?.get(),
      _ => return Err(format!("unknown option {flag}").into()),
    }
  }
  let start = Instant::now();
  let commit = Command::new("git")
    .current_dir(env!("CARGO_MANIFEST_DIR"))
    .args(["--no-optional-locks", "rev-parse", "HEAD"])
    .output()?;
  if !commit.status.success() {
    return Err("cannot resolve baseline commit".into());
  }
  let sizes = json!({
    "CanvasCell":size_of::<CanvasCell>(),"ComposedCell":size_of::<ComposedCell>(),
    "TextStyle":size_of::<TextStyle>(),"CellSource":size_of::<tg_service_canvas::CellSource>(),
    "LuaDrawCommand":size_of::<tg_service_lua::LuaDrawCommand>(),"LuaGridRun":size_of::<tg_service_lua::LuaGridRun>(),
  });
  println!("type_sizes (bytes): {sizes}");
  println!(
    "{:<36} {:>11} {:>11} {:>12} {:>15}  checksum           additional medians (µs unless labeled)",
    "scenario", "median µs", "p95 µs", "allocs/iter", "bytes/iter"
  );
  let mut results = Vec::new();
  for (name, run) in SCENARIOS {
    if !name.contains(&filter) {
      continue;
    }
    let mut result = run(n);
    result["name"] = json!(name);
    summary(name, &result);
    results.push(result);
  }
  if results.is_empty() {
    return Err("filter matched no scenarios".into());
  }
  let elapsed = start.elapsed().as_secs_f64();
  println!(
    "{} scenarios, {n} samples each, {elapsed:.2} s",
    results.len()
  );
  if let Some(path) = out {
    let report = json!({
      "baseline_commit":String::from_utf8(commit.stdout)?.trim(),"type_sizes":sizes,
      "os":env::consts::OS,"arch":env::consts::ARCH,"debug_assertions":cfg!(debug_assertions),
      "elapsed_seconds":elapsed,"warmup_iters":WARMUP,"iters":n,
      "allocation_scope":"Successful Rust System alloc/alloc_zeroed/realloc requests, full requested size; excludes native Lua heap and frees",
      "widget_phases":"Top level: steady; scroll: one row per frame",
      "scenarios":results,
    });
    fs::write(path, serde_json::to_vec_pretty(&report)?)?;
  }
  Ok(())
}
