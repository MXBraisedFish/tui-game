//! Application units.

pub mod units;

#[cfg(test)]
#[allow(
  dead_code,
  reason = "The logo regression tests use the original renderer as a reference"
)]
#[path = "home/logo/mod.rs"]
mod home_logo;
