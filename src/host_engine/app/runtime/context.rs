//! Scoped runtime-context adapters partitioning [`EngineServices`] into least-privilege views.
//!
//! Host UI rendering and input routing receive only the service capabilities required for their
//! architectural layer, keeping privileged host resources (mutable storage profiles, background
//! task submission, terminal device handles, and Lua session orchestration) outside UI presentation.

use crate::host_engine::app::EngineServices;
use crate::host_engine::services::{
  CanvasService, HitAreaService, I18nService, LayoutService, LogService, PackagePreviewCache,
  PackageService, PopupService, ProgressBarService, RenderService, RichTextService,
  ScrollBoxService, StorageService, TableService, TextInputService, TimeService,
};

/// Scoped service view exposed to host UI and overlay rendering.
///
/// Grants read/write access to presentation primitives and read-only access to package/storage
/// snapshots plus non-blocking preview lookups, without exposing terminal control, mutable
/// storage writes, async worker submission, or Lua session state.
#[allow(dead_code)]
pub(super) struct SessionRenderContext<'a> {
  pub render: &'a mut RenderService,
  pub canvas: &'a mut CanvasService,
  pub layout: &'a LayoutService,
  pub i18n: &'a I18nService,
  pub rich_text: &'a RichTextService,
  pub hit_area: &'a HitAreaService,
  pub text_input: &'a TextInputService,
  pub scroll_box: &'a ScrollBoxService,
  pub progress_bar: &'a ProgressBarService,
  pub table: &'a TableService,
  pub time: &'a TimeService,
  pub popup: &'a mut PopupService,
  pub package: &'a PackageService,
  pub storage: &'a StorageService,
  pub log: &'a mut LogService,
  pub previews: &'a mut PackagePreviewCache,
  pub mouse_supported: bool,
  pub truecolor_supported: bool,
}

impl EngineServices {
  /// Borrow a least-privilege rendering context for host UI and overlay presentation.
  pub(super) fn session_render_context(&mut self) -> SessionRenderContext<'_> {
    let capabilities = self.terminal.capabilities();
    SessionRenderContext {
      render: &mut self.render,
      canvas: &mut self.canvas,
      layout: &self.layout,
      i18n: &self.i18n,
      rich_text: &self.rich_text,
      hit_area: &self.hit_area,
      text_input: &self.text_input,
      scroll_box: &self.scroll_box,
      progress_bar: &self.progress_bar,
      table: &self.table,
      time: &self.time,
      popup: &mut self.popup,
      package: &self.package,
      storage: &self.storage,
      log: &mut self.log,
      previews: &mut self.package_previews,
      mouse_supported: capabilities.mouse,
      truecolor_supported: capabilities.truecolor,
    }
  }
}
