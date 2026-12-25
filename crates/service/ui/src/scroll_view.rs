//! Layer-backed scrollable viewport with wheel and scrollbar pointer controls.

use crate::{
  ChildSliceSpec, EventEnvelope, HitAreaEvent, HitAreaId, HitAreaOptions, LayerId,
  LayerPointerPolicy, LayerService, MouseButton, Rect, ScrollDirection, Size, TerminalColor,
  TextColor, TextDirection, TextStyle, UiHost, UiRenderContext,
};

/// When a scrollbar reserves a row or column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollbarVisibility {
  /// Show only when content overflows the remaining viewport.
  #[default]
  Auto,
  /// Reserve a track even when the content fits.
  Always,
  /// Hide the track without disabling scrolling.
  Never,
}

impl ScrollbarVisibility {
  fn visible(self, overflow: bool) -> bool {
    self == Self::Always || (self == Self::Auto && overflow)
  }
}

/// Independent visibility rules for the two axes.
///
/// # Fields
///
/// * `vertical` - Logical end column.
/// * `horizontal` - Bottom row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollbarPolicy {
  /// Vertical track visibility.
  pub vertical: ScrollbarVisibility,
  /// Horizontal track visibility.
  pub horizontal: ScrollbarVisibility,
}

impl ScrollbarPolicy {
  /// Reserve both tracks until the remaining dimensions stop changing.
  ///
  /// # Arguments
  ///
  /// * `rect` - Outer bounds in group coordinates.
  /// * `size` - Unscrolled content dimensions.
  /// * `rtl` - Whether to reserve the vertical track on the left.
  fn viewport(self, rect: Rect, size: Size, rtl: bool) -> Rect {
    // Enabling one track can introduce overflow on the other axis.
    let mut view = rect;
    loop {
      let vertical = self.vertical.visible(size.height > view.height);
      let horizontal = self.horizontal.visible(size.width > view.width);
      let next = Rect {
        x: rect.x.saturating_add(u16::from(rtl && vertical)),
        y: rect.y,
        width: rect.width.saturating_sub(u16::from(vertical)),
        height: rect.height.saturating_sub(u16::from(horizontal)),
      };
      if next == view {
        return view;
      }
      view = next;
    }
  }
}

/// Scrolling and compositing options for a child slice.
///
/// # Fields
///
/// * `wheel_step` - Vertical wheel step in rows.
/// * `horizontal_wheel_step` - Horizontal wheel step in columns.
/// * `scrollbar` - Visibility rules.
/// * `opaque` - Whether empty cells cover the parent.
/// * `background` - Fallback color for the child slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollViewOptions {
  /// Rows per vertical wheel event, three by default.
  pub wheel_step: u16,
  /// Columns per horizontal wheel event, four by default.
  pub horizontal_wheel_step: u16,
  /// Visibility rules for each track.
  pub scrollbar: ScrollbarPolicy,
  /// Whether empty cells obscure lower layers.
  pub opaque: bool,
  /// Fallback background of the content slice.
  pub background: Option<TextColor>,
}

impl Default for ScrollViewOptions {
  fn default() -> Self {
    Self {
      wheel_step: 3,
      horizontal_wheel_step: 4,
      scrollbar: ScrollbarPolicy::default(),
      opaque: false,
      background: None,
    }
  }
}

/// Appearance of the two one-cell-wide scrollbars.
///
/// # Fields
///
/// * `track_char` - Track glyph.
/// * `thumb_char` - Thumb glyph.
/// * `track_fg` - Track foreground.
/// * `thumb_fg` - Thumb foreground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollViewStyle {
  /// Single-column track glyph.
  pub track_char: char,
  /// Single-column thumb glyph.
  pub thumb_char: char,
  /// Track foreground.
  pub track_fg: TextColor,
  /// Thumb foreground.
  pub thumb_fg: TextColor,
}

impl Default for ScrollViewStyle {
  fn default() -> Self {
    Self {
      track_char: '░',
      thumb_char: '█',
      track_fg: TextColor::Terminal(TerminalColor::BrightBlack),
      thumb_fg: TextColor::Terminal(TerminalColor::White),
    }
  }
}

/// Drawing destination and resolved scroll geometry for one frame.
///
/// # Fields
///
/// * `content_layer` - Cleared child slice for drawing at unscrolled coordinates.
/// * `content_viewport` - Group-local bounds after reserving scrollbars.
/// * `content_size` - Full backing size.
/// * `scroll_x` - First visible column.
/// * `scroll_y` - First visible row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollViewFrame {
  /// Child slice cleared by [`ScrollView::begin_frame`].
  pub content_layer: LayerId,
  /// Group-local viewport excluding the tracks.
  pub content_viewport: Rect,
  /// Unclipped buffer size.
  pub content_size: Size,
  /// First visible column.
  pub scroll_x: u16,
  /// First visible row.
  pub scroll_y: u16,
}

/// A scroll offset change caused by a pointer event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollViewEvent {
  /// The new absolute scroll offset in content cells.
  Scrolled {
    /// First visible column.
    x: u16,
    /// First visible row.
    y: u16,
  },
}

struct Axis {
  area: HitAreaId,
  offset: u16,
  visible: u16,
  max: u16,
  grab: Option<u16>,
}

impl Axis {
  fn new(host: &mut UiHost) -> Self {
    Self {
      area: host
        .hit_areas_mut()
        .create(HitAreaOptions::new().with_drag(true)),
      offset: 0,
      visible: 0,
      max: 0,
      grab: None,
    }
  }

  /// Clamp the offset and cancel captures that no longer match the track.
  ///
  /// # Arguments
  ///
  /// * `visible` - Viewport length along this axis.
  /// * `total` - Full content length along this axis.
  /// * `shown` - Whether the track is visible.
  fn resize(&mut self, visible: u16, total: u16, shown: bool) {
    self.max = total.saturating_sub(visible);
    self.offset = self.offset.min(self.max);
    if self.visible != visible || !shown {
      self.grab = None;
    }
    self.visible = visible;
  }

  fn thumb(&self) -> (u16, u16) {
    let length = u32::from(self.visible);
    if self.max == 0 || length <= 1 {
      return (0, self.visible);
    }
    let size = (length * length / (length + u32::from(self.max))).max(1) as u16;
    (scale(self.offset, self.max, self.visible - size), size)
  }

  fn handle(&mut self, event: HitAreaEvent, vertical: bool) {
    let cell = |(x, y)| if vertical { y } else { x };
    let (start, size) = self.thumb();
    match event {
      HitAreaEvent::Press {
        button: MouseButton::Left,
        local,
        ..
      } => {
        let pos = cell(local);
        self.grab = (start..start + size).contains(&pos).then(|| pos - start);
      }
      HitAreaEvent::Drag {
        button: MouseButton::Left,
        local,
        ..
      } => {
        if let Some(grab) = self.grab
          && self.visible > size
        {
          let travel = self.visible - size;
          let pos = cell(local).saturating_sub(grab).min(travel);
          self.offset = scale(pos, travel, self.max);
        }
      }
      HitAreaEvent::Release {
        button: MouseButton::Left,
        inside: false,
        ..
      } => self.grab = None,
      HitAreaEvent::Click {
        button: MouseButton::Left,
        local,
        ..
      } => {
        // An inside release also emits a click, even after a thumb drag.
        if self.grab.take().is_some() {
          return;
        }
        let pos = cell(local);
        if pos < start {
          self.offset = self.offset.saturating_sub(self.visible);
        } else if pos >= start + size {
          self.offset = self.offset.saturating_add(self.visible).min(self.max);
        }
      }
      _ => {}
    }
  }
}

/// Map an offset between inclusive ranges, rounding to the nearest cell.
///
/// # Arguments
///
/// * `value` - Offset in the source range.
/// * `from` - Positive source maximum.
/// * `to` - Destination maximum.
fn scale(value: u16, from: u16, to: u16) -> u16 {
  ((u32::from(value) * u32::from(to) + u32::from(from) / 2) / u32::from(from)) as u16
}

/// A clipped, retained child slice with two independently draggable scrollbars.
///
/// Draw children at their original content coordinates. Call [`Self::dispose`] and
/// [`Self::release_layer`] when the view is removed while its owners remain alive.
///
/// # Fields
///
/// * `options` and `style` - Scrolling behavior and scrollbar appearance.
/// * `slice` - Retained content layer, allocated on the first frame.
/// * `content` - Passive wheel observer on the child layer.
/// * `x` and `y` - Independent offsets, limits and thumb captures.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::*;
/// let mut host = UiHost::new();
/// let mut view = ScrollView::new(&mut host, ScrollViewOptions::default(), ScrollViewStyle::default());
/// assert_eq!(view.scroll_offset(), (0, 0));
/// assert_eq!(host.hit_areas().len(), 3);
/// view.dispose(&mut host);
/// assert!(host.hit_areas().is_empty());
/// ```
pub struct ScrollView {
  options: ScrollViewOptions,
  style: ScrollViewStyle,
  slice: Option<LayerId>,
  content: HitAreaId,
  x: Axis,
  y: Axis,
}

impl ScrollView {
  /// Allocate a passive content observer and two drag targets.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of the three hit areas.
  /// * `options` - Wheel, visibility and compositing settings.
  /// * `style` - Track and thumb appearance.
  pub fn new(host: &mut UiHost, options: ScrollViewOptions, style: ScrollViewStyle) -> Self {
    Self {
      options,
      style,
      slice: None,
      content: host
        .hit_areas_mut()
        .create(HitAreaOptions::new().with_passthrough(true)),
      x: Axis::new(host),
      y: Axis::new(host),
    }
  }

  /// Resolve both tracks, clamp offsets and clear the stable content slice for drawing.
  ///
  /// Redraw the parent background before this call to erase tracks hidden by a resize.
  /// See [`Self::register_wheel_area`] when adding interactive children.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of this view's hit areas.
  /// * `ctx` - Shared rendering services.
  /// * `parent_layer` - Clipping parent and drawing destination for the tracks.
  /// * `rect` - Outer bounds relative to the layer group.
  /// * `content_size` - Full unscrolled backing size.
  /// * `order` - Child slice order in the group.
  pub fn begin_frame(
    &mut self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    parent_layer: LayerId,
    rect: Rect,
    content_size: Size,
    order: i32,
  ) -> ScrollViewFrame {
    let rtl = ctx.text_direction == TextDirection::Rtl;
    let viewport = self.options.scrollbar.viewport(rect, content_size, rtl);
    let vertical = viewport.width < rect.width;
    let horizontal = viewport.height < rect.height;
    self
      .x
      .resize(viewport.width, content_size.width, horizontal);
    self
      .y
      .resize(viewport.height, content_size.height, vertical);
    let (scroll_x, scroll_y) = self.scroll_offset();
    let content_layer = ctx.ensure_child_slice(
      self.slice,
      ChildSliceSpec {
        parent: parent_layer,
        rect: viewport,
        content_size,
        scroll_x,
        scroll_y,
        order,
        opaque: self.options.opaque,
        background: self.options.background,
        pointer_policy: LayerPointerPolicy::Auto,
      },
    );
    self.slice = Some(content_layer);
    ctx.layers.clear_layer(content_layer);
    self.register_wheel_area(host, ctx.layers);
    if vertical {
      let x = if rtl {
        rect.x
      } else {
        rect.x.saturating_add(viewport.width)
      };
      self.draw_track(host, ctx, parent_layer, (x, rect.y), true);
    }
    if horizontal {
      self.draw_track(
        host,
        ctx,
        parent_layer,
        (viewport.x, rect.y.saturating_add(viewport.height)),
        false,
      );
    }
    ScrollViewFrame {
      content_layer,
      content_viewport: viewport,
      content_size,
      scroll_x,
      scroll_y,
    }
  }

  /// Register the passive wheel observer on the current content slice.
  ///
  /// [`Self::begin_frame`] registers it initially. Repeat after drawing absorbing
  /// controls on the same slice to observe wheels above them without intercepting clicks.
  pub fn register_wheel_area(&self, host: &mut UiHost, layers: &LayerService) {
    if let Some(layer) = self.slice {
      let rect = Rect {
        x: self.x.offset,
        y: self.y.offset,
        width: self.x.visible,
        height: self.y.visible,
      };
      host
        .hit_areas_mut()
        .register_rect(self.content, layer, rect, layers);
    }
  }

  /// Map a group-local track into the parent buffer for both drawing and hit testing.
  ///
  /// # Arguments
  ///
  /// * `host` - Owner of the track's hit area.
  /// * `ctx` - Shared rendering services.
  /// * `parent` - Slice that receives the track.
  /// * `origin` - First track cell in group coordinates.
  /// * `vertical` - Whether to draw the row scrollbar.
  fn draw_track(
    &self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    parent: LayerId,
    origin: (u16, u16),
    vertical: bool,
  ) {
    let Some(geometry) = ctx.layers.layer_geometry(parent) else {
      return;
    };
    let group = ctx.layers.group_viewport(ctx.layer_group);
    let x = i32::from(group.x) + i32::from(origin.0) - geometry.content_origin.0;
    let y = i32::from(group.y) + i32::from(origin.1) - geometry.content_origin.1;
    let axis = if vertical { &self.y } else { &self.x };
    let (start, length) = axis.thumb();
    let size = |n| {
      if vertical {
        Size {
          width: 1,
          height: n,
        }
      } else {
        Size {
          width: n,
          height: 1,
        }
      }
    };
    host
      .hit_areas_mut()
      .register_at(axis.area, parent, (x, y), size(axis.visible), ctx.layers);
    for (offset, len, ch, fg) in [
      (0, axis.visible, self.style.track_char, self.style.track_fg),
      (start, length, self.style.thumb_char, self.style.thumb_fg),
    ] {
      let (dx, dy) = if vertical { (0, offset) } else { (offset, 0) };
      ctx.render.draw_filled_rect_styled(
        ctx.layers,
        parent,
        x + i32::from(dx),
        y + i32::from(dy),
        size(len).width,
        size(len).height,
        ch,
        TextStyle {
          foreground: Some(fg),
          ..Default::default()
        },
      );
    }
  }

  /// Apply wheel, page-click and captured thumb movement events in order.
  pub fn handle_hit_events(
    &mut self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<ScrollViewEvent> {
    let mut output = Vec::new();
    for envelope in events {
      let event = envelope.payload;
      let id = event.id();
      if id != self.content && id != self.x.area && id != self.y.area {
        continue;
      }
      let old = self.scroll_offset();
      if let HitAreaEvent::Scroll { direction, .. } = event {
        let rows = i32::from(self.options.wheel_step);
        let cols = i32::from(self.options.horizontal_wheel_step);
        match direction {
          ScrollDirection::Up => self.scroll_by(0, -rows),
          ScrollDirection::Down => self.scroll_by(0, rows),
          ScrollDirection::Left => self.scroll_by(-cols, 0),
          ScrollDirection::Right => self.scroll_by(cols, 0),
        };
      } else if id == self.x.area {
        self.x.handle(event, false);
      } else if id == self.y.area {
        self.y.handle(event, true);
      }
      let (x, y) = self.scroll_offset();
      if old != (x, y) {
        output.push(ScrollViewEvent::Scrolled { x, y });
      }
    }
    output
  }

  /// Move by signed cell deltas and report whether either offset changed.
  pub fn scroll_by(&mut self, dx: i32, dy: i32) -> bool {
    let shift = |offset: u16, delta| {
      i32::from(offset)
        .saturating_add(delta)
        .clamp(0, i32::from(u16::MAX)) as u16
    };
    self.scroll_to(shift(self.x.offset, dx), shift(self.y.offset, dy))
  }

  /// Clamp both offsets to the latest viewport and report whether they changed.
  pub fn scroll_to(&mut self, x: u16, y: u16) -> bool {
    let old = self.scroll_offset();
    self.x.offset = x.min(self.x.max);
    self.y.offset = y.min(self.y.max);
    self.scroll_offset() != old
  }

  /// Reveal a span of rows, aligning its top when it exceeds the viewport.
  pub fn ensure_visible_y(&mut self, row: u16, height: u16) -> bool {
    if height == 0 || self.y.visible == 0 {
      return false;
    }
    let target = if row < self.y.offset || height >= self.y.visible {
      row
    } else {
      self
        .y
        .offset
        .max(row.saturating_sub(self.y.visible - height))
    };
    self.scroll_to(self.x.offset, target)
  }

  /// Return the first visible content column and row.
  pub fn scroll_offset(&self) -> (u16, u16) {
    (self.x.offset, self.y.offset)
  }

  /// Return the largest horizontal and vertical offsets for the last frame.
  pub fn max_scroll(&self) -> (u16, u16) {
    (self.x.max, self.y.max)
  }

  /// Remove the three hit areas and cancel any drag.
  pub fn dispose(&mut self, host: &mut UiHost) {
    for id in [self.content, self.x.area, self.y.area] {
      host.hit_areas_mut().remove(id);
    }
    self.x.grab = None;
    self.y.grab = None;
  }

  /// Remove the retained child slice without removing the parent.
  pub fn release_layer(&mut self, layers: &mut LayerService) {
    if let Some(id) = self.slice.take() {
      layers.remove_layer(id);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::text_input::test_ui::*;
  use crate::{EventSeq, MouseEventKind};

  fn size(width: u16, height: u16) -> Size {
    Size { width, height }
  }

  /// Route a primary-button gesture through the host registry.
  ///
  /// # Arguments
  ///
  /// * `view` - Scroll view under test.
  /// * `host` - Registry owner.
  /// * `pos` - Physical pointer position.
  /// * `kind` - Gesture phase.
  fn hit(
    view: &mut ScrollView,
    host: &mut UiHost,
    pos: (u16, u16),
    kind: MouseEventKind,
  ) -> Vec<ScrollViewEvent> {
    view.handle_hit_events(&pointer(host, pos, kind, Some(MouseButton::Left), None))
  }

  #[test]
  fn child_clip_tracks_offsets_keeps_identity_and_clears_every_frame() {
    scene(|host, ctx, parent| {
      let mut view = ScrollView::new(
        host,
        ScrollViewOptions::default(),
        ScrollViewStyle::default(),
      );
      let bounds = rect(2, 3, 10, 7);
      let frame = view.begin_frame(host, ctx, parent, bounds, size(10, 30), 2);
      assert_eq!(frame.content_viewport, rect(2, 3, 9, 6));
      assert_eq!(view.max_scroll(), (1, 24));
      let child = frame.content_layer;
      assert_eq!(ctx.layers.layer(child).unwrap().spec.parent, Some(parent));
      ctx
        .render
        .draw_styled_text(ctx.layers, child, 0, 0, "X", TextStyle::default());
      view.begin_frame(host, ctx, parent, bounds, size(10, 30), 2);
      assert_eq!(ctx.layers.layer_cell(child, 0, 0).unwrap().text, " ");
      assert!(view.ensure_visible_y(10, 2));
      assert_eq!(view.scroll_offset(), (0, 6));
      assert!(view.scroll_by(5, 1));
      let next = view.begin_frame(host, ctx, parent, bounds, size(10, 30), 2);
      assert_eq!(next.content_layer, child);
      let geometry = ctx.layers.layer_geometry(child).unwrap();
      assert_eq!(geometry.content_origin, (1, -4));
      assert_eq!(geometry.physical_clip, frame.content_viewport);
      assert_eq!((geometry.scroll_x, geometry.scroll_y), (1, 7));
      assert_eq!(
        host.hit_areas().registered_rect(view.content),
        Some(frame.content_viewport)
      );
      assert!(view.scroll_by(i32::MAX, i32::MAX));
      assert_eq!(view.scroll_offset(), view.max_scroll());
      host.begin_render();
      let small = view.begin_frame(host, ctx, parent, bounds, size(3, 2), 2);
      assert_eq!(small.content_viewport, bounds);
      assert_eq!(view.scroll_offset(), (0, 0));
      assert_eq!(host.hit_areas().registered_rect(view.y.area), None);
      view.dispose(host);
      view.release_layer(ctx.layers);
      assert!(host.hit_areas().is_empty());
      assert!(ctx.layers.layer(child).is_none());
      assert!(ctx.layers.layer(parent).is_some());
    });
  }

  #[test]
  fn nested_tracks_and_wheel_hits_follow_a_scrolled_parent_clip() {
    scene(|host, ctx, root| {
      let parent = ctx.ensure_child_slice(
        None,
        ChildSliceSpec {
          content_size: size(30, 24),
          scroll_x: 4,
          scroll_y: 3,
          order: 1,
          ..ChildSliceSpec::new(root, rect(5, 4, 14, 8))
        },
      );
      let mut view = ScrollView::new(
        host,
        ScrollViewOptions::default(),
        ScrollViewStyle::default(),
      );
      let bounds = rect(3, 3, 12, 8);
      view.begin_frame(host, ctx, parent, bounds, size(20, 30), 2);
      assert!(view.scroll_to(3, 8));
      host.begin_render();
      let frame = view.begin_frame(host, ctx, parent, bounds, size(20, 30), 2);
      let geometry = ctx.layers.layer_geometry(frame.content_layer).unwrap();
      assert_eq!(geometry.content_origin, (0, -5));
      assert_eq!(geometry.physical_clip, rect(5, 4, 9, 6));
      assert_eq!(
        host.hit_areas().registered_rect(view.content),
        Some(geometry.physical_clip)
      );
      assert_eq!(
        host.hit_areas().registered_rect(view.y.area),
        Some(rect(14, 4, 1, 6))
      );
      assert_eq!(
        host.hit_areas().registered_rect(view.x.area),
        Some(rect(5, 10, 9, 1))
      );
      assert_eq!(ctx.layers.layer_cell(parent, 13, 4).unwrap().text, "█");
      let events = pointer(
        host,
        (5, 4),
        MouseEventKind::Scroll,
        None,
        Some(ScrollDirection::Down),
      );
      assert_eq!(
        view.handle_hit_events(&events),
        [ScrollViewEvent::Scrolled { x: 3, y: 11 }]
      );
    });
  }

  #[test]
  fn passive_wheel_observer_and_inner_control_both_receive_input() {
    scene(|host, ctx, parent| {
      let mut view = ScrollView::new(
        host,
        ScrollViewOptions {
          opaque: true,
          ..Default::default()
        },
        ScrollViewStyle::default(),
      );
      let frame = view.begin_frame(host, ctx, parent, rect(2, 2, 12, 9), size(42, 40), 1);
      let inner = host.hit_areas_mut().create(HitAreaOptions::new());
      host
        .hit_areas_mut()
        .register_rect(inner, frame.content_layer, rect(0, 0, 4, 2), ctx.layers);
      view.register_wheel_area(host, ctx.layers);
      host.end_render(EventSeq(1), 1);
      hit(&mut view, host, (2, 2), MouseEventKind::Press);
      let events = pointer(
        host,
        (2, 2),
        MouseEventKind::Release,
        Some(MouseButton::Left),
        None,
      );
      assert!(
        events
          .iter()
          .any(|e| matches!(e.payload,HitAreaEvent::Click{id,..} if id==inner))
      );
      for (point, direction, x, y) in [
        ((2, 2), ScrollDirection::Down, 0, 3),
        ((13, 3), ScrollDirection::Right, 4, 3),
        ((4, 10), ScrollDirection::Up, 4, 0),
      ] {
        let events = pointer(host, point, MouseEventKind::Scroll, None, Some(direction));
        assert_eq!(
          view.handle_hit_events(&events),
          [ScrollViewEvent::Scrolled { x, y }]
        );
      }
    });
  }

  #[test]
  fn rtl_tracks_page_and_drag_to_both_extremes() {
    scene(|host, ctx, parent| {
      ctx.text_direction = TextDirection::Rtl;
      let mut view = ScrollView::new(
        host,
        ScrollViewOptions::default(),
        ScrollViewStyle::default(),
      );
      let frame = view.begin_frame(host, ctx, parent, rect(2, 1, 11, 11), size(50, 50), 1);
      assert_eq!(frame.content_viewport, rect(3, 1, 10, 10));
      assert_eq!(
        host.hit_areas().registered_rect(view.y.area),
        Some(rect(2, 1, 1, 10))
      );
      assert_eq!(ctx.layers.layer_cell(parent, 2, 2).unwrap().text, "█");
      assert_eq!(ctx.layers.layer_cell(parent, 2, 3).unwrap().text, "░");
      assert_eq!(ctx.layers.layer_cell(parent, 3, 11).unwrap().text, "█");
      hit(&mut view, host, (2, 9), MouseEventKind::Press);
      assert_eq!(
        hit(&mut view, host, (2, 9), MouseEventKind::Release),
        [ScrollViewEvent::Scrolled { x: 0, y: 10 }]
      );
      hit(&mut view, host, (2, 4), MouseEventKind::Press);
      hit(&mut view, host, (2, 10), MouseEventKind::Drag);
      hit(&mut view, host, (2, 10), MouseEventKind::Release);
      assert_eq!(view.scroll_offset(), (0, 40));
      hit(&mut view, host, (3, 11), MouseEventKind::Press);
      hit(&mut view, host, (12, 11), MouseEventKind::Drag);
      assert_eq!(view.scroll_offset(), (40, 40));
      hit(&mut view, host, (3, 11), MouseEventKind::Drag);
      assert_eq!(view.scroll_offset(), (0, 40));
      // The last release can differ from the final drag sample.
      assert!(hit(&mut view, host, (8, 11), MouseEventKind::Release).is_empty());
      assert_eq!(view.scroll_offset(), (0, 40));
      hit(&mut view, host, (8, 11), MouseEventKind::Press);
      assert_eq!(
        hit(&mut view, host, (8, 11), MouseEventKind::Release),
        [ScrollViewEvent::Scrolled { x: 10, y: 40 }]
      );
    });
  }

  #[test]
  fn explicit_policy_handles_fitting_and_empty_views() {
    scene(|host, ctx, parent| {
      let scrollbar = ScrollbarPolicy {
        vertical: ScrollbarVisibility::Never,
        horizontal: ScrollbarVisibility::Always,
      };
      let mut view = ScrollView::new(
        host,
        ScrollViewOptions {
          scrollbar,
          ..Default::default()
        },
        ScrollViewStyle::default(),
      );
      let frame = view.begin_frame(host, ctx, parent, rect(0, 0, 4, 3), size(1, 9), 1);
      assert_eq!(frame.content_viewport, rect(0, 0, 4, 2));
      assert_eq!(view.max_scroll(), (0, 7));
      assert_eq!(view.x.thumb(), (0, 4));
      let frame = view.begin_frame(host, ctx, parent, Rect::default(), Size::default(), 1);
      assert_eq!(frame.content_viewport, Rect::default());
      assert_eq!(view.max_scroll(), (0, 0));
    });
  }
}
