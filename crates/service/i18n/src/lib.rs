//! Language registries, runtime namespaces, package text, and embedded English fallback.
//!
//! # Examples
//!
//! ```rust
//! use tg_service_i18n::{I18nService, TextDirection};
//!
//! fn main() {
//!   let mut i18n = I18nService::new();
//!   i18n.load_embedded_fallback();
//!   assert_eq!(i18n.revision(), 1);
//!   assert_eq!(i18n.text_direction(), TextDirection::Ltr);
//!   let text = i18n.try_get_runtime_text("exit_warning", "exit_warning.exception.countdown");
//!   assert_eq!(text, Some("f%Exiting in {value:second} seconds"));
//!   assert_eq!(i18n.try_get_runtime_text("log", "missing"), None);
//! }
//! ```

mod embedded;
mod language_info;
mod manage;
mod namespaces;
mod registry;
mod runtime;
mod service;
#[cfg(test)]
mod tests;
#[path = "../validation.rs"]
mod validation;

pub use embedded::{embedded_namespace, fill_embedded_namespace};
pub use language_info::LanguageInfo;
pub use registry::{LanguageRegistryEntry, load_language_registry};
pub use runtime::LanguageLoadReport;
pub use service::I18nService;
pub use tg_core_unicode::TextDirection;
