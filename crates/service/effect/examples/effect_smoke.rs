//! Exercise all effect stages on a real layer and measure repeated pipeline runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use tg_service_effect::{
  CanvasBuffer, CharMatrixPass, ChromaticEdgePass, CorruptionCommand, DiagonalNeonPass,
  DistanceWavePass, EffectPass, EffectPipeline, EffectService, ErrorCorruptionPass,
  NativeEffectPass, NativePattern, Rect, RowShiftPass, SelectionBox, SelectionRevealPass,
  ShaderCellFilter, ShaderPass, ShaderWorkBudget, TextColor, TextStyle,
};
use tg_service_layer::{LayerBand, LayerService, LayerSpec};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

// SAFETY: Each operation forwards the original pointer, layout, and size to the same allocator.
unsafe impl GlobalAlloc for CountingAllocator {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: The caller supplies the layout required by GlobalAlloc::alloc.
    unsafe { System.alloc(layout) }
  }

  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    // SAFETY: The pointer and layout came from an allocation forwarded to System.
    unsafe { System.dealloc(ptr, layout) }
  }

  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: The pointer, layout, and size satisfy the original caller's realloc contract.
    unsafe { System.realloc(ptr, layout, size) }
  }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const WIDTH: u16 = 80;
const HEIGHT: u16 = 10;
const RUNS: usize = 1000;

fn seed(buffer: &mut CanvasBuffer) {
  buffer.clear();
  for y in 0..HEIGHT {
    buffer.write_ascii_span(
      4 + y,
      y,
      b"  EFFECT   PIPELINE   EFFECT  ",
      TextStyle::default(),
    );
  }
}

fn checksum(buffer: &CanvasBuffer) -> u64 {
  buffer
    .cells_slice()
    .iter()
    .zip(buffer.written_slice())
    .fold(0xcbf29ce484222325_u64, |mut hash, (cell, &written)| {
      for byte in cell
        .text
        .as_str()
        .bytes()
        .chain([u8::from(written), u8::from(cell.style.bold)])
      {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
      }
      if let Some(TextColor::Rgb { r, g, b }) = cell.style.foreground {
        for channel in [r, g, b] {
          hash = (hash ^ u64::from(channel)).wrapping_mul(0x100000001b3);
        }
      }
      hash
    })
}

fn main() {
  let mut layers = LayerService::new();
  layers.resize_physical(100, 30);
  let group = layers.create_group(
    Rect {
      x: 15,
      y: 6,
      width: WIDTH,
      height: HEIGHT,
    },
    0,
  );
  let region = Rect {
    x: 0,
    y: 0,
    width: WIDTH,
    height: HEIGHT,
  };
  let layer = layers.create_layer(LayerSpec::new(group, LayerBand::Session, region));
  let mut effects = EffectService::new();
  let mut shader = ShaderPass::new(
    effects
      .compile_shader(
        "fg_r = clamp(fg_r + lx * u.gain, 0, 255); fg_g = 40 + v * 130; bold = ly == 0;",
      )
      .unwrap(),
  );
  shader.uniforms = shader.shader.bind_uniforms(&[("gain", 1.25)]);
  shader.filter = ShaderCellFilter::NonSpace;

  let shift = EffectPass::RowShift(RowShiftPass {
    row_offsets: vec![2, -1, 1, -3, 0, 3, -2, 1, -2, 1],
  });
  let rgb_edge = ChromaticEdgePass {
    run_overrides: vec![((Some(0), 0, 1), (110, 23, 91))],
    ..Default::default()
  };
  let wave = EffectPass::DistanceWave(DistanceWavePass {
    phase: 0.75,
    ..Default::default()
  });
  seed(&mut layers.layer_mut(layer).unwrap().buffer);
  effects
    .apply_pass_to_layer(&mut layers, layer, None, &shift)
    .unwrap();
  assert_eq!(layers.layer_cell(layer, 8, 0).unwrap().text.as_str(), "E");
  effects
    .apply_pass_to_layer(
      &mut layers,
      layer,
      None,
      &EffectPass::ChromaticEdge(rgb_edge.clone()),
    )
    .unwrap();
  let (r, g, b) = rgb_edge.palette.left;
  assert_eq!(
    layers.layer_cell(layer, 8, 0).unwrap().style.foreground,
    Some(TextColor::Rgb { r, g, b })
  );
  effects
    .apply_pass_to_layer(&mut layers, layer, None, &wave)
    .unwrap();
  assert_ne!(layers.layer_cell(layer, 8, 0).unwrap().text.as_str(), "E");
  effects
    .run_shader_on_layer(
      &mut layers,
      layer,
      None,
      &shader,
      &mut ShaderWorkBudget::default(),
    )
    .unwrap();
  assert!(layers.layer_cell(layer, 8, 0).unwrap().style.bold);

  let pipeline = EffectPipeline::new(vec![
    EffectPass::Native(NativeEffectPass {
      tint_bg: Some((3, 7, 16)),
      pattern: NativePattern::Checkerboard,
      ..Default::default()
    }),
    EffectPass::DiagonalNeon(DiagonalNeonPass {
      phase: 0.23,
      ..Default::default()
    }),
    EffectPass::CharMatrix(CharMatrixPass {
      seed: 42,
      frame: 17,
      cell_refresh_range: (12, 36),
      sweep_diagonal: 4,
      invert_mask: false,
      ..Default::default()
    }),
    shift,
    EffectPass::ChromaticEdge(rgb_edge),
    wave,
    EffectPass::SelectionReveal(SelectionRevealPass {
      boxes: vec![SelectionBox {
        x: 6,
        y: 1,
        width: 25,
        height: 8,
        opacity: 0.8,
      }],
      ..Default::default()
    }),
    EffectPass::ErrorCorruption(ErrorCorruptionPass {
      commands: vec![
        CorruptionCommand::CellGlyph {
          at: (4, 2),
          glyph: '!',
          dim: true,
        },
        CorruptionCommand::WindowBlock {
          origin: (6, 4),
          size: (3, 2),
          body_fg: (0, 102, 255),
          title_bg: (100, 100, 100),
          close_bg: (255, 68, 68),
        },
        CorruptionCommand::Cross {
          center: (3, 3),
          radius: 0,
          glyph: '+',
          background: (20, 21, 22),
          reverse: true,
        },
      ],
    }),
    EffectPass::Shader(shader),
  ]);

  seed(&mut layers.layer_mut(layer).unwrap().buffer);
  effects
    .apply_pipeline_to_layer(&mut layers, layer, Some(region), &pipeline)
    .unwrap();
  let output = &layers.layer(layer).unwrap().buffer;
  let expected = checksum(output);
  assert_eq!(output.get(4, 2).unwrap().text.as_str(), "!");
  assert!(output.get(4, 2).unwrap().style.dim);
  assert!(output.get(3, 3).unwrap().style.reverse);
  assert_eq!(output.get(8, 4).unwrap().text.as_str(), "▅");
  assert_eq!(output.get(8, 5).unwrap().style.background, None);

  let before = ALLOCATIONS.load(Ordering::Relaxed);
  let started = Instant::now();
  for _ in 0..RUNS {
    seed(&mut layers.layer_mut(layer).unwrap().buffer);
    effects
      .apply_pipeline_to_layer(&mut layers, layer, Some(region), &pipeline)
      .unwrap();
  }
  let elapsed = started.elapsed();
  let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
  assert_eq!(checksum(&layers.layer(layer).unwrap().buffer), expected);
  assert_eq!(
    allocations, 0,
    "the warmed pipeline and template should reuse their storage"
  );
  println!("effect smoke passed");
  println!(
    "{WIDTH}x{HEIGHT}, {RUNS} runs, {} passes, {:.3?}, {allocations} allocations/reallocations, checksum {expected:016x}",
    pipeline.passes.len(),
    elapsed
  );
}
