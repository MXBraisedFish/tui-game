//! Verify the title renderer through real animation, effect, and layer services.

#![allow(
  clippy::missing_const_for_thread_local,
  reason = "Clippy 1.93 reports the macro expansion even with a const initializer"
)]

use std::{
  alloc::{GlobalAlloc, Layout, System},
  cell::Cell,
};
use std::{hint::black_box, time::Instant};

use tg_service_layer::{LayerBand, LayerGroupId, LayerSpec};

use super::*;
use crate::host_engine::ui::home_logo as legacy;

const FRAME: Duration = Duration::from_nanos(16_666_667);
const ORIGIN: (u16, u16) = (3, 2);
const TEST_SEED: u64 = 43;

thread_local! {
  static ALLOCATED_BYTES: Cell<usize> = const { Cell::new(0) };
}

struct TestAllocator;

#[global_allocator]
static TEST_ALLOCATOR: TestAllocator = TestAllocator;

// SAFETY: Every allocation and deallocation is forwarded to the system allocator.
unsafe impl GlobalAlloc for TestAllocator {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    let _ = ALLOCATED_BYTES.try_with(|bytes| bytes.set(bytes.get().wrapping_add(layout.size())));
    // SAFETY: The caller provides the allocation layout required by the system allocator.
    unsafe { System.alloc(layout) }
  }

  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    // SAFETY: The caller provides the pointer and layout of the matching system allocation.
    unsafe { System.dealloc(ptr, layout) }
  }
}

fn measured<T>(op: impl FnOnce() -> T) -> (T, Duration, usize) {
  let before = ALLOCATED_BYTES.get();
  let start = Instant::now();
  let result = op();
  (
    result,
    start.elapsed(),
    ALLOCATED_BYTES.get().wrapping_sub(before),
  )
}

fn target() -> (LayerService, LayerId) {
  let mut layers = LayerService::new();
  layers.resize_physical(100, 15);
  let id = layers.create_layer(LayerSpec::new(
    LayerGroupId::DEFAULT_SESSION,
    LayerBand::Session,
    Rect {
      x: 0,
      y: 0,
      width: 100,
      height: 15,
    },
  ));
  (layers, id)
}

fn image(layers: &LayerService, layer: LayerId, size: Size) -> Vec<CanvasCell> {
  (0..size.height)
    .flat_map(|y| {
      (0..size.width).map(move |x| {
        layers
          .layer_cell(layer, ORIGIN.0 + x, ORIGIN.1 + y)
          .unwrap()
          .clone()
      })
    })
    .collect()
}

#[test]
fn each_mode_renders_its_expected_palette_and_animation() {
  let animation = AnimationService::new();
  let mut effect = EffectService::new();
  for mode in std::iter::once(DisplayLogoMode::Classic).chain(DYNAMIC_MODES) {
    let (mut layers, id) = target();
    let mut pool = AnimationObjects::new();
    let mut logo = HomeLogoRenderer::new(mode, TEST_SEED, &animation, &mut pool);
    let size = logo.template_size();
    assert_eq!(logo.mode(), mode);
    assert_eq!(logo.is_animated(), mode != DisplayLogoMode::Classic);
    assert_eq!(
      logo.render_y(2),
      if mode == DisplayLogoMode::Error { 1 } else { 2 }
    );
    logo.render(&mut layers, id, ORIGIN, &mut effect).unwrap();
    let first = image(&layers, id, size);
    let has = |glyph, color| {
      first
        .iter()
        .any(|cell| cell.text.as_str() == glyph && cell.style.foreground == Some(rgb(color)))
    };
    assert!(
      first.iter().any(|cell| cell.text.as_str() != " "),
      "{mode:?}"
    );
    match mode {
      DisplayLogoMode::Classic => {
        assert!(has("█", (255, 165, 0)));
        assert!(has("╗", (255, 255, 255)));
      }
      DisplayLogoMode::Neon => assert!(has("█", (255, 127, 127))),
      DisplayLogoMode::Wave => {
        assert!(first.iter().any(|cell| {
          matches!(cell.text.as_str(), "+" | "*" | "#" | "@")
            && matches!(cell.style.foreground, Some(TextColor::Rgb { r, b, .. }) if b > r)
        }));
      }
      DisplayLogoMode::Glitch => {
        for expected in [
          (161, 232, 229),
          (255, 255, 255),
          (255, 196, 196),
          (210, 204, 255),
        ] {
          assert!(has("█", expected));
        }
      }
      DisplayLogoMode::Select => assert!(has("▪", DOT)),
      DisplayLogoMode::Char => {
        assert!(first.iter().any(|cell| {
          cell.style.foreground == Some(rgb((81, 209, 107)))
            && cell
              .text
              .as_str()
              .chars()
              .all(|ch| ch.is_ascii_alphanumeric())
        }));
      }
      DisplayLogoMode::Error => assert_eq!(size.height, 7),
      DisplayLogoMode::Random | DisplayLogoMode::Order => unreachable!(),
    }
    let mut changed = false;
    let mut observed_change = false;
    let mut reverse = false;
    let mut window = false;
    let mut dim_noise = false;
    let mut select_corner = false;
    for _ in 0..250 {
      if logo.update(FRAME, &animation, &mut pool) {
        changed = true;
        logo.render(&mut layers, id, ORIGIN, &mut effect).unwrap();
        let next = image(&layers, id, size);
        observed_change |= next != first;
        if mode == DisplayLogoMode::Error {
          reverse |= next
            .iter()
            .any(|cell| cell.style.reverse && cell.style.background.is_some());
          window |= next.iter().any(|cell| {
            cell.text.as_str() == "▅" && cell.style.background == Some(rgb((255, 68, 68)))
          });
          dim_noise |= next.iter().any(|cell| {
            cell.style.dim && matches!(cell.text.as_str(), "░" | "▒" | "▓" | "╶" | "╴")
          });
        }
        if mode == DisplayLogoMode::Select {
          select_corner |= next.iter().any(|cell| {
            cell.text.as_str() == "╋" && cell.style.foreground == Some(rgb((255, 55, 55)))
          });
        }
      }
    }
    assert_eq!(changed, logo.is_animated(), "{mode:?}");
    assert_eq!(observed_change, logo.is_animated(), "{mode:?}");
    if mode == DisplayLogoMode::Error {
      assert!(reverse && window && dim_noise);
    }
    if mode == DisplayLogoMode::Select {
      assert!(select_corner);
    }
  }
}

#[test]
fn char_sweep_holds_the_inverted_mask_for_eighty_ticks_and_restarts() {
  let animation = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let mut logo = HomeLogoRenderer::new(DisplayLogoMode::Char, TEST_SEED, &animation, &mut pool);
  let diagonals = u64::from(logo.size.width + logo.size.height) - 1;
  let state = |logo: &HomeLogoRenderer| {
    let LogoEffect::Pass(EffectPass::CharMatrix(pass)) = &logo.effect else {
      unreachable!()
    };
    (pass.sweep_diagonal, pass.invert_mask)
  };
  logo.update(
    Duration::from_millis(60 * (diagonals - 1)),
    &animation,
    &mut pool,
  );
  assert_eq!(state(&logo), (diagonals as i32 - 1, true));
  logo.update(Duration::from_millis(60 * 81), &animation, &mut pool);
  assert_eq!(state(&logo), (diagonals as i32 - 1, true));
  logo.update(Duration::from_millis(60), &animation, &mut pool);
  assert_eq!(state(&logo), (0, false));
}

#[test]
fn dynamic_modes_update_and_render_six_hundred_frames() {
  let animation = AnimationService::new();
  let mut effect = EffectService::new();
  for mode in DYNAMIC_MODES {
    let (mut layers, id) = target();
    let mut pool = AnimationObjects::new();
    let mut logo = HomeLogoRenderer::new(mode, TEST_SEED, &animation, &mut pool);
    let (changed, elapsed, bytes) = measured(|| {
      let mut changed = 0;
      for _ in 0..600 {
        changed += usize::from(logo.update(FRAME, &animation, &mut pool));
        logo.render(&mut layers, id, ORIGIN, &mut effect).unwrap();
        black_box(&layers);
      }
      changed
    });
    let output = image(&layers, id, logo.template_size());
    assert!(
      output.iter().any(|cell| cell.text.as_str() != " "),
      "{mode:?}"
    );
    assert!(changed > 0);
    assert!(!elapsed.is_zero());
    println!(
      "{mode:?}: 600 frames in {elapsed:.3?}, {bytes} allocated bytes ({changed} updates marked dirty)"
    );
  }
}

#[test]
fn mode_selection_wraps_and_layer_rendering_clips() {
  let animation = AnimationService::new();
  let mut pool = AnimationObjects::new();
  assert_eq!(dynamic_mode_for_cursor(0), DisplayLogoMode::Neon);
  assert_eq!(dynamic_mode_for_cursor(5), DisplayLogoMode::Char);
  assert_eq!(dynamic_mode_for_cursor(6), DisplayLogoMode::Neon);
  let logo = HomeLogoRenderer::new(DisplayLogoMode::Neon, TEST_SEED, &animation, &mut pool);
  let (mut layers, id) = target();
  let mut effect = EffectService::new();
  let outside = CanvasCell::new("!");
  assert!(layers.set_cell(id, 98, 14, outside.clone()));
  logo.render(&mut layers, id, (99, 14), &mut effect).unwrap();
  assert_eq!(layers.layer_cell(id, 98, 14), Some(&outside));
  logo
    .render(&mut layers, id, (u16::MAX, u16::MAX), &mut effect)
    .unwrap();
}

fn checksum(cells: &[CanvasCell]) -> u64 {
  use std::hash::{DefaultHasher, Hash, Hasher};

  let mut hash = DefaultHasher::new();
  for cell in cells {
    cell.text.as_str().hash(&mut hash);
    let style = cell.style;
    for color in [style.foreground, style.background] {
      match color {
        Some(TextColor::Rgb { r, g, b }) => (r, g, b).hash(&mut hash),
        _ => 0_u8.hash(&mut hash),
      }
    }
    (style.bold, style.dim, style.reverse).hash(&mut hash);
  }
  hash.finish()
}

fn legacy_frame(
  logo: &legacy::HomeLogo,
  parser: &tg_service_rich_text::RichTextService,
  layers: &mut LayerService,
  id: LayerId,
  size: Size,
) {
  let rich = parser.parse(&logo.render_text(String::new), None);
  let mut x = 0;
  let mut y = 0;
  for segment in rich.segments {
    for ch in segment.text.chars() {
      if ch == '\n' {
        for column in x..size.width {
          layers.set_cell(id, ORIGIN.0 + column, ORIGIN.1 + y, CanvasCell::new(' '));
        }
        x = 0;
        y += 1;
      } else {
        layers.set_cell(
          id,
          ORIGIN.0 + x,
          ORIGIN.1 + y,
          CanvasCell::styled(ch, segment.style),
        );
        x += 1;
      }
    }
  }
  while y < size.height {
    while x < size.width {
      layers.set_cell(id, ORIGIN.0 + x, ORIGIN.1 + y, CanvasCell::new(' '));
      x += 1;
    }
    x = 0;
    y += 1;
  }
}

/// Compare both rendering paths using the same input and real layer buffers.
#[test]
fn compare_legacy_and_direct_title_output() {
  use crate::host_engine::services::RuntimeObjectPool;

  let animation = AnimationService::new();
  let random = RandomService::new();
  let parser = tg_service_rich_text::RichTextService::new();
  let mut effect = EffectService::new();
  for mode in [
    DisplayLogoMode::Error,
    DisplayLogoMode::Glitch,
    DisplayLogoMode::Select,
  ] {
    let mut old_pool = RuntimeObjectPool::new();
    let mut old = legacy::HomeLogo::new(mode, TEST_SEED, &animation, &random, &mut old_pool);
    let mut new_pool = AnimationObjects::new();
    let mut new = HomeLogoRenderer::new(mode, TEST_SEED, &animation, &mut new_pool);
    let (mut old_layers, old_id) = target();
    let (mut new_layers, new_id) = target();
    let size = new.template_size();
    let mut legacy_elapsed = Duration::ZERO;
    let mut direct_elapsed = Duration::ZERO;
    let mut legacy_bytes = 0;
    let mut direct_bytes = 0;
    for frame in 0..600 {
      let ((), elapsed, bytes) = measured(|| {
        old.update(FRAME, &animation, &random, &mut old_pool);
        legacy_frame(&old, &parser, &mut old_layers, old_id, size);
      });
      legacy_elapsed += elapsed;
      legacy_bytes += bytes;
      let ((), elapsed, bytes) = measured(|| {
        new.update(FRAME, &animation, &mut new_pool);
        new
          .render(&mut new_layers, new_id, ORIGIN, &mut effect)
          .unwrap();
      });
      direct_elapsed += elapsed;
      direct_bytes += bytes;
      let mut old_image = image(&old_layers, old_id, size);
      let mut new_image = image(&new_layers, new_id, size);
      for cell in old_image.iter_mut().chain(new_image.iter_mut()) {
        if cell.text.as_str() == " " && cell.style.background.is_none() && !cell.style.reverse {
          cell.style = TextStyle::default();
        }
      }
      let old_sum = checksum(&old_image);
      let new_sum = checksum(&new_image);
      if let Some(index) = old_image
        .iter()
        .zip(new_image.iter())
        .position(|(old, new)| old != new)
      {
        panic!(
          "{mode:?} frame {frame}, cell ({}, {}): legacy {:?}, direct {:?}, checksums {old_sum:x}/{new_sum:x}",
          index % usize::from(size.width),
          index / usize::from(size.width),
          old_image[index],
          new_image[index]
        );
      }
      assert_eq!(old_sum, new_sum);
    }
    println!(
      "{mode:?} cell-equivalent 600-frame comparison: legacy {legacy_elapsed:.3?}/{legacy_bytes} B, direct {direct_elapsed:.3?}/{direct_bytes} B"
    );
  }
}
