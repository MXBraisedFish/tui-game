//! Host and persisted-format version constants used to check compatibility.
//!
//! # Examples
//!
//! ```rust
//! use tg_core_version::{HOST_VERSION, PACKAGE_MANIFEST_VERSION};
//!
//! assert!(!HOST_VERSION.is_empty());
//! assert_eq!(PACKAGE_MANIFEST_VERSION, 1);
//! ```

mod api;

pub use api::{ApiVersion, ApiVersionError};

/// The host package version embedded by Cargo.
pub const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The host API version used for exact major/minor compatibility checks.
pub const HOST_API_RELEASE: ApiVersion = ApiVersion::new(1, 0);

/// The host API version exposed as a floating-point number to Lua and exported metadata.
pub const HOST_API_VERSION: f64 = HOST_API_RELEASE.as_float();

/// The supported package manifest schema version.
pub const PACKAGE_MANIFEST_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn version_constants_keep_their_values() {
    assert_eq!(HOST_VERSION, "2.0.0");
    assert_eq!(HOST_API_VERSION, 1.0);
    assert_eq!(PACKAGE_MANIFEST_VERSION, 1);
  }
}
