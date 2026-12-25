//! Lay out a page title, a content region, and contextual footer hints.

use tg_service_text_layout::{LayoutLine, layout_text_lines};

use crate::{
  DrawTextParams, EventEnvelope, HitAreaEvent, HitAreaId, HitAreaOptions, LayerId, MouseButton,
  Rect, RichTextParams, TextAlign, TextColor, TextMode, TextWrapMode, UiHost, UiRenderContext,
};

/// Content, styling, and spacing for a page skeleton.
///
/// # Fields
///
/// * `title` - Heading rendered with automatic rich-text detection.
/// * `title_fg` - Default heading foreground.
/// * `title_params` - Heading substitutions.
/// * `top_margin` - Rows above the heading.
/// * `footer_hints` - Rich-text hint fragments in logical display order.
/// * `footer_separator` - Rich-text fragment inserted between hints.
/// * `footer_params` - Footer substitutions.
/// * `footer_fg` - Default footer foreground.
/// * `body_padding_x` - Body inset on each horizontal edge.
/// * `body_padding_y` - Body inset above and below.
/// * `right_click_back` - Enable the page's passive background interaction.
#[derive(Clone, Debug)]
pub struct PageScaffoldSpec {
  /// The page heading.
  pub title: String,
  /// The default heading color.
  pub title_fg: Option<TextColor>,
  /// Rich-text substitutions for the heading.
  pub title_params: Option<RichTextParams>,
  /// Rows reserved above the heading.
  pub top_margin: u16,
  /// The footer fragments.
  pub footer_hints: Vec<String>,
  /// The separator between footer fragments.
  pub footer_separator: String,
  /// Rich-text substitutions for the footer.
  pub footer_params: Option<RichTextParams>,
  /// The default footer color.
  pub footer_fg: Option<TextColor>,
  /// The body inset on both sides.
  pub body_padding_x: u16,
  /// The body inset on both vertical edges.
  pub body_padding_y: u16,
  /// Enable mapping background right clicks to Back.
  pub right_click_back: bool,
}

impl Default for PageScaffoldSpec {
  fn default() -> Self {
    Self {
      title: String::new(),
      title_fg: None,
      title_params: None,
      top_margin: 1,
      footer_hints: Vec::new(),
      footer_separator: "  ".into(),
      footer_params: None,
      footer_fg: Some(TextColor::Rgb {
        r: 85,
        g: 87,
        b: 83,
      }),
      body_padding_x: 2,
      body_padding_y: 1,
      right_click_back: true,
    }
  }
}

impl PageScaffoldSpec {
  /// Create a specification with the supplied title and default spacing.
  pub fn new(title: impl Into<String>) -> Self {
    Self::default().with_title(title)
  }

  /// Set the heading text.
  pub fn with_title(mut self, title: impl Into<String>) -> Self {
    self.title = title.into();
    self
  }

  /// Set the heading's default text color.
  pub fn with_title_fg(mut self, color: Option<TextColor>) -> Self {
    self.title_fg = color;
    self
  }

  /// Set rich-text substitutions for the heading.
  pub fn with_title_params(mut self, params: Option<RichTextParams>) -> Self {
    self.title_params = params;
    self
  }

  /// Set the number of rows above the heading.
  pub fn with_top_margin(mut self, rows: u16) -> Self {
    self.top_margin = rows;
    self
  }

  /// Set the ordered footer fragments.
  pub fn with_footer_hints(mut self, hints: Vec<String>) -> Self {
    self.footer_hints = hints;
    self
  }

  /// Set the rich-text separator between footer fragments.
  pub fn with_footer_separator(mut self, separator: impl Into<String>) -> Self {
    self.footer_separator = separator.into();
    self
  }

  /// Set rich-text substitutions for the footer.
  pub fn with_footer_params(mut self, params: Option<RichTextParams>) -> Self {
    self.footer_params = params;
    self
  }

  /// Set the footer's default text color.
  pub fn with_footer_fg(mut self, color: Option<TextColor>) -> Self {
    self.footer_fg = color;
    self
  }

  /// Set horizontal and vertical body insets in cells.
  pub fn with_body_padding(mut self, horizontal: u16, vertical: u16) -> Self {
    self.body_padding_x = horizontal;
    self.body_padding_y = vertical;
    self
  }

  /// Enable or disable right-click navigation from the page background.
  pub fn with_right_click_back(mut self, enabled: bool) -> Self {
    self.right_click_back = enabled;
    self
  }
}

/// Available page regions in layer-local cells.
///
/// # Fields
///
/// * `title_rect` - Band containing the heading, empty if no heading is shown.
/// * `body_rect` - Content region after padding.
/// * `footer_rect` - Bottom-aligned band for visible hint lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageScaffoldLayout {
  /// The heading band.
  pub title_rect: Rect,
  /// The usable body.
  pub body_rect: Rect,
  /// The hint band.
  pub footer_rect: Rect,
}

/// A navigation event from a page scaffold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageScaffoldEvent {
  /// A right-button click on the background requests navigation back.
  Back,
}

/// A page layout with a passive right-click region.
///
/// # Examples
///
/// ```rust
/// use tg_service_ui::{PageScaffold, PageScaffoldSpec, UiHost};
///
/// let mut host = UiHost::new();
/// let mut page = PageScaffold::new(&mut host);
/// let spec = PageScaffoldSpec::new("Settings").with_body_padding(3, 1);
/// assert_eq!(spec.body_padding_x, 3);
/// assert_eq!(host.hit_areas().len(), 1);
/// page.dispose(&mut host);
/// assert!(host.hit_areas().is_empty());
/// ```
pub struct PageScaffold {
  back_area: Option<HitAreaId>,
}

impl PageScaffold {
  /// Allocate the background hit area in `host`.
  pub fn new(host: &mut UiHost) -> Self {
    Self {
      back_area: Some(
        host
          .hit_areas_mut()
          .create(HitAreaOptions::new().with_passthrough(true)),
      ),
    }
  }

  /// Draw the title and footer and return the remaining padded body.
  ///
  /// Render before registering content so foreground hit areas take precedence.
  ///
  /// # Arguments
  ///
  /// * `host` - The host owning this scaffold's hit area.
  /// * `ctx` - Drawing services and writing direction.
  /// * `layer` - The layer containing the page.
  /// * `spec` - The page content and spacing.
  pub fn render(
    &self,
    host: &mut UiHost,
    ctx: &mut UiRenderContext<'_>,
    layer: LayerId,
    spec: &PageScaffoldSpec,
  ) -> PageScaffoldLayout {
    let Some(bounds) = visible_layer_rect(ctx, layer, None) else {
      return PageScaffoldLayout::default();
    };
    if spec.right_click_back
      && let Some(area) = self.back_area
    {
      host
        .hit_areas_mut()
        .register_rect(area, layer, bounds, ctx.layers);
    }

    let mut title = DrawTextParams::new(0, 0, &spec.title);
    title.params = spec.title_params.clone();
    title.fg = spec.title_fg;
    title.text_mode = TextMode::Auto;
    title.text_direction = ctx.text_direction;
    title.max_width = Some(bounds.width);
    title.max_height = Some(1);
    title.wrap_mode = TextWrapMode::None;
    let title_lines = if spec.title.is_empty() {
      Vec::new()
    } else {
      layout_text_lines(&title)
    };
    let title_height = u16::from(!title_lines.is_empty());
    let title_y = bounds.y + spec.top_margin.min(bounds.height - title_height);
    let body_start = if title_height == 0 {
      bounds.y
    } else {
      title_y + title_height
    };
    let bottom = bounds.y + bounds.height;
    let footer_limit = bottom - body_start;
    let footer_lines = if footer_limit == 0 || spec.footer_hints.is_empty() {
      Vec::new()
    } else {
      let hints: Vec<_> = spec
        .footer_hints
        .iter()
        .map(|hint| hint.strip_prefix("f%").unwrap_or(hint))
        .collect();
      let mut footer = DrawTextParams::new(0, 0, hints.join(&spec.footer_separator));
      footer.params = spec.footer_params.clone();
      footer.fg = spec.footer_fg;
      footer.text_mode = TextMode::Rich;
      footer.text_direction = ctx.text_direction;
      footer.wrap_mode = TextWrapMode::Auto;
      footer.max_width = Some(bounds.width);
      footer.max_height = Some(footer_limit);
      layout_text_lines(&footer)
    };
    let footer_height = footer_lines.len() as u16;
    let footer_y = bottom - footer_height;
    let pad_x = spec.body_padding_x.min(bounds.width / 2);
    let body_height = footer_y - body_start;
    let pad_y = spec.body_padding_y.min(body_height / 2);
    let layout = PageScaffoldLayout {
      title_rect: Rect {
        y: title_y,
        height: title_height,
        ..bounds
      },
      body_rect: Rect {
        x: bounds.x + pad_x,
        y: body_start + pad_y,
        width: bounds
          .width
          .saturating_sub(spec.body_padding_x.saturating_mul(2)),
        height: body_height.saturating_sub(spec.body_padding_y.saturating_mul(2)),
      },
      footer_rect: Rect {
        y: footer_y,
        height: footer_height,
        ..bounds
      },
    };
    draw_centered(ctx, layer, layout.title_rect, &title_lines);
    draw_centered(ctx, layer, layout.footer_rect, &footer_lines);
    layout
  }

  /// Translate completed right clicks on this scaffold into navigation events.
  pub fn handle_hit_events(
    &self,
    events: &[EventEnvelope<HitAreaEvent>],
  ) -> Vec<PageScaffoldEvent> {
    events
      .iter()
      .filter_map(|event| {
        matches!(event.payload, HitAreaEvent::Click { id, button: MouseButton::Right, .. }
        if Some(id) == self.back_area)
        .then_some(PageScaffoldEvent::Back)
      })
      .collect()
  }

  /// Release the scaffold's background hit area.
  pub fn dispose(&mut self, host: &mut UiHost) {
    if let Some(area) = self.back_area.take() {
      host.hit_areas_mut().remove(area);
    }
  }
}

fn draw_centered(ctx: &mut UiRenderContext<'_>, layer: LayerId, rect: Rect, lines: &[LayoutLine]) {
  for (row, line) in lines.iter().enumerate() {
    let x = rect.x + rect.width.saturating_sub(line.width as u16) / 2;
    ctx.render.draw_layout_lines(
      ctx.layers,
      layer,
      x.into(),
      i32::from(rect.y) + row as i32,
      TextAlign::Left,
      std::slice::from_ref(line),
    );
  }
}

/// Intersect the layer's logical backing, physical clip, and unit viewport.
pub(crate) fn visible_layer_rect(
  ctx: &UiRenderContext<'_>,
  layer: LayerId,
  bounds: Option<Rect>,
) -> Option<Rect> {
  let slice = ctx.layers.layer(layer)?;
  let geometry = ctx.layers.layer_geometry(layer)?;
  let clip = geometry.physical_clip;
  let viewport = ctx.viewport;
  let (origin_x, origin_y) = geometry.content_origin;
  let bound = bounds.unwrap_or(Rect {
    x: 0,
    y: 0,
    width: u16::MAX,
    height: u16::MAX,
  });
  let x =
    (i32::from(clip.x.max(viewport.x)) - origin_x).max(i32::from(slice.spec.source_x.max(bound.x)));
  let y =
    (i32::from(clip.y.max(viewport.y)) - origin_y).max(i32::from(slice.spec.source_y.max(bound.y)));
  let right = (i32::from(clip.x) + i32::from(clip.width))
    .min(i32::from(viewport.x) + i32::from(viewport.width))
    - origin_x;
  let bottom = (i32::from(clip.y) + i32::from(clip.height))
    .min(i32::from(viewport.y) + i32::from(viewport.height))
    - origin_y;
  let right = right
    .min(i32::from(slice.spec.source_x) + i32::from(slice.buffer.width()))
    .min(i32::from(bound.x.saturating_add(bound.width)));
  let bottom = bottom
    .min(i32::from(slice.spec.source_y) + i32::from(slice.buffer.height()))
    .min(i32::from(bound.y.saturating_add(bound.height)));
  (x < right && y < bottom).then(|| Rect {
    x: x as u16,
    y: y as u16,
    width: (right - x) as u16,
    height: (bottom - y) as u16,
  })
}

#[cfg(test)]
pub(crate) mod tests {
  use super::*;
  use crate::{
    EffectService, EventSeq, LayerBand, LayerService, LayoutService, ModifiersState,
    MouseEventKind, PointerEvent, RenderService, TerminalColor, TextDirection,
  };

  pub(crate) fn rect(x: u16, y: u16, width: u16, height: u16) -> Rect {
    Rect {
      x,
      y,
      width,
      height,
    }
  }

  pub(crate) fn with_context(
    width: u16,
    height: u16,
    direction: TextDirection,
    test: impl FnOnce(&mut UiRenderContext<'_>, LayerId),
  ) {
    let mut layout = LayoutService::new();
    layout.resize_physical(60, 20);
    let mut layers = LayerService::new();
    layers.begin_frame(&layout);
    let viewport = rect(4, 2, width, height);
    let group = layers.create_group(viewport, 0);
    let mut render = RenderService::new();
    let mut effect = EffectService::new();
    let mut ctx = UiRenderContext {
      layout: &layout,
      layers: &mut layers,
      render: &mut render,
      effect: &mut effect,
      layer_group: group,
      band: LayerBand::Session,
      viewport,
      frame_number: 1,
      text_direction: direction,
    };
    let layer = ctx.ensure_primary_layer(0, false, None);
    test(&mut ctx, layer);
  }

  pub(crate) fn pointer(
    ctx: &UiRenderContext<'_>,
    kind: MouseEventKind,
    button: Option<MouseButton>,
    pos: (u16, u16),
  ) -> EventEnvelope<PointerEvent> {
    EventEnvelope::new(
      EventSeq(1),
      1,
      PointerEvent {
        kind,
        button,
        scroll: None,
        modifiers: ModifiersState::default(),
        position: Some((ctx.viewport.x + pos.0, ctx.viewport.y + pos.1)),
      },
    )
  }

  pub(crate) fn row(ctx: &UiRenderContext<'_>, layer: LayerId, rect: Rect) -> String {
    (rect.x..rect.x + rect.width)
      .map(|x| {
        ctx
          .layers
          .layer_cell(layer, x, rect.y)
          .map_or(" ", |cell| cell.text.as_str())
      })
      .collect()
  }

  #[test]
  fn scaffold_reserves_title_and_bottom_wrapped_rich_hints() {
    with_context(14, 9, TextDirection::Ltr, |ctx, layer| {
      let mut host = UiHost::new();
      let page = PageScaffold::new(&mut host);
      let spec = PageScaffoldSpec::new("f%<fg:red>Title</fg>")
        .with_title_fg(Some(TextColor::Terminal(TerminalColor::White)))
        .with_footer_hints(vec![
          "f%<b>Enter</b> to play".into(),
          "f%Esc to return".into(),
        ]);
      let layout = page.render(&mut host, ctx, layer, &spec);
      assert_eq!(layout.title_rect, rect(0, 1, 14, 1));
      assert_eq!(row(ctx, layer, layout.title_rect).trim(), "Title");
      let title_cell = ctx.layers.layer_cell(layer, 4, 1).unwrap();
      assert_eq!(
        title_cell.style.foreground,
        Some(TextColor::Terminal(TerminalColor::Red))
      );
      assert!(layout.footer_rect.height > 1);
      assert_eq!(layout.footer_rect.y + layout.footer_rect.height, 9);
      assert_eq!(layout.body_rect, rect(2, 3, 10, layout.footer_rect.y - 4));
      let footer = (layout.footer_rect.y..9)
        .map(|y| row(ctx, layer, rect(0, y, 14, 1)))
        .collect::<String>();
      assert!(footer.contains("Enter") && footer.contains("Esc"));
      assert!(!footer.contains("f%") && !footer.contains("<b>"));
    });
  }

  #[test]
  fn scaffold_keeps_regions_inside_tiny_and_empty_layers() {
    for (width, height) in [(10, 3), (10, 2), (0, 0)] {
      with_context(width, height, TextDirection::Rtl, |ctx, layer| {
        let mut host = UiHost::new();
        let page = PageScaffold::new(&mut host);
        let spec = PageScaffoldSpec::new("A title wider than the viewport")
          .with_footer_hints(vec!["f%First long hint".into(), "Second long hint".into()]);
        let layout = page.render(&mut host, ctx, layer, &spec);
        for rect in [layout.title_rect, layout.body_rect, layout.footer_rect] {
          assert!(rect.x + rect.width <= width && rect.y + rect.height <= height);
        }
        assert!(layout.title_rect.y + layout.title_rect.height <= layout.footer_rect.y);
      });
    }
  }

  #[test]
  fn scaffold_emits_back_for_right_click_and_disposes_its_area() {
    with_context(20, 8, TextDirection::Ltr, |ctx, layer| {
      let mut host = UiHost::new();
      let mut page = PageScaffold::new(&mut host);
      host.begin_render();
      page.render(&mut host, ctx, layer, &PageScaffoldSpec::new("Title"));
      let point = (10, 4);
      for button in [MouseButton::Left, MouseButton::Right] {
        let press =
          host.dispatch_pointer(&pointer(ctx, MouseEventKind::Press, Some(button), point));
        assert!(!press.consumed);
        assert!(page.handle_hit_events(&press.events).is_empty());
        let release =
          host.handle_pointer(&pointer(ctx, MouseEventKind::Release, Some(button), point));
        let expected = if button == MouseButton::Right {
          vec![PageScaffoldEvent::Back]
        } else {
          Vec::new()
        };
        assert_eq!(page.handle_hit_events(&release), expected);
      }
      page.dispose(&mut host);
      assert!(host.hit_areas().is_empty());
    });
  }
}
