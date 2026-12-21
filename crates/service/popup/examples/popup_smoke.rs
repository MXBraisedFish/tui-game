//! Independent popup smoke entry exercising unified enqueue, multi-line wrapping,
//! rich text, source scoping, deduplication, and non-overlapping viewport layout.

use std::time::Duration;

use tg_core_style::{TerminalColor, TextColor};
use tg_service_popup::{
  PopupAnchor, PopupDismissEvent, PopupEnqueueResult, PopupMargin, PopupPadding, PopupPriority,
  PopupRequest, PopupService, PopupSpec, RichTextParams, Size, TextAlign,
};

fn main() {
  let mut popups = PopupService::new();

  // 1. Unified top-centered toast path.
  assert!(
    popups
      .enqueue(PopupSpec::from(PopupRequest {
        text: "saved".to_string(),
        color: TextColor::Terminal(TerminalColor::Green),
        duration: Duration::from_secs(2),
        dismiss_on: vec![PopupDismissEvent::UiInput],
        replaceable: true,
        persistent: false,
      }))
      .id()
      .is_some()
  );
  let legacy_view = popups.view().expect("legacy popup is visible");
  assert!(
    !popups.dismiss(PopupDismissEvent::UiInput),
    "too early to dismiss"
  );
  popups.update(Duration::from_secs(1));
  assert!(popups.dismiss(PopupDismissEvent::UiInput));
  assert!(popups.view().is_none());

  // 2. Unified rich text, CJK/Emoji wrapping, source scoping, dedup, and non-overlapping layout.
  let mut params = RichTextParams::default();
  params
    .key_actions
    .insert("copy_mode.exit".to_string(), vec![vec!["esc".to_string()]]);

  let home_id = popups
    .enqueue(
      PopupSpec::plain(
        "发现上次未完成的游戏存档，可继续游玩",
        TextColor::Rgb {
          r: 255,
          g: 130,
          b: 85,
        },
      )
      .with_source("home")
      .with_dedup_key("home.continue")
      .with_line_align(TextAlign::Center)
      .with_lifetime(Duration::from_secs(5), false),
    )
    .id()
    .expect("home continue notice shown");

  popups.suspend_source("home");
  let progress_id = popups
    .enqueue(
      PopupSpec::plain("正在复制...", TextColor::Terminal(TerminalColor::Cyan))
        .with_source("copy_mode")
        .with_dedup_key("copy_mode.status")
        .with_policy(PopupPriority::High, false)
        .with_lifetime(Duration::from_secs(2), false),
    )
    .id()
    .expect("progress popup shown");
  assert_eq!(
    popups.enqueue(
      PopupSpec::plain(
        "已复制选区 🎉\n内容已写入剪贴板，可在其他窗口粘贴",
        TextColor::Terminal(TerminalColor::Yellow),
      )
      .with_source("copy_mode")
      .with_dedup_key("copy_mode.status")
      .with_policy(PopupPriority::High, false)
      .with_line_align(TextAlign::Center)
      .with_lifetime(Duration::from_secs(2), false),
    ),
    PopupEnqueueResult::Updated(progress_id)
  );
  popups.enqueue(
    PopupSpec::rich(
      "按 <b>{key:copy_mode.exit}</b> 退出复制模式",
      Some(params),
      TextColor::Terminal(TerminalColor::White),
    )
    .with_anchor(PopupAnchor::TopLeft)
    .with_box(
      false,
      PopupPadding {
        horizontal: 1,
        vertical: 1,
      },
      PopupMargin {
        horizontal: 0,
        vertical: 0,
      },
    )
    .with_source("copy_mode")
    .with_lifetime(Duration::ZERO, true),
  );

  let wide = popups.layout(Size {
    width: 48,
    height: 16,
  });
  assert_eq!(wide.items.len(), 2);
  let a = wide.items[0].frame_rect;
  let b = wide.items[1].frame_rect;
  let overlaps =
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
  assert!(!overlaps, "visible popups must never overlap");

  // Resize narrower and verify relayout stays inside viewport.
  let narrow = popups.layout(Size {
    width: 24,
    height: 16,
  });
  for item in &narrow.items {
    assert!(item.frame_rect.x + item.frame_rect.width <= 24);
    assert!(item.frame_rect.y + item.frame_rect.height <= 16);
  }

  // Clear copy mode and resume home notice (displayed once with intact timer).
  assert_eq!(popups.clear_source("copy_mode"), 2);
  popups.resume_source("home");
  let resumed = popups.layout(Size {
    width: 48,
    height: 16,
  });
  assert_eq!(resumed.items.len(), 1);
  assert_eq!(resumed.items[0].id, home_id);
  popups.update_with_viewport(
    Duration::from_secs(5),
    Size {
      width: 48,
      height: 16,
    },
  );
  assert!(
    popups
      .layout(Size {
        width: 48,
        height: 16,
      })
      .items
      .is_empty()
  );

  println!(
    "popup ok: legacy='{}', wide_items={}, narrow_items={}",
    legacy_view.text,
    wide.items.len(),
    narrow.items.len()
  );
}
