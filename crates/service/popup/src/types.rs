//! Public request, lifecycle, and layout types for [`crate::PopupService`].

use std::time::Duration;

pub use tg_core_geometry::{Rect, Size};
pub use tg_core_style::{TerminalColor, TextColor, TextStyle};
pub use tg_service_rich_text::{RichTextParams, TextMode};
pub use tg_service_text_layout::{
  DrawTextParams, LayoutLine, StyledGrapheme, TextAlign, TextDirection, TextWrapMode,
};

/// Default minimum visible duration before a conditional dismiss event can close a popup.
pub const CONDITIONAL_DISMISS_DELAY: Duration = Duration::from_millis(500);

/// Default maximum queued popups retained per anchor before bounded coalescing applies.
pub const DEFAULT_QUEUE_CAPACITY_PER_ANCHOR: usize = 8;

/// Unique monotonic identifier assigned to an accepted popup entry.
///
/// # Fields
///
/// * `0` - The monotonic sequence number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PopupId(
  /// The monotonic sequence number.
  pub u64,
);

/// An input event that can dismiss a popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PopupDismissEvent {
  /// A UI input notification delivered to the owning consumer.
  UiInput,
  /// A mouse click inside the popup frame.
  ClickSelf,
  /// A mouse click outside the popup frame.
  ClickOutside,
  /// A mouse movement.
  MouseMove,
  /// A keyboard key press.
  KeyPress,
}

/// Semantic preset for a popup border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopupTone {
  /// A standard popup with a white border.
  #[default]
  Default,
  /// An informational or success popup with a green border.
  Info,
  /// A warning popup with a yellow border.
  Warning,
  /// An error popup with a red border.
  Error,
}

impl PopupTone {
  /// Return the terminal border color for this preset.
  pub const fn border_color(self) -> TextColor {
    TextColor::Terminal(match self {
      Self::Default => TerminalColor::White,
      Self::Info => TerminalColor::Green,
      Self::Warning => TerminalColor::Yellow,
      Self::Error => TerminalColor::Red,
    })
  }
}

/// Screen anchor where a popup frame is positioned within the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PopupAnchor {
  /// Horizontally centered near the top edge (default for toasts and warnings).
  #[default]
  TopCenter,
  /// Anchored near the top-left corner (suitable for non-blocking guides).
  TopLeft,
  /// Anchored near the top-right corner.
  TopRight,
  /// Horizontally centered near the bottom edge.
  BottomCenter,
  /// Anchored near the bottom-left corner.
  BottomLeft,
  /// Anchored near the bottom-right corner.
  BottomRight,
}

impl PopupAnchor {
  /// Return the ordered list of all anchors in tie-breaking precedence order.
  pub const ALL: [Self; 6] = [
    Self::TopCenter,
    Self::TopLeft,
    Self::TopRight,
    Self::BottomCenter,
    Self::BottomLeft,
    Self::BottomRight,
  ];

  /// Report whether this anchor belongs to the top edge of the viewport.
  pub const fn is_top(self) -> bool {
    matches!(self, Self::TopCenter | Self::TopLeft | Self::TopRight)
  }

  /// Return the deterministic index of this anchor in [`Self::ALL`].
  pub(crate) const fn order_index(self) -> usize {
    match self {
      Self::TopCenter => 0,
      Self::TopLeft => 1,
      Self::TopRight => 2,
      Self::BottomCenter => 3,
      Self::BottomLeft => 4,
      Self::BottomRight => 5,
    }
  }
}

/// Relative urgency controlling queue ordering, replacement, and overlap precedence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PopupPriority {
  /// Low-priority status chatter eligible for bounded coalescing when queued.
  Low,
  /// Standard user feedback toast.
  #[default]
  Normal,
  /// Important warning or actionable notice.
  High,
  /// Critical error message that preserves precedence and visible error characters.
  Critical,
}

/// Inner padding inside a popup frame, measured in terminal cells.
///
/// # Fields
///
/// * `horizontal` - Columns inserted on both the left and right sides of the text block.
/// * `vertical` - Rows inserted above and below the text block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupPadding {
  /// Columns inserted on both the left and right sides of the text block.
  pub horizontal: u16,
  /// Rows inserted above and below the text block.
  pub vertical: u16,
}

impl Default for PopupPadding {
  fn default() -> Self {
    Self {
      horizontal: 1,
      vertical: 0,
    }
  }
}

/// Outer margin separating a popup frame from the viewport edges, measured in terminal cells.
///
/// # Fields
///
/// * `horizontal` - Columns kept clear along horizontal viewport edges.
/// * `vertical` - Rows kept clear along vertical viewport edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupMargin {
  /// Columns kept clear along horizontal viewport edges.
  pub horizontal: u16,
  /// Rows kept clear along vertical viewport edges.
  pub vertical: u16,
}

impl Default for PopupMargin {
  fn default() -> Self {
    Self {
      horizontal: 1,
      vertical: 1,
    }
  }
}

/// Legacy popup request structure preserved for backward-compatible host callers.
///
/// # Fields
///
/// * `text` - The text to process or display.
/// * `color` - The color assigned to the target property.
/// * `duration` - The duration represented as a duration.
/// * `dismiss_on` - The ordered dismiss on retained by this owner.
/// * `replaceable` - The replaceable.
/// * `persistent` - The persistent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupRequest {
  /// The text to process or display.
  pub text: String,
  /// The color assigned to the target property.
  pub color: TextColor,
  /// The duration represented as a duration.
  pub duration: Duration,
  /// The ordered dismiss on retained by this owner.
  pub dismiss_on: Vec<PopupDismissEvent>,
  /// The replaceable.
  pub replaceable: bool,
  /// The persistent.
  pub persistent: bool,
}

/// Legacy popup view structure preserved for backward-compatible host callers.
///
/// # Fields
///
/// * `text` - The text to process or display.
/// * `color` - The color assigned to the target property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupView {
  /// The text to process or display.
  pub text: String,
  /// The color assigned to the target property.
  pub color: TextColor,
}

/// Unified popup request supporting explicit plain/rich text, wrapping, alignment, bounds,
/// priority, queuing, deduplication, and scene-scoped source management.
///
/// # Fields
///
/// * `text` - The popup message text.
/// * `text_mode` - Explicit plain, rich, or auto text parsing mode.
/// * `text_direction` - Optional writing direction overriding the caller's default.
/// * `rich_text_params` - Optional substitution parameters for rich text.
/// * `wrap_mode` - Line-wrapping policy applied by `tg-service-text-layout`.
/// * `non_truncate_word_wrap` - Whether automatic wrapping preserves whole words when possible.
/// * `max_width` - Optional maximum content width in terminal columns before viewport clamping.
/// * `max_height` - Optional maximum content height in terminal rows before viewport clamping.
/// * `overflow_marker` - Optional suffix inserted when content is clipped by height or width.
/// * `paginated` - Whether overflowing lines are segmented into pages instead of truncated.
/// * `anchor` - Viewport anchor where the popup frame is placed.
/// * `line_align` - Horizontal alignment of each line inside the content block.
/// * `bordered` - Whether a 1-cell border surrounds the padded content area.
/// * `padding` - Inner padding between the border/frame edge and the text block.
/// * `margin` - Outer margin between the frame and the viewport edges.
/// * `color` - Default foreground color for text.
/// * `background` - Optional background fill color for the popup box.
/// * `border_color` - Optional border color; defaults to `color` when `None` and bordered.
/// * `duration` - Visible lifetime before automatic expiry (ignored when `persistent` is `true`).
/// * `persistent` - Whether the popup stays visible until explicitly dismissed or cleared.
/// * `replaceable` - Compatibility replacement gate.
/// * `preempt_current` - Whether to request immediate replacement at the same anchor.
/// * `allow_preempted` - Whether another popup may replace this one at the same anchor.
/// * `click_passthrough` - Whether clicks inside the frame may reach underlying UI.
/// * `dismiss_on` - Dismiss events permitted to close this popup once `dismiss_delay` elapses.
/// * `dismiss_delay` - Minimum visible duration before `dismiss_on` events take effect.
/// * `priority` - Scheduling and overlap precedence.
/// * `source` - Optional scene/subsystem tag used to suspend, resume, or clear stale popups.
/// * `dedup_key` - Optional deduplication key for in-place progress or notice updates.
#[derive(Clone, Debug)]
pub struct PopupSpec {
  /// The popup message text.
  pub text: String,
  /// Explicit plain, rich, or auto text parsing mode.
  pub text_mode: TextMode,
  /// Override the layout direction, or inherit it from the caller when absent.
  pub text_direction: Option<TextDirection>,
  /// Optional substitution parameters for rich text.
  pub rich_text_params: Option<RichTextParams>,
  /// Line-wrapping policy applied by `tg-service-text-layout`.
  pub wrap_mode: TextWrapMode,
  /// Whether automatic wrapping preserves whole words when possible.
  pub non_truncate_word_wrap: bool,
  /// Optional maximum content width in terminal columns before viewport clamping.
  pub max_width: Option<u16>,
  /// Optional maximum content height in terminal rows before viewport clamping.
  pub max_height: Option<u16>,
  /// Optional suffix inserted when content is clipped by height or width.
  pub overflow_marker: Option<String>,
  /// Whether overflowing lines are segmented into pages instead of truncated.
  pub paginated: bool,
  /// Viewport anchor where the popup frame is placed.
  pub anchor: PopupAnchor,
  /// Horizontal alignment of each line inside the content block.
  pub line_align: TextAlign,
  /// Whether a 1-cell border surrounds the padded content area.
  pub bordered: bool,
  /// Inner padding between the border/frame edge and the text block.
  pub padding: PopupPadding,
  /// Outer margin between the frame and the viewport edges.
  pub margin: PopupMargin,
  /// Default foreground color for text.
  pub color: TextColor,
  /// Optional background fill color for the popup box.
  pub background: Option<TextColor>,
  /// Optional border color; defaults to `color` when `None` and bordered.
  pub border_color: Option<TextColor>,
  /// Visible lifetime before automatic expiry (ignored when `persistent` is `true`).
  pub duration: Duration,
  /// Whether the popup stays visible until explicitly dismissed or cleared.
  pub persistent: bool,
  /// Compatibility replacement gate. A false value blocks replacement.
  pub replaceable: bool,
  /// Request replacement of an active popup that allows preemption.
  pub preempt_current: bool,
  /// Allow another popup at the same anchor to replace this popup.
  pub allow_preempted: bool,
  /// Allow clicks inside the frame to reach underlying UI.
  pub click_passthrough: bool,
  /// Dismiss events permitted to close this popup once `dismiss_delay` elapses.
  pub dismiss_on: Vec<PopupDismissEvent>,
  /// Minimum visible duration before `dismiss_on` events take effect.
  pub dismiss_delay: Duration,
  /// Scheduling and overlap precedence.
  pub priority: PopupPriority,
  /// Optional scene/subsystem tag used to suspend, resume, or clear stale popups.
  pub source: Option<String>,
  /// Optional deduplication key for in-place progress or notice updates.
  pub dedup_key: Option<String>,
  pub(crate) legacy_request: bool,
  pub(crate) priority_preemption: bool,
}

impl PopupSpec {
  /// Create a multi-line popup with centered lines, a white border, and a three-second lifetime.
  ///
  /// Queue behind the active popup at the same anchor. Clicks inside the frame are
  /// consumed by default, and expiry is the only default dismissal condition.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use std::time::Duration;
  /// use tg_service_popup::{PopupSpec, TextAlign};
  ///
  /// let spec = PopupSpec::new("Saved\nChanges are ready");
  /// assert!(matches!(spec.line_align, TextAlign::Center));
  /// assert_eq!(spec.duration, Duration::from_secs(3));
  /// assert!(!spec.click_passthrough);
  /// ```
  pub fn new(text: impl Into<String>) -> Self {
    let mut spec = Self::plain(text, PopupTone::Default.border_color());
    spec.line_align = TextAlign::Center;
    spec.dismiss_delay = Duration::ZERO;
    spec.priority_preemption = false;
    spec
  }

  /// Create an informational popup with a green border.
  pub fn info(text: impl Into<String>) -> Self {
    Self::new(text).with_tone(PopupTone::Info)
  }

  /// Create a warning popup with a yellow border.
  pub fn warning(text: impl Into<String>) -> Self {
    Self::new(text).with_tone(PopupTone::Warning)
  }

  /// Create an error popup with a red border.
  pub fn error(text: impl Into<String>) -> Self {
    Self::new(text).with_tone(PopupTone::Error)
  }

  /// Create a top-centered popup with left-aligned text and priority-based replacement.
  pub fn plain(text: impl Into<String>, color: TextColor) -> Self {
    Self {
      text: text.into(),
      text_mode: TextMode::Plain,
      text_direction: None,
      rich_text_params: None,
      wrap_mode: TextWrapMode::Auto,
      non_truncate_word_wrap: true,
      max_width: None,
      max_height: None,
      overflow_marker: Some("...".to_string()),
      paginated: false,
      anchor: PopupAnchor::TopCenter,
      line_align: TextAlign::Left,
      bordered: true,
      padding: PopupPadding::default(),
      margin: PopupMargin::default(),
      border_color: Some(color),
      color,
      background: Some(TextColor::Rgb { r: 0, g: 0, b: 0 }),
      duration: Duration::from_secs(3),
      persistent: false,
      replaceable: true,
      preempt_current: false,
      allow_preempted: true,
      click_passthrough: false,
      dismiss_on: Vec::new(),
      dismiss_delay: CONDITIONAL_DISMISS_DELAY,
      priority: PopupPriority::Normal,
      source: None,
      dedup_key: None,
      legacy_request: false,
      priority_preemption: true,
    }
  }

  /// Create an explicit rich-text popup specification with substitution parameters.
  ///
  /// # Arguments
  ///
  /// * `text` - The tagged rich-text string.
  /// * `params` - Optional named values and key-binding parameters.
  /// * `color` - The default foreground color.
  pub fn rich(text: impl Into<String>, params: Option<RichTextParams>, color: TextColor) -> Self {
    let mut spec = Self::plain(text, color);
    spec.text_mode = TextMode::Rich;
    spec.rich_text_params = params;
    spec
  }

  /// Set the viewport anchor for this popup.
  pub fn with_anchor(mut self, anchor: PopupAnchor) -> Self {
    self.anchor = anchor;
    self
  }

  /// Set horizontal line alignment within the popup content block.
  pub fn with_line_align(mut self, line_align: TextAlign) -> Self {
    self.line_align = line_align;
    self
  }

  /// Override the caller's writing direction for line ordering and logical alignment.
  ///
  /// This leaves the physical viewport anchor unchanged.
  ///
  /// # Examples
  ///
  /// ```rust
  /// use tg_service_popup::{PopupSpec, TextDirection};
  ///
  /// let spec = PopupSpec::new("مرحبا");
  /// assert_eq!(spec.text_direction, None);
  /// let spec = spec.with_text_direction(TextDirection::Rtl);
  /// assert_eq!(spec.text_direction, Some(TextDirection::Rtl));
  /// ```
  pub fn with_text_direction(mut self, direction: TextDirection) -> Self {
    self.text_direction = Some(direction);
    self
  }

  /// Set optional maximum content width and height limits.
  pub fn with_limits(mut self, max_width: Option<u16>, max_height: Option<u16>) -> Self {
    self.max_width = max_width;
    self.max_height = max_height;
    self
  }

  /// Configure border visibility, inner padding, and outer margin.
  ///
  /// # Arguments
  ///
  /// * `bordered` - Whether to reserve a 1-cell border around the padded content.
  /// * `padding` - Inner padding between border/frame edge and text.
  /// * `margin` - Outer margin separating the frame from viewport edges.
  pub fn with_box(mut self, bordered: bool, padding: PopupPadding, margin: PopupMargin) -> Self {
    self.bordered = bordered;
    self.padding = padding;
    self.margin = margin;
    self
  }

  /// Set the background fill color and optional border color.
  pub fn with_colors(
    mut self,
    background: Option<TextColor>,
    border_color: Option<TextColor>,
  ) -> Self {
    self.background = background;
    self.border_color = border_color;
    self
  }

  /// Apply a semantic preset to the border while preserving the text color.
  pub fn with_tone(self, tone: PopupTone) -> Self {
    self.with_border_color(tone.border_color())
  }

  /// Set an explicit border color while preserving the text color.
  pub fn with_border_color(mut self, border_color: TextColor) -> Self {
    self.border_color = Some(border_color);
    self
  }

  /// Set the automatic expiry duration.
  pub fn with_duration(mut self, duration: Duration) -> Self {
    self.duration = duration;
    self
  }

  /// Set visible display duration and whether the popup is persistent.
  pub fn with_lifetime(mut self, duration: Duration, persistent: bool) -> Self {
    self.persistent = persistent;
    self.with_duration(duration)
  }

  /// Set replacement policy and priority level.
  pub fn with_policy(mut self, priority: PopupPriority, replaceable: bool) -> Self {
    self.priority = priority;
    self.with_allow_preempted(replaceable)
  }

  /// Enable immediate replacement, or explicitly opt out of priority-based replacement.
  pub fn with_preempt_current(mut self, preempt_current: bool) -> Self {
    self.preempt_current = preempt_current;
    self.priority_preemption = false;
    self
  }

  /// Set whether another popup may replace this one.
  pub fn with_allow_preempted(mut self, allow_preempted: bool) -> Self {
    self.allow_preempted = allow_preempted;
    self.replaceable = allow_preempted;
    self
  }

  /// Set whether clicks inside the popup may reach underlying UI.
  pub fn with_click_passthrough(mut self, click_passthrough: bool) -> Self {
    self.click_passthrough = click_passthrough;
    self
  }

  /// Set conditional dismiss events and delay before they become active.
  pub fn with_dismiss(self, dismiss_on: Vec<PopupDismissEvent>, dismiss_delay: Duration) -> Self {
    self
      .with_dismiss_on(dismiss_on)
      .with_dismiss_delay(dismiss_delay)
  }

  /// Replace the list of permitted dismiss events.
  pub fn with_dismiss_on(mut self, dismiss_on: Vec<PopupDismissEvent>) -> Self {
    self.dismiss_on = dismiss_on;
    self
  }

  /// Add a permitted dismiss event if it is missing.
  pub fn with_dismiss_event(mut self, event: PopupDismissEvent) -> Self {
    if !self.dismiss_on.contains(&event) {
      self.dismiss_on.push(event);
    }
    self
  }

  /// Set the minimum visible time before a configured event may dismiss the popup.
  pub fn with_dismiss_delay(mut self, dismiss_delay: Duration) -> Self {
    self.dismiss_delay = dismiss_delay;
    self
  }

  pub(crate) fn can_be_preempted(&self) -> bool {
    self.allow_preempted && self.replaceable
  }

  /// Tag this popup with a scene or subsystem source identifier.
  pub fn with_source(mut self, source: impl Into<String>) -> Self {
    self.source = Some(source.into());
    self
  }

  /// Assign a deduplication key for in-place updates.
  pub fn with_dedup_key(mut self, dedup_key: impl Into<String>) -> Self {
    self.dedup_key = Some(dedup_key.into());
    self
  }

  /// Enable or disable paginated segmentation for long content.
  pub fn with_paginated(mut self, paginated: bool) -> Self {
    self.paginated = paginated;
    self
  }
}

impl From<PopupRequest> for PopupSpec {
  fn from(request: PopupRequest) -> Self {
    let mut spec =
      Self::plain(request.text, request.color).with_allow_preempted(request.replaceable);
    spec.duration = request.duration;
    spec.dismiss_on = request.dismiss_on;
    spec.persistent = request.persistent;
    spec.legacy_request = true;
    spec
  }
}

/// Outcome returned when submitting a [`PopupSpec`] to [`crate::PopupService::enqueue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupEnqueueResult {
  /// The popup became immediately active at its anchor.
  Shown(PopupId),
  /// The popup replaced the previously active replaceable popup at its anchor.
  Replaced(PopupId),
  /// An existing active or queued popup with the same deduplication key was updated in place.
  Updated(PopupId),
  /// The popup was added to its anchor's priority queue.
  Queued(PopupId),
  /// A low-priority popup was coalesced into an existing queued low-priority entry.
  Merged(PopupId),
  /// The popup was dropped because the anchor queue was full of higher-or-equal priority entries.
  Dropped,
}

impl PopupEnqueueResult {
  /// Return the assigned [`PopupId`] unless the popup was dropped.
  pub const fn id(self) -> Option<PopupId> {
    match self {
      Self::Shown(id)
      | Self::Replaced(id)
      | Self::Updated(id)
      | Self::Queued(id)
      | Self::Merged(id) => Some(id),
      Self::Dropped => None,
    }
  }
}

/// One laid-out line positioned in terminal-cell coordinates ready for host rendering.
///
/// # Fields
///
/// * `x` - Starting column in terminal cells after applying horizontal line alignment.
/// * `y` - Row in terminal cells inside the popup content rectangle.
/// * `line` - Styled grapheme sequence and measured display width.
#[derive(Clone, Debug)]
pub struct PopupPlacedLine {
  /// Starting column in terminal cells after applying horizontal line alignment.
  pub x: u16,
  /// Row in terminal cells inside the popup content rectangle.
  pub y: u16,
  /// Styled grapheme sequence and measured display width.
  pub line: LayoutLine,
}

/// Pure, viewport-bound layout of one visible popup ready for direct host rendering.
///
/// # Fields
///
/// * `id` - The popup identifier.
/// * `anchor` - The requested viewport anchor.
/// * `priority` - The popup priority.
/// * `source` - The optional scene/subsystem source tag.
/// * `dedup_key` - The optional deduplication key.
/// * `frame_rect` - Outer bounding rectangle including border and padding.
/// * `content_rect` - Inner rectangle containing the rendered text lines.
/// * `bordered` - Whether the host should draw a 1-cell border around `frame_rect`.
/// * `click_passthrough` - Whether clicks inside `frame_rect` may reach underlying UI.
/// * `color` - Default text foreground color.
/// * `background` - Optional background fill color for `frame_rect`.
/// * `border_color` - Optional border stroke color when `bordered` is `true`.
/// * `line_align` - Horizontal alignment applied within `content_rect`.
/// * `lines` - Resolved styled lines with exact `(x, y)` coordinates.
/// * `text_params` - Ready-to-draw [`DrawTextParams`] aligned with `content_rect`.
/// * `page_index` - Zero-based visible page index (always `0` when not paginated).
/// * `total_pages` - Total pages available for the current viewport (`>= 1`).
/// * `truncated` - Whether content exceeded the visible box height or width.
/// * `merged_count` - Number of additional low-priority updates coalesced into this popup.
#[derive(Clone, Debug)]
pub struct PopupLayout {
  /// The popup identifier.
  pub id: PopupId,
  /// The requested viewport anchor.
  pub anchor: PopupAnchor,
  /// The popup priority.
  pub priority: PopupPriority,
  /// The optional scene/subsystem source tag.
  pub source: Option<String>,
  /// The optional deduplication key.
  pub dedup_key: Option<String>,
  /// Outer bounding rectangle including border and padding.
  pub frame_rect: Rect,
  /// Inner rectangle containing the rendered text lines.
  pub content_rect: Rect,
  /// Whether the host should draw a 1-cell border around `frame_rect`.
  pub bordered: bool,
  /// Whether clicks inside the popup frame may reach underlying UI.
  pub click_passthrough: bool,
  /// Default text foreground color.
  pub color: TextColor,
  /// Optional background fill color for `frame_rect`.
  pub background: Option<TextColor>,
  /// Optional border stroke color when `bordered` is `true`.
  pub border_color: Option<TextColor>,
  /// Horizontal alignment applied within `content_rect`.
  pub line_align: TextAlign,
  /// Resolved styled lines with exact `(x, y)` coordinates.
  pub lines: Vec<PopupPlacedLine>,
  /// Ready-to-draw [`DrawTextParams`] aligned with `content_rect`.
  /// For a multi-page popup this contains the current page in logical plain text order.
  /// Draw [`Self::lines`] directly to keep the inline styles and resolved visual order.
  pub text_params: DrawTextParams,
  /// Zero-based visible page index (always `0` when not paginated).
  pub page_index: usize,
  /// Total pages available for the current viewport (`>= 1`).
  pub total_pages: usize,
  /// Whether content exceeded the visible box height or width.
  pub truncated: bool,
  /// Number of additional low-priority updates coalesced into this popup.
  pub merged_count: usize,
}

/// Complete pure layout result for all active popups within a given viewport.
///
/// # Fields
///
/// * `viewport` - Viewport dimensions used to compute the layout.
/// * `items` - Non-overlapping visible popup layouts ordered by placement precedence.
/// * `deferred_ids` - Active popups temporarily hidden because no non-overlapping space remained.
#[derive(Clone, Debug, Default)]
pub struct PopupFrameLayout {
  /// Viewport dimensions used to compute the layout.
  pub viewport: Size,
  /// Non-overlapping visible popup layouts ordered by placement precedence.
  pub items: Vec<PopupLayout>,
  /// Active popups temporarily hidden because no non-overlapping space remained.
  pub deferred_ids: Vec<PopupId>,
}

impl PopupFrameLayout {
  /// Report whether the given popup identifier is currently visible in this frame layout.
  pub fn is_visible(&self, id: PopupId) -> bool {
    self.items.iter().any(|item| item.id == id)
  }
}
