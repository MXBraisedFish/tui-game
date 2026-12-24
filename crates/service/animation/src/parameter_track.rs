//! Named parameter tracks with independently closed interpolation segments.
//!
//! # Examples
//!
//! ```rust
//! use std::time::Duration;
//! use tg_service_animation::{ParameterKeyframe, ParameterTrack};
//! let track = ParameterTrack::new(Duration::from_secs(1), vec![
//!   ParameterKeyframe { timestamp: Duration::ZERO, values: [("x".into(), 0)].into() },
//!   ParameterKeyframe { timestamp: Duration::from_secs(1), values: [("x".into(), 10)].into() },
//! ]).unwrap();
//! let segment = track.segment("x", Duration::from_millis(500)).unwrap();
//! assert_eq!((segment.index, *segment.start_value, *segment.end_value), (1, 0, 10));
//! ```

use std::{collections::BTreeMap, fmt, time::Duration};

/// A timestamp and the parameters explicitly defined at that time.
///
/// # Fields
///
/// * `timestamp` - The position within the animation duration.
/// * `values` - The parameters explicitly recorded at that timestamp.
#[derive(Clone, Debug)]
pub struct ParameterKeyframe<V> {
  /// The timestamp within the animation duration.
  pub timestamp: Duration,
  /// The named values defined at this timestamp.
  pub values: BTreeMap<String, V>,
}

/// Sorted keyframes and independently closed tracks for arbitrary parameter values.
#[derive(Clone, Debug)]
pub struct ParameterTrack<V> {
  frames: Vec<ParameterKeyframe<V>>,
  parameters: BTreeMap<String, Vec<(Duration, V)>>,
  explicit_bounds: BTreeMap<String, (usize, usize)>,
}

/// A borrowed parameter segment and its one-based index within that parameter's track.
///
/// # Fields
///
/// * `index` - The one-based interpolation segment number for this parameter.
/// * `start_time` - The segment's start timestamp.
/// * `end_time` - The segment's end timestamp.
/// * `start_value` - The value at the start.
/// * `end_value` - The value at the end.
#[allow(dead_code)]
pub struct ParameterSegment<'a, V> {
  /// The one-based segment index used to select its easing function.
  pub index: usize,
  /// The start timestamp.
  pub start_time: Duration,
  /// The end timestamp, equal to the start for a single-node track.
  pub end_time: Duration,
  /// The start value.
  pub start_value: &'a V,
  /// The end value.
  pub end_value: &'a V,
}

/// A parameter segment with normalized interpolation progress.
///
/// # Fields
///
/// * `segment_index` - The one-based segment index.
/// * `start_value` - The value at the start of the segment.
/// * `end_value` - The value at the end of the segment.
/// * `progress` - The elapsed fraction of the segment in `[0.0, 1.0]`.
pub struct SampledParameterSegment<'a, V> {
  /// The one-based segment index.
  pub segment_index: usize,
  /// The value at the start of the segment.
  pub start_value: &'a V,
  /// The value at the end of the segment.
  pub end_value: &'a V,
  /// The elapsed fraction of the segment in `[0.0, 1.0]`.
  pub progress: f64,
}

/// A validation failure when constructing a strict parameter track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterTrackValidationError {
  /// A frame lies beyond the track duration.
  TimestampExceedsDuration,
  /// Two frames define the same timestamp.
  DuplicateTimestamp(Duration),
  /// The track has no frames or a frame has no parameters.
  EmptyTrack,
}

impl fmt::Display for ParameterTrackValidationError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::TimestampExceedsDuration => ParameterTrackError.fmt(formatter),
      Self::DuplicateTimestamp(time) => write!(formatter, "duplicate keyframe timestamp {time:?}"),
      Self::EmptyTrack => {
        formatter.write_str("strict tracks require non-empty parameter keyframes")
      }
    }
  }
}

impl std::error::Error for ParameterTrackValidationError {}

/// An invalid parameter keyframe timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub struct ParameterTrackError;

impl fmt::Display for ParameterTrackError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    formatter.write_str("keyframe timestamp exceeds animation duration")
  }
}

impl std::error::Error for ParameterTrackError {}

#[allow(dead_code)]
impl<V: Clone> ParameterTrack<V> {
  /// Sort keyframes, keep the first duplicate timestamp, and close uncovered boundary nodes.
  ///
  /// Missing nodes between two explicit values remain one continuous segment. Nodes before
  /// the first or after the last explicit value repeat that boundary value.
  ///
  /// # Errors
  ///
  /// Return [`ParameterTrackError`] if any timestamp exceeds `duration`.
  pub fn new(
    duration: Duration,
    mut frames: Vec<ParameterKeyframe<V>>,
  ) -> Result<Self, ParameterTrackError> {
    if frames.iter().any(|frame| frame.timestamp > duration) {
      return Err(ParameterTrackError);
    }
    frames.sort_by_key(|frame| frame.timestamp);
    frames.dedup_by_key(|frame| frame.timestamp);
    Ok(Self::from_sorted_frames(frames))
  }

  fn from_sorted_frames(mut frames: Vec<ParameterKeyframe<V>>) -> Self {
    let mut parameters: BTreeMap<String, Vec<(Duration, V)>> = BTreeMap::new();
    for frame in &frames {
      for (key, value) in &frame.values {
        parameters
          .entry(key.clone())
          .or_default()
          .push((frame.timestamp, value.clone()));
      }
    }
    let mut explicit_bounds = BTreeMap::new();
    for (key, nodes) in &mut parameters {
      // Only the original explicit boundaries determine which global nodes need padding.
      let explicit_count = nodes.len();
      let (first_time, first_value) = nodes[0].clone();
      let (last_time, last_value) = nodes[nodes.len() - 1].clone();
      for frame in &mut frames {
        let boundary = if frame.timestamp < first_time {
          Some(&first_value)
        } else if frame.timestamp > last_time {
          Some(&last_value)
        } else {
          None
        };
        if let Some(value) = boundary {
          frame.values.insert(key.clone(), value.clone());
          nodes.push((frame.timestamp, value.clone()));
        }
      }
      nodes.sort_by_key(|(timestamp, _)| *timestamp);
      let first = nodes.partition_point(|(timestamp, _)| *timestamp < first_time);
      explicit_bounds.insert(key.clone(), (first, first + explicit_count - 1));
    }
    Self {
      frames,
      parameters,
      explicit_bounds,
    }
  }

  /// Build a track with one non-empty keyframe per timestamp.
  ///
  /// # Errors
  ///
  /// Return [`ParameterTrackValidationError`] for empty input or frames, duplicate timestamps,
  /// or timestamps past the duration.
  pub fn new_strict(
    duration: Duration,
    mut frames: Vec<ParameterKeyframe<V>>,
  ) -> Result<Self, ParameterTrackValidationError> {
    if frames.is_empty() || frames.iter().any(|frame| frame.values.is_empty()) {
      return Err(ParameterTrackValidationError::EmptyTrack);
    }
    frames.sort_by_key(|frame| frame.timestamp);
    if frames
      .last()
      .is_some_and(|frame| frame.timestamp > duration)
    {
      return Err(ParameterTrackValidationError::TimestampExceedsDuration);
    }
    if let Some(pair) = frames
      .windows(2)
      .find(|pair| pair[0].timestamp == pair[1].timestamp)
    {
      return Err(ParameterTrackValidationError::DuplicateTimestamp(
        pair[0].timestamp,
      ));
    }
    Ok(Self::from_sorted_frames(frames))
  }

  /// Sample the clamped interpolation progress for a named parameter.
  ///
  /// Return zero progress for constant parameters and before the first node, one after the
  /// last node, or `None` for a missing parameter.
  pub fn sample_segment(
    &self,
    key: &str,
    time: Duration,
  ) -> Option<SampledParameterSegment<'_, V>> {
    let nodes = self.parameters.get(key)?;
    let &(first, last) = self.explicit_bounds.get(key)?;
    if first == last {
      return Some(SampledParameterSegment {
        segment_index: 1,
        start_value: &nodes[first].1,
        end_value: &nodes[first].1,
        progress: 0.0,
      });
    }
    let index = nodes
      .partition_point(|(timestamp, _)| *timestamp < time)
      .saturating_sub(1)
      .clamp(first, last - 1);
    let (start_time, start_value) = &nodes[index];
    let (end_time, end_value) = &nodes[index + 1];
    let elapsed = time.saturating_sub(*start_time);
    let span = *end_time - *start_time;
    let progress = (elapsed.as_secs_f64() / span.as_secs_f64()).clamp(0.0, 1.0);
    Some(SampledParameterSegment {
      segment_index: index + 1,
      start_value,
      end_value,
      progress,
    })
  }

  /// Return the sorted, deduplicated keyframes with boundary values filled in.
  pub fn frames(&self) -> &[ParameterKeyframe<V>] {
    &self.frames
  }

  /// Iterate over parameter names in deterministic order.
  pub fn keys(&self) -> impl Iterator<Item = &str> {
    self.parameters.keys().map(String::as_str)
  }

  /// Locate a parameter segment, retaining endpoint values outside the defined track.
  pub fn segment(&self, key: &str, time: Duration) -> Option<ParameterSegment<'_, V>> {
    let nodes = self.parameters.get(key)?;
    let index = nodes
      .partition_point(|(timestamp, _)| *timestamp < time)
      .saturating_sub(1)
      .min(nodes.len().saturating_sub(2));
    let (start_time, start_value) = &nodes[index];
    let (end_time, end_value) = &nodes[(index + 1).min(nodes.len() - 1)];
    Some(ParameterSegment {
      index: index + 1,
      start_time: *start_time,
      end_time: *end_time,
      start_value,
      end_value,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn sparse_tracks_close_boundaries_without_splitting_internal_segments() {
    let frame = |timestamp, values: &[(&str, i32)]| ParameterKeyframe {
      timestamp: Duration::from_secs(timestamp),
      values: values
        .iter()
        .map(|(key, value)| ((*key).into(), *value))
        .collect(),
    };
    let track = ParameterTrack::new(
      Duration::from_secs(3),
      vec![
        frame(2, &[("a", 2), ("b", 1)]),
        frame(0, &[("b", 3)]),
        frame(1, &[("a", 1), ("c", 4)]),
        frame(3, &[]),
        frame(1, &[("a", 99), ("discarded", 1)]),
      ],
    )
    .unwrap();
    assert_eq!(track.frames().len(), 4);
    assert_eq!(track.frames()[0].values["a"], 1);
    assert!(!track.frames()[1].values.contains_key("b"));
    assert!(!track.keys().any(|key| key == "discarded"));
    let segment = track.segment("b", Duration::from_secs(1)).unwrap();
    assert_eq!(
      (segment.index, segment.start_time, segment.end_time),
      (1, Duration::ZERO, Duration::from_secs(2))
    );
    assert_eq!((*segment.start_value, *segment.end_value), (3, 1));
    let segment = track.segment("c", Duration::from_millis(2500)).unwrap();
    assert_eq!(segment.index, 3);
    assert_eq!((*segment.start_value, *segment.end_value), (4, 4));
    assert!(track.segment("missing", Duration::ZERO).is_none());
    assert!(ParameterTrack::new(Duration::ZERO, vec![frame(1, &[])]).is_err());
    assert!(
      ParameterTrack::<i32>::new(Duration::ZERO, vec![])
        .unwrap()
        .keys()
        .next()
        .is_none()
    );
  }
}
