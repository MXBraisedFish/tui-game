//! Rendering access to shared layout, layers, drawing, and effects.

use tg_service_layer::LayerSpec;

use crate::{
  EffectError, EffectPass, EffectPipeline, EffectService, LayerBand, LayerGroupId, LayerId,
  LayerPointerPolicy, LayerService, LayoutService, Rect, RenderService, Size, TextColor,
  TextDirection,
};

/// Configuration for creating or updating a clipped child slice inside a parent slice.
///
/// # Fields
///
/// * `parent` - The parent slice that clips this child.
/// * `rect` - The child viewport rectangle relative to the group viewport.
/// * `content_size` - Backing buffer dimensions in terminal cells.
/// * `scroll_x` - Horizontal scroll offset into the backing buffer.
/// * `scroll_y` - Vertical scroll offset into the backing buffer.
/// * `order` - The layer order within the group and band.
/// * `opaque` - Whether unwritten cells cover lower layers.
/// * `background` - The slice's fallback background.
/// * `pointer_policy` - How the slice affects pointer input to lower layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildSliceSpec {
  /// The parent slice that clips this child.
  pub parent: LayerId,
  /// The child viewport rectangle relative to the group viewport.
  pub rect: Rect,
  /// Backing buffer dimensions in terminal cells.
  pub content_size: Size,
  /// Horizontal scroll offset into the backing buffer.
  pub scroll_x: u16,
  /// Vertical scroll offset into the backing buffer.
  pub scroll_y: u16,
  /// The layer order within the group and band.
  pub order: i32,
  /// Whether unwritten cells cover lower layers.
  pub opaque: bool,
  /// The slice's fallback background.
  pub background: Option<TextColor>,
  /// How the slice affects pointer input to lower layers.
  pub pointer_policy: LayerPointerPolicy,
}

impl ChildSliceSpec {
  /// Create a child slice specification whose backing size matches `rect`.
  pub fn new(parent: LayerId, rect: Rect) -> Self {
    Self {
      parent,
      rect,
      content_size: Size {
        width: rect.width,
        height: rect.height,
      },
      scroll_x: 0,
      scroll_y: 0,
      order: 0,
      opaque: false,
      background: None,
      pointer_policy: LayerPointerPolicy::Auto,
    }
  }
}

/// The shared rendering services and the current unit's drawing destination.
///
/// # Fields
///
/// * `layout` - The current layout.
/// * `layers` - The owner of retained slices.
/// * `render` - The drawing primitives.
/// * `effect` - The post-processing service.
/// * `layer_group` - The group that owns the unit's slices.
/// * `band` - The visual stacking band.
/// * `viewport` - The physical rectangle assigned to the unit.
/// * `frame_number` - The current frame number.
/// * `text_direction` - The active writing direction for logical alignment and BiDi reordering.
pub struct UiRenderContext<'a> {
  /// The shared layout service.
  pub layout: &'a LayoutService,
  /// The shared layer service.
  pub layers: &'a mut LayerService,
  /// The shared drawing service.
  pub render: &'a mut RenderService,
  /// The shared post-processing service.
  pub effect: &'a mut EffectService,
  /// The target group for new slices.
  pub layer_group: LayerGroupId,
  /// The band for new slices.
  pub band: LayerBand,
  /// The unit viewport in physical terminal coordinates.
  pub viewport: Rect,
  /// The frame number supplied by the caller.
  pub frame_number: u64,
  /// The active writing direction for logical alignment and BiDi reordering.
  pub text_direction: TextDirection,
}

impl UiRenderContext<'_> {
  /// Ensure a slice covering the group viewport with the given visual properties.
  ///
  /// The layer identity stays stable. An unchanged configuration retains its contents.
  ///
  /// # Arguments
  ///
  /// * `order` - The layer order within the group and band.
  /// * `opaque` - Whether unwritten cells cover lower layers.
  /// * `background` - The slice's fallback background.
  pub fn ensure_primary_layer(
    &mut self,
    order: i32,
    opaque: bool,
    background: Option<TextColor>,
  ) -> LayerId {
    let id = self
      .layers
      .primary_layer(self.layer_group)
      .unwrap_or_else(|| {
        self
          .layers
          .ensure_primary_layer(self.layer_group, self.band, 0, opaque, background)
      });
    let viewport = self.layers.group_viewport(self.layer_group);
    let rect = Rect {
      x: 0,
      y: 0,
      width: viewport.width,
      height: viewport.height,
    };
    let spec = self.slice_spec(rect, order, opaque, background);
    if self
      .layers
      .layer(id)
      .is_some_and(|layer| layer.spec == spec)
    {
      id
    } else {
      self.layers.upsert_layer(id, spec)
    }
  }

  /// Clear the existing primary layer, returning whether it existed.
  pub fn clear_primary_layer(&mut self) -> bool {
    self
      .layers
      .primary_layer(self.layer_group)
      .is_some_and(|id| self.layers.clear_layer(id))
  }

  /// Create a slice at a group-local rectangle.
  ///
  /// # Arguments
  ///
  /// * `rect` - The rectangle relative to the group viewport.
  /// * `order` - The layer order within the group and band.
  /// * `opaque` - Whether unwritten cells cover lower layers.
  /// * `background` - The slice's fallback background.
  pub fn create_slice(
    &mut self,
    rect: Rect,
    order: i32,
    opaque: bool,
    background: Option<TextColor>,
  ) -> LayerId {
    let spec = self.slice_spec(rect, order, opaque, background);
    self.layers.create_layer(spec)
  }

  /// Create a slice with pointer blocking controlled independently of visual opacity.
  ///
  /// # Arguments
  ///
  /// * `rect` - The rectangle relative to the group viewport.
  /// * `order` - The layer order within the group and band.
  /// * `opaque` - Whether unwritten cells cover lower layers.
  /// * `background` - The slice's fallback background.
  /// * `pointer_policy` - How the slice affects pointer input to lower layers.
  pub fn create_slice_with_policy(
    &mut self,
    rect: Rect,
    order: i32,
    opaque: bool,
    background: Option<TextColor>,
    pointer_policy: LayerPointerPolicy,
  ) -> LayerId {
    let mut spec = self.slice_spec(rect, order, opaque, background);
    spec.pointer_policy = pointer_policy;
    self.layers.create_layer(spec)
  }

  /// Create or update a clipped child slice owned by `child.parent`.
  ///
  /// When `existing` refers to a live slice, its identity is preserved and its backing
  /// buffer is retained whenever the resolved [`LayerSpec`] is unchanged.
  pub fn ensure_child_slice(
    &mut self,
    existing: Option<LayerId>,
    child: ChildSliceSpec,
  ) -> LayerId {
    let mut spec = self.slice_spec(child.rect, child.order, child.opaque, child.background);
    spec.parent = Some(child.parent);
    spec.content_size = child.content_size;
    spec.scroll_x = child.scroll_x;
    spec.scroll_y = child.scroll_y;
    spec.pointer_policy = child.pointer_policy;
    if let Some(id) = existing
      && let Some(layer) = self.layers.layer(id)
    {
      if layer.spec == spec {
        return id;
      }
      return self.layers.upsert_layer(id, spec);
    }
    self.layers.create_layer(spec)
  }

  /// Apply one effect to a slice or its optional backing-buffer rectangle.
  ///
  /// # Arguments
  ///
  /// * `layer` - The target slice.
  /// * `region` - The optional buffer-local effect region.
  /// * `pass` - The effect to execute.
  ///
  /// # Errors
  ///
  /// Return the effect service's error for a missing layer or rejected work.
  pub fn apply_effect_pass(
    &mut self,
    layer: LayerId,
    region: Option<Rect>,
    pass: &EffectPass,
  ) -> Result<(), EffectError> {
    self
      .effect
      .apply_pass_to_layer(self.layers, layer, region, pass)
  }

  /// Apply an effect pipeline to a slice or its optional backing-buffer rectangle.
  ///
  /// # Arguments
  ///
  /// * `layer` - The target slice.
  /// * `region` - The optional buffer-local effect region.
  /// * `pipeline` - The ordered effects to execute.
  ///
  /// # Errors
  ///
  /// Return the effect service's error for a missing layer or rejected work.
  pub fn apply_effect_pipeline(
    &mut self,
    layer: LayerId,
    region: Option<Rect>,
    pipeline: &EffectPipeline,
  ) -> Result<(), EffectError> {
    self
      .effect
      .apply_pipeline_to_layer(self.layers, layer, region, pipeline)
  }

  /// Return the viewport-local column that centers the given width.
  pub fn center_x(&self, content_width: u16) -> u16 {
    LayoutService::resolve_x_in(
      self.viewport_size(),
      LayoutService::ALIGN_CENTER,
      content_width,
      0,
    )
  }

  /// Return the viewport-local column for `anchor`, resolving logical anchors against
  /// [`Self::text_direction`].
  ///
  /// # Arguments
  ///
  /// * `anchor` - Horizontal anchor keyword (such as [`LayoutService::ALIGN_START`]).
  /// * `content_width` - Content width in terminal columns.
  /// * `offset_x` - Horizontal inset from the resolved anchor edge.
  pub fn resolve_x(&self, anchor: &str, content_width: u16, offset_x: u16) -> u16 {
    LayoutService::resolve_x_in_direction(
      self.viewport_size(),
      anchor,
      content_width,
      offset_x,
      self.text_direction,
    )
  }

  /// Return the viewport-local row that centers the given height.
  pub fn middle_y(&self, content_height: u16) -> u16 {
    LayoutService::resolve_y_in(
      self.viewport_size(),
      LayoutService::ALIGN_MIDDLE,
      content_height,
      0,
    )
  }

  pub(crate) fn viewport_size(&self) -> Size {
    Size {
      width: self.viewport.width,
      height: self.viewport.height,
    }
  }

  fn slice_spec(
    &self,
    rect: Rect,
    order: i32,
    opaque: bool,
    background: Option<TextColor>,
  ) -> LayerSpec {
    let mut spec = LayerSpec::new(self.layer_group, self.band, rect);
    spec.layer_order = order;
    spec.opaque = opaque;
    spec.background = background;
    spec
  }
}
