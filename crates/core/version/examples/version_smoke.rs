//! Independent version smoke entry exercising the public API and checking its results.

use tg_core_version::{
  HOST_API_RELEASE, HOST_API_VERSION, HOST_VERSION, IMAGE_CACHE_FORMAT_VERSION,
  MEDIA_MANIFEST_VERSION, PACKAGE_MANIFEST_VERSION,
};

fn main() {
  assert_eq!(HOST_VERSION, "2.0.0");
  assert_eq!(HOST_API_VERSION, 1.0);
  assert_eq!(PACKAGE_MANIFEST_VERSION, 1);
  assert_eq!(MEDIA_MANIFEST_VERSION, 1);
  assert_eq!(IMAGE_CACHE_FORMAT_VERSION, 1);
  assert!(HOST_API_RELEASE.matches(">=1.0 (1.* || 3.1) <2.0").unwrap());
  assert!(!HOST_API_RELEASE.matches("2.*").unwrap());
  println!(
    "version ok: host {HOST_VERSION} api {HOST_API_RELEASE} manifest {PACKAGE_MANIFEST_VERSION}, media {MEDIA_MANIFEST_VERSION}, image cache {IMAGE_CACHE_FORMAT_VERSION}"
  );
}
