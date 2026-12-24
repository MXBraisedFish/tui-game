//! Nanosecond playback scaling without floating-point overflow.

use std::time::Duration;

const NANOS_PER_SECOND: u128 = 1_000_000_000;

pub(super) fn duration_from_nanos(nanos: u128) -> Duration {
  Duration::new(
    (nanos / NANOS_PER_SECOND) as u64,
    (nanos % NANOS_PER_SECOND) as u32,
  )
}

// Above the observable cycle-count range, retain the exact position modulo two cycles.
// The even-cycle floor preserves ping-pong parity and exceeds every finite repeat count.
pub(super) fn scaled_nanos(duration: Duration, speed: f64, cycle: u128) -> u128 {
  let nanos = duration.as_nanos();
  if speed == 1.0 || nanos == 0 {
    return nanos;
  }

  let bits = speed.to_bits();
  let exponent = ((bits >> 52) & 0x7ff) as i32;
  let fraction = bits & ((1 << 52) - 1);
  let (significand, shift) = if exponent == 0 {
    (fraction, -1074)
  } else {
    (fraction | (1 << 52), exponent - 1075)
  };
  let significand = u128::from(significand);
  if let Some(product) = nanos.checked_mul(significand) {
    if shift < 0 {
      let right = shift.unsigned_abs();
      if right <= 128 {
        let whole = product.checked_shr(right).unwrap_or(0);
        return whole + ((product >> (right - 1)) & 1);
      }
      return 0;
    }
    if let Some(scaled) = 1_u128
      .checked_shl(shift as u32)
      .and_then(|factor| product.checked_mul(factor))
    {
      return scaled;
    }
  }

  let low = u128::from(nanos as u64) * significand;
  let high = (nanos >> 64) * significand + (low >> 64);
  let words = [low as u64, high as u64, (high >> 64) as u64];
  let bit = |index: i32| -> u128 {
    if !(0..192).contains(&index) {
      return 0;
    }
    let index = index as usize;
    u128::from((words[index / 64] >> (index % 64)) & 1)
  };
  let limit = cycle << 32;
  let period = cycle * 2;
  let mut bounded = 0;
  let mut position = 0;
  for index in ((-shift)..192).rev() {
    let value = bit(index);
    bounded = (bounded * 2 + value).min(limit);
    position = (position * 2 + value) % period;
  }
  let rounding = bit(-shift - 1);
  if bounded < limit {
    bounded + rounding
  } else {
    limit + (position + rounding) % period
  }
}
