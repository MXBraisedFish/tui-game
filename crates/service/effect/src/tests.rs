//! Exercise the public effect entry points and spatial invariants.

use std::collections::HashMap;

use crate::native::rgb;
use crate::spatial::{UNREACHED, manhattan_transform};
use crate::*;

fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
  Rect {
    x,
    y,
    width,
    height,
  }
}

fn row(buffer: &mut CanvasBuffer, x: u16, y: u16, text: &[u8]) {
  buffer.write_ascii_span(x, y, text, TextStyle::default());
}

fn cell(buffer: &CanvasBuffer, x: u16, y: u16) -> &CanvasCell {
  buffer.get(x, y).unwrap()
}

fn fg(buffer: &CanvasBuffer, x: u16, y: u16) -> Option<TextColor> {
  cell(buffer, x, y).style.foreground
}

fn apply(buffer: &mut CanvasBuffer, rect: Option<Rect>, pass: EffectPass) {
  EffectService::new()
    .apply_pass_to_buffer(buffer, rect, &pass)
    .unwrap();
}

#[test]
fn native_patterns_filter_and_mark_only_changed_rows() {
  let red = (250, 30, 20);
  let cases = [
    (NativePattern::Uniform, [true, true, true]),
    (
      NativePattern::Radial {
        cx: 1.0,
        cy: 0.0,
        radius: 1.0,
      },
      [false, true, false],
    ),
    (
      NativePattern::LinearSweep {
        progress: 0.5,
        feather: 0.5,
      },
      [true, true, false],
    ),
    (NativePattern::Checkerboard, [true, false, true]),
  ];
  for (pattern, expected) in cases {
    let mut buffer = CanvasBuffer::new(5, 3);
    row(&mut buffer, 1, 1, b"AAA");
    buffer.clear_dirty_rows();
    apply(
      &mut buffer,
      Some(rect(1, 1, 3, 1)),
      EffectPass::Native(NativeEffectPass {
        pattern,
        tint_fg: Some(red),
        tint_bg: Some((20, 40, 60)),
        invert_rgb: true,
        inner_bold: Some(1.0),
        outer_dim: Some(0.0),
        ..Default::default()
      }),
    );
    for (index, changed) in expected.into_iter().enumerate() {
      let style = cell(&buffer, 1 + index as u16, 1).style;
      assert_eq!(
        style.foreground,
        changed.then_some(rgb((5, 225, 235))),
        "{pattern:?}"
      );
      assert_eq!(style.background, changed.then_some(rgb((20, 40, 60))));
      assert_eq!(style.bold, changed);
      assert_eq!(style.dim, !changed);
    }
    assert_eq!(buffer.dirty_row_mask(), &[0b010]);
  }

  for (filter, expected) in [
    (ShaderCellFilter::All, [true, true, true]),
    (ShaderCellFilter::Written, [true, true, false]),
    (ShaderCellFilter::NonSpace, [true, false, false]),
  ] {
    let mut buffer = CanvasBuffer::new(3, 1);
    row(&mut buffer, 0, 0, b"A ");
    apply(
      &mut buffer,
      None,
      EffectPass::Native(NativeEffectPass {
        filter,
        tint_fg: Some(red),
        ..Default::default()
      }),
    );
    for (x, colored) in expected.into_iter().enumerate() {
      assert_eq!(fg(&buffer, x as u16, 0), colored.then_some(rgb(red)));
    }
    assert!(buffer.any_written_row());
  }
}

#[test]
fn neon_ranks_glyphs_and_matrix_flips_the_local_mask() {
  let mut buffer = CanvasBuffer::new(3, 2);
  row(&mut buffer, 0, 0, b"A A");
  row(&mut buffer, 0, 1, b"AA ");
  apply(
    &mut buffer,
    None,
    EffectPass::DiagonalNeon(DiagonalNeonPass {
      diagonal: 1.0,
      period: 3.0,
      saturation: 1.0,
      ..Default::default()
    }),
  );
  assert_eq!(fg(&buffer, 0, 0), Some(rgb((255, 0, 0))));
  assert_eq!(fg(&buffer, 2, 0), fg(&buffer, 0, 1));
  assert_eq!(fg(&buffer, 1, 0), None);
  apply(
    &mut buffer,
    None,
    EffectPass::CharMatrix(CharMatrixPass {
      sweep_diagonal: 1,
      invert_mask: false,
      pool: vec!['X'],
      ..Default::default()
    }),
  );
  assert_eq!(cell(&buffer, 0, 0).text.as_str(), " ");
  assert_eq!(cell(&buffer, 1, 0).text.as_str(), "X");
  assert_eq!(cell(&buffer, 2, 0).text.as_str(), "X");
  assert_eq!(cell(&buffer, 1, 1).text.as_str(), "X");
  let invalid = EffectPass::CharMatrix(CharMatrixPass {
    pool: vec!['界'],
    invert_mask: false,
    ..Default::default()
  });
  apply(&mut buffer, None, invalid);
  assert_eq!(cell(&buffer, 1, 1).text.as_str(), " ");
}

#[test]
fn row_shift_moves_complete_wide_glyphs_and_preserves_region_edges() {
  let mut buffer = CanvasBuffer::new(11, 3);
  for x in [0, 3, 8] {
    buffer.set(x, 0, CanvasCell::new("界"));
    buffer.set(x + 1, 0, CanvasCell::continuation());
  }
  row(&mut buffer, 6, 0, b"A");
  row(&mut buffer, 0, 1, b"discard");
  row(&mut buffer, 0, 2, b"discard");
  apply(
    &mut buffer,
    Some(rect(1, 0, 8, u16::MAX)),
    EffectPass::RowShift(RowShiftPass {
      row_offsets: vec![2, i32::MIN, i32::MAX],
    }),
  );
  for (head, tail) in [(0, 1), (5, 6), (8, 9)] {
    assert_eq!(cell(&buffer, head, 0).text.as_str(), "界");
    assert!(cell(&buffer, tail, 0).is_continuation());
  }
  assert_eq!(cell(&buffer, 3, 0).text.as_str(), " ");
  assert_eq!(cell(&buffer, 7, 0).text.as_str(), " ");
  for y in 1..3 {
    assert_eq!(cell(&buffer, 0, y).text.as_str(), "d");
    assert_eq!(cell(&buffer, 1, y).text.as_str(), " ");
  }
  apply(
    &mut buffer,
    Some(rect(5, 0, 2, 1)),
    EffectPass::RowShift(RowShiftPass {
      row_offsets: vec![-1],
    }),
  );
  assert_eq!(cell(&buffer, 5, 0).text.as_str(), " ");
  assert!(!cell(&buffer, 6, 0).is_continuation());
}

#[test]
fn chromatic_edges_use_the_run_length_and_local_junction() {
  let pass = ChromaticEdgePass {
    junction_min_run: 5,
    ..Default::default()
  };
  let mut buffer = CanvasBuffer::new(7, 1);
  row(&mut buffer, 0, 0, b"AAAAA A");
  let colors = [
    Some(pass.palette.left),
    Some(pass.palette.core),
    Some(pass.palette.junction),
    Some(pass.palette.core),
    Some(pass.palette.right),
    None,
    Some(pass.palette.junction),
  ];
  apply(&mut buffer, None, EffectPass::ChromaticEdge(pass));
  for (x, color) in colors.into_iter().enumerate() {
    assert_eq!(fg(&buffer, x as u16, 0), color.map(rgb));
  }
}

#[test]
fn two_sweep_distances_match_brute_force_for_every_three_by_three_mask() {
  for mask in 0_u16..(1 << 9) {
    let mut distances =
      std::array::from_fn::<_, 9, _>(|i| if mask & (1 << i) != 0 { 0 } else { UNREACHED });
    manhattan_transform(3, 3, &mut distances);
    for (i, distance) in distances.into_iter().enumerate() {
      let expected = (0_usize..9)
        .filter(|j| mask & (1 << j) != 0)
        .map(|j| (i / 3).abs_diff(j / 3) + (i % 3).abs_diff(j % 3))
        .min()
        .map_or(UNREACHED, |d| d as u32);
      assert_eq!(distance, expected, "mask={mask}, cell={i}");
    }
  }
  let mut buffer = CanvasBuffer::new(4, 1);
  row(&mut buffer, 0, 0, b"A");
  let pass = DistanceWavePass {
    ramp: ['w'; 8],
    palette: [(20, 30, 40); 5],
    ..Default::default()
  };
  apply(&mut buffer, None, EffectPass::DistanceWave(pass));
  for x in 0..4 {
    assert_eq!(cell(&buffer, x, 0).text.as_str(), "w");
    assert_eq!(fg(&buffer, x, 0), Some(rgb((20, 30, 40))));
  }
}

#[test]
fn selection_draws_grid_and_clipped_boxes_in_paint_order() {
  let mut buffer = CanvasBuffer::new(7, 4);
  row(&mut buffer, 0, 1, b"A  A A");
  let pass = SelectionRevealPass {
    grid_spacing: 2,
    boxes: vec![
      SelectionBox {
        x: -1,
        y: 0,
        width: 6,
        height: 3,
        opacity: 0.25,
      },
      SelectionBox {
        x: -1,
        y: 0,
        width: 6,
        height: 3,
        opacity: 1.0,
      },
      SelectionBox {
        x: i32::MAX,
        y: i32::MIN,
        width: 0,
        height: 0,
        opacity: 1.0,
      },
    ],
    ..Default::default()
  };
  let (ghost, reveal, border) = (pass.ghost, pass.reveal, pass.border);
  apply(&mut buffer, None, EffectPass::SelectionReveal(pass));
  assert_eq!(cell(&buffer, 4, 0).text.as_str(), "┓");
  assert_eq!(cell(&buffer, 0, 0).text.as_str(), "╍");
  assert_eq!(fg(&buffer, 4, 0), Some(rgb(border)));
  assert_eq!(fg(&buffer, 0, 1), Some(rgb(reveal)));
  assert!(cell(&buffer, 3, 1).style.bold);
  assert_eq!(fg(&buffer, 5, 1), Some(rgb(ghost)));
  assert!(cell(&buffer, 5, 1).style.dim);
  assert_eq!(cell(&buffer, 6, 2).text.as_str(), "▪");
}

#[test]
fn corruption_combines_all_command_kinds_and_clips_signed_origins() {
  use CorruptionCommand::*;
  let mut buffer = CanvasBuffer::new(7, 4);
  row(&mut buffer, 0, 0, b"AAAA");
  let red = (255, 0, 0);
  let blue = (0, 0, 255);
  let commands = vec![
    RowFlicker {
      row: 0,
      reverse: true,
      dim: true,
    },
    SegmentTint {
      row: 0,
      start: -1,
      width: 3,
      color: red,
    },
    BlueBlock {
      origin: (-1, 1),
      size: (2, 2),
      background: blue,
      foreground: red,
    },
    Noise {
      at: (2, 1),
      glyph: '!',
      foreground: red,
    },
    Cross {
      center: (4, 2),
      radius: 1,
      glyph: '+',
      background: blue,
      reverse: false,
    },
    Fragment {
      at: (3, 0),
      glyph: '#',
      foreground: blue,
    },
    Cross {
      center: (i32::MIN, i32::MAX),
      radius: u16::MAX,
      glyph: '?',
      background: blue,
      reverse: false,
    },
  ];
  apply(
    &mut buffer,
    None,
    EffectPass::ErrorCorruption(ErrorCorruptionPass { commands }),
  );
  assert!(cell(&buffer, 0, 0).style.reverse && cell(&buffer, 0, 0).style.dim);
  assert_eq!(fg(&buffer, 0, 0), Some(rgb(red)));
  assert_eq!(fg(&buffer, 2, 0), None);
  assert_eq!(cell(&buffer, 0, 1).style.background, Some(rgb(blue)));
  assert_eq!(cell(&buffer, 0, 1).text.as_str(), "▒");
  assert_eq!(cell(&buffer, 2, 1).text.as_str(), "!");
  assert_eq!(cell(&buffer, 4, 2).text.as_str(), "+");
  assert_eq!(cell(&buffer, 4, 3).text.as_str(), "│");
  assert_eq!(cell(&buffer, 3, 2).text.as_str(), "─");
  assert_eq!(cell(&buffer, 3, 0).text.as_str(), "#");
}

#[test]
fn shader_uses_local_coordinates_and_exact_budget() {
  let mut service = EffectService::new();
  let shader = service
    .compile_shader(
      "fg_r = lx + rx + u * 50; fg_g = ly + ry + v * 40; fg_b = w + h + u.scale; \
     bold = written; bg_r = clamp(50, 40, 10); underline = 1 / 0;",
    )
    .unwrap();
  assert_eq!(shader.uniform_names(), ["scale"]);
  let mut pass = ShaderPass::new(shader);
  pass.uniforms = pass.shader.bind_uniforms(&[("scale", 15.0)]);
  assert_eq!(
    pass.uniforms,
    pass
      .shader
      .bind_uniform_map(&HashMap::from([("scale".into(), 15.0)]))
  );
  assert_eq!(
    pass.shader.bind_uniforms(&[("scale", f32::INFINITY)]),
    [0.0; MAX_SHADER_UNIFORMS]
  );
  let area = 6;
  let cost = area * pass.shader.instruction_count() as u64;
  let mut budget = ShaderWorkBudget::new(area, cost, 1);
  let mut buffer = CanvasBuffer::new(6, 5);
  row(&mut buffer, 5, 4, b"A");
  let target = Some(rect(3, 3, u16::MAX, u16::MAX));
  service
    .run_shader_on_buffer(&mut buffer, target, &pass, &mut budget)
    .unwrap();
  assert_eq!(budget, ShaderWorkBudget::new(0, 0, 0));
  assert_eq!(fg(&buffer, 3, 3), Some(rgb((0, 0, 20))));
  assert_eq!(fg(&buffer, 4, 3), Some(rgb((27, 0, 20))));
  assert_eq!(fg(&buffer, 5, 4), Some(rgb((54, 42, 20))));
  let style = cell(&buffer, 5, 4).style;
  assert_eq!(style.background, Some(rgb((40, 0, 0))));
  assert!(style.bold && !style.underline);
  assert!(!cell(&buffer, 3, 3).style.bold);
  assert_eq!(fg(&buffer, 2, 3), None);

  let mut too_small = ShaderWorkBudget::new(area, cost - 1, 1);
  let before = buffer.cells_slice().to_vec();
  assert_eq!(
    service.run_shader_on_buffer(&mut buffer, target, &pass, &mut too_small),
    Err(EffectError::BudgetExceeded)
  );
  assert_eq!(too_small, ShaderWorkBudget::new(area, cost - 1, 1));
  assert_eq!(buffer.cells_slice(), &before);
  let mut one = ShaderWorkBudget::default();
  service
    .run_shader_on_buffer(&mut buffer, Some(rect(0, 0, 1, 1)), &pass, &mut one)
    .unwrap();
  assert_eq!(fg(&buffer, 0, 0), Some(rgb((0, 0, 17))));
}

#[test]
fn shader_evaluates_math_and_preserves_unselected_cells() {
  let mut buffer = CanvasBuffer::new(4, 1);
  row(&mut buffer, 0, 0, b"A A");
  let shader = CompiledCellShader::compile(
    "delta = sqrt(81) + abs(-2) + floor(3.75) + sin(0) + cos(0); \
     gain = clamp01(lx / 2); fg_r = delta + lerp(10, 50, gain); \
     fg_g = min(20, 2 * lx) + max(3, 1); fg_b = smoothstep(0, 1, gain) * 100; \
     bg_b = hash2d(0, 0); bold = select(lx >= 2, 1, 0); dim = 0; \
     italic = lx < 2; underline = lx != 1; reverse = lx == 2; strike = lx > 1; \
     blink = lx <= 0; hidden = false;",
  )
  .unwrap();
  let mut pass = ShaderPass::new(shader);
  pass.filter = ShaderCellFilter::NonSpace;
  apply(&mut buffer, None, EffectPass::Shader(pass));
  assert_eq!(fg(&buffer, 0, 0), Some(rgb((25, 3, 0))));
  assert_eq!(fg(&buffer, 1, 0), None);
  assert_eq!(fg(&buffer, 2, 0), Some(rgb((65, 7, 100))));
  assert_eq!(fg(&buffer, 3, 0), None);
  let first = cell(&buffer, 0, 0).style;
  let last = cell(&buffer, 2, 0).style;
  assert!(first.italic && first.underline && first.blink && !first.bold);
  assert!(last.bold && last.underline && last.reverse && last.strike);
  assert!(!last.italic && !last.blink && !last.hidden && !last.dim);
  assert_eq!(last.background, Some(rgb((0, 0, 0))));
}

#[test]
fn compiler_rejects_unsupported_input_and_excess_work() {
  for source in [
    "for i in 0",
    "fg_r = x;",
    "fg_r = relative_x;",
    "x = 2;",
    "lx = 1;",
    "ry = 5;",
    "u = 0;",
    "fg_r = bogus(1);",
    "fg_r = (1;",
    "fg_r = u.;",
  ] {
    assert!(CompiledCellShader::compile(source).is_err(), "{source}");
  }
  let many_uniforms: String = (0..=MAX_SHADER_UNIFORMS)
    .map(|i| format!("fg_r = u.stimulus{i};"))
    .collect();
  let many_locals: String = (0..48).map(|i| format!("local{i} = 0;")).collect();
  for source in [
    "a".repeat(16_385),
    format!("fg_r = {}1{};", "(".repeat(129), ")".repeat(129)),
    "fg_r = 1;".repeat(257),
    many_uniforms,
    many_locals,
  ] {
    assert!(CompiledCellShader::compile(&source).is_err());
  }
}

#[test]
fn invalid_pipeline_is_atomic_and_disjoint_region_is_a_noop() {
  let mut buffer = CanvasBuffer::new(3, 2);
  let native = EffectPass::Native(NativeEffectPass {
    tint_fg: Some((1, 2, 3)),
    ..Default::default()
  });
  let area = SelectionBox {
    x: 0,
    y: 0,
    width: 1,
    height: 1,
    opacity: 1.0,
  };
  let pipeline = EffectPipeline::new(vec![
    native.clone(),
    EffectPass::SelectionReveal(SelectionRevealPass {
      boxes: vec![area; MAX_SPATIAL_COMMANDS + 1],
      ..Default::default()
    }),
  ]);
  let mut service = EffectService::new();
  buffer.clear_dirty_rows();
  assert_eq!(
    service.apply_pipeline_to_buffer(&mut buffer, None, &pipeline),
    Err(EffectError::TooManySpatialCommands)
  );
  assert_eq!(buffer.dirty_row_mask(), &[0]);
  apply(
    &mut buffer,
    Some(rect(u16::MAX, u16::MAX, u16::MAX, u16::MAX)),
    native.clone(),
  );
  assert!(!buffer.any_written_row());
  let id = LayerId(u64::MAX);
  assert_eq!(
    service.apply_pass_to_layer(&mut LayerService::new(), id, None, &native),
    Err(EffectError::UnknownLayer(id))
  );
}

#[test]
fn glyph_replacement_passes_do_not_split_wide_glyphs() {
  let mut buffer = CanvasBuffer::new(4, 2);
  for y in 0..2 {
    buffer.set(1, y, CanvasCell::new("界"));
    buffer.set(2, y, CanvasCell::continuation());
  }
  let pipeline = EffectPipeline::new(vec![
    EffectPass::CharMatrix(CharMatrixPass::default()),
    EffectPass::DistanceWave(DistanceWavePass::default()),
    EffectPass::SelectionReveal(SelectionRevealPass::default()),
    EffectPass::ErrorCorruption(ErrorCorruptionPass {
      commands: vec![CorruptionCommand::BlueBlock {
        origin: (0, 0),
        size: (1, 2),
        background: (0, 0, 1),
        foreground: (1, 1, 1),
      }],
    }),
    EffectPass::Shader(ShaderPass::new(
      CompiledCellShader::compile("bold = 1;").unwrap(),
    )),
  ]);
  let mut service = EffectService::new();
  for target in [Some(rect(1, 0, 1, 1)), Some(rect(2, 0, 1, 1)), None] {
    service
      .apply_pipeline_to_buffer(&mut buffer, target, &pipeline)
      .unwrap();
    for y in 0..2 {
      assert_eq!(cell(&buffer, 1, y).text.as_str(), "界");
      assert_eq!(cell(&buffer, 2, y), &CanvasCell::continuation());
    }
  }
}

#[test]
fn moving_a_region_produces_identical_cells_for_every_pass() {
  let mut canvas = CanvasBuffer::new(27, 14);
  let regions = [rect(0, 0, 10, 5), rect(15, 6, 10, 5)];
  for area in regions {
    row(&mut canvas, area.x + 1, area.y + 1, b"AB AAA");
    row(&mut canvas, area.x + 3, area.y + 3, b"AB");
  }
  canvas.set(14, 6, CanvasCell::new("!"));
  let passes = [
    EffectPass::Native(NativeEffectPass {
      pattern: NativePattern::Checkerboard,
      tint_fg: Some((10, 40, 50)),
      ..Default::default()
    }),
    EffectPass::DiagonalNeon(DiagonalNeonPass::default()),
    EffectPass::CharMatrix(CharMatrixPass {
      seed: 42,
      frame: 8,
      sweep_diagonal: 3,
      ..Default::default()
    }),
    EffectPass::RowShift(RowShiftPass {
      row_offsets: vec![1, -1, 0, 3, -1],
    }),
    EffectPass::ChromaticEdge(ChromaticEdgePass::default()),
    EffectPass::DistanceWave(DistanceWavePass::default()),
    EffectPass::SelectionReveal(SelectionRevealPass {
      boxes: vec![SelectionBox {
        x: 1,
        y: 1,
        width: 7,
        height: 4,
        opacity: 0.8,
      }],
      ..Default::default()
    }),
    EffectPass::ErrorCorruption(ErrorCorruptionPass {
      commands: vec![CorruptionCommand::Noise {
        at: (3, 4),
        glyph: 'n',
        foreground: (3, 5, 7),
      }],
    }),
    EffectPass::Shader(ShaderPass::new(
      CompiledCellShader::compile("fg_r = lx + u; fg_g = ly + v;").unwrap(),
    )),
  ];
  let mut service = EffectService::new();
  for pass in passes {
    for area in regions {
      service
        .apply_pass_to_buffer(&mut canvas, Some(area), &pass)
        .unwrap();
    }
    for y in 0..5 {
      for x in 0..10 {
        assert_eq!(
          cell(&canvas, x, y),
          cell(&canvas, x + 15, y + 6),
          "{pass:?} at ({x}, {y})"
        );
        assert_eq!(
          canvas.written_slice()[usize::from(y * 27 + x)],
          canvas.written_slice()[usize::from((y + 6) * 27 + 15 + x)]
        );
      }
    }
    assert_eq!(cell(&canvas, 14, 6).text.as_str(), "!");
  }
}

#[test]
fn corruption_window_and_cell_attributes_stack_in_paint_order() {
  let mut buffer = CanvasBuffer::new(4, 2);
  row(&mut buffer, 0, 0, b"ABCD");
  row(&mut buffer, 0, 1, b"EFGH");
  apply(
    &mut buffer,
    None,
    EffectPass::ErrorCorruption(ErrorCorruptionPass {
      commands: vec![
        CorruptionCommand::WindowBlock {
          origin: (0, 0),
          size: (3, 2),
          body_fg: (0, 102, 255),
          title_bg: (100, 100, 100),
          close_bg: (255, 68, 68),
        },
        CorruptionCommand::CellGlyph {
          at: (1, 1),
          glyph: '░',
          dim: true,
        },
        CorruptionCommand::Cross {
          center: (1, 1),
          radius: 0,
          glyph: '+',
          background: (8, 9, 10),
          reverse: true,
        },
      ],
    }),
  );
  assert_eq!(cell(&buffer, 0, 0).text.as_str(), "▅");
  assert_eq!(
    cell(&buffer, 0, 0).style.background,
    Some(rgb((100, 100, 100)))
  );
  assert_eq!(
    cell(&buffer, 2, 0).style.background,
    Some(rgb((255, 68, 68)))
  );
  assert_eq!(cell(&buffer, 0, 1).text.as_str(), "█");
  assert_eq!(cell(&buffer, 0, 1).style.background, None);
  let center = cell(&buffer, 1, 1);
  assert_eq!(center.text.as_str(), "+");
  assert_eq!(center.style.foreground, Some(rgb((0, 102, 255))));
  assert_eq!(center.style.background, Some(rgb((8, 9, 10))));
  assert!(center.style.reverse && center.style.dim);
  assert_eq!(cell(&buffer, 3, 1).text.as_str(), "H");
}

#[test]
fn chromatic_overrides_obey_local_row_length_paint_order_and_limit() {
  let mut buffer = CanvasBuffer::new(6, 2);
  row(&mut buffer, 0, 0, b"AAAAAA");
  row(&mut buffer, 0, 1, b"AAA AA");
  let mut pass = ChromaticEdgePass {
    run_overrides: vec![
      ((None, 0, 1), (20, 21, 22)),
      ((Some(1), 3, 1), (30, 31, 32)),
    ],
    ..Default::default()
  };
  pass
    .run_overrides
    .resize(MAX_SPATIAL_COMMANDS, ((Some(0), 1, 0), (0, 0, 0)));
  pass.run_overrides.push(((None, 0, 1), (255, 0, 0)));
  apply(&mut buffer, None, EffectPass::ChromaticEdge(pass));
  assert_eq!(fg(&buffer, 1, 0), Some(rgb((20, 21, 22))));
  assert_eq!(fg(&buffer, 1, 1), Some(rgb((30, 31, 32))));
  assert_eq!(fg(&buffer, 5, 1), Some(rgb((20, 21, 22))));
}

#[test]
fn selection_threshold_reveals_only_the_interior_and_clears_template_dots() {
  let mut buffer = CanvasBuffer::new(5, 3);
  let mut pass = SelectionRevealPass {
    template_grid: true,
    grid_color: (110, 110, 125),
    top_left_corner: Some(('╋', (255, 55, 55))),
    bottom_right_corner: Some(('╋', (70, 185, 255))),
    reveal_opacity_threshold: Some(0.3),
    boxes: vec![SelectionBox {
      x: 0,
      y: 0,
      width: 4,
      height: 3,
      opacity: 0.2,
    }],
    ..Default::default()
  };
  let seed = |buffer: &mut CanvasBuffer| {
    row(buffer, 0, 1, b"AAA  ");
    let dot = CanvasCell::styled(
      '▪',
      TextStyle {
        foreground: Some(rgb((110, 110, 125))),
        ..Default::default()
      },
    );
    buffer.set(2, 1, dot.clone());
    buffer.set(4, 1, dot);
  };
  seed(&mut buffer);
  apply(&mut buffer, None, EffectPass::SelectionReveal(pass.clone()));
  assert_eq!(cell(&buffer, 0, 0).text.as_str(), "╋");
  assert_eq!(fg(&buffer, 0, 0), Some(rgb((255, 55, 55))));
  assert_eq!(fg(&buffer, 3, 2), Some(rgb((70, 185, 255))));
  assert_eq!(fg(&buffer, 1, 1), Some(rgb(pass.ghost)));
  assert_eq!(cell(&buffer, 2, 1).text.as_str(), "▪");

  seed(&mut buffer);
  pass.boxes[0].opacity = 0.3;
  let reveal = pass.reveal;
  apply(&mut buffer, None, EffectPass::SelectionReveal(pass));
  assert_eq!(cell(&buffer, 0, 1).text.as_str(), "┇");
  assert_eq!(fg(&buffer, 1, 1), Some(rgb(reveal)));
  assert!(cell(&buffer, 1, 1).style.bold);
  assert_eq!(cell(&buffer, 2, 1).text.as_str(), " ");
  assert_eq!(cell(&buffer, 4, 1).text.as_str(), "▪");
}

#[test]
fn matrix_characters_refresh_on_independent_cell_schedules() {
  let mut effects = EffectService::new();
  let mut buffer = CanvasBuffer::new(64, 1);
  let mut pass = CharMatrixPass {
    seed: 31,
    invert_mask: false,
    cell_refresh_range: (12, 36),
    ..Default::default()
  };
  let mut previous = String::new();
  let mut changed_frames = 0;
  for frame in 0..72 {
    row(&mut buffer, 0, 0, &[b'X'; 64]);
    pass.frame = frame;
    effects
      .apply_pass_to_buffer(&mut buffer, None, &EffectPass::CharMatrix(pass.clone()))
      .unwrap();
    let current: String = buffer
      .cells_slice()
      .iter()
      .map(|cell| cell.text.as_str().chars().next().unwrap())
      .collect();
    if frame > 0 {
      let changes = previous
        .bytes()
        .zip(current.bytes())
        .filter(|(a, b)| a != b)
        .count();
      assert!(changes < 16, "frame {frame}: {changes} changes");
      changed_frames += usize::from(changes != 0);
    }
    previous = current;
  }
  assert!(changed_frames > 20);
}
