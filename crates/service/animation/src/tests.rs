//! Regression checks for animation behavior and relevant failure paths.

use std::{collections::HashMap, str::FromStr, sync::Arc, time::Duration};

use super::*;

fn float_tween(from: f64, to: f64, milliseconds: u64) -> AnimationSource {
  AnimationSource::Tween(Arc::new(TweenDefinition {
    from: AnimationValue::Float(from),
    to: AnimationValue::Float(to),
    duration: Duration::from_millis(milliseconds),
    easing: AnimationEasing::Linear,
    interpolation: AnimationInterpolation::Linear,
  }))
}

fn value_binding(id: AnimationValueId, initial: f64) -> AnimationBinding {
  AnimationBinding {
    track: 0,
    target: AnimationTarget::Value(id),
    property: AnimationProperty::Value,
    initial_value: AnimationValue::Float(initial),
  }
}

fn float(value: Option<&AnimationValue>) -> f64 {
  match value {
    Some(AnimationValue::Float(value)) => *value,
    other => panic!("expected float, got {other:?}"),
  }
}

#[test]
fn tween_updates_and_commits_a_standalone_value() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 1_000),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(500));
  assert_eq!(float(service.value(&pool, value)), 5.0);
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(500));
  assert_eq!(float(service.value(&pool, value)), 10.0);
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Finished));
}

#[test]
fn delay_and_clock_select_only_the_matching_playback() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let ui_value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let game_value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let delayed = AnimationPlaybackOptions {
    delay: Duration::from_millis(200),
    ..AnimationPlaybackOptions::default()
  };
  service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(ui_value, 0.0)],
      delayed,
    )
    .unwrap();
  service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(game_value, 0.0)],
      AnimationPlaybackOptions {
        clock: AnimationClock::Game,
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(150));
  assert_eq!(float(service.value(&pool, ui_value)), 0.0);
  assert_eq!(float(service.value(&pool, game_value)), 0.0);
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  assert_eq!(float(service.value(&pool, ui_value)), 5.0);
  service.update(&mut pool, AnimationClock::Game, Duration::from_millis(50));
  assert_eq!(float(service.value(&pool, game_value)), 5.0);
}

#[test]
fn ping_pong_repeat_returns_to_the_start_value() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 1.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        repeat: AnimationRepeatOptions {
          mode: AnimationRepeatMode::PingPong,
          count: AnimationRepeatCount::Finite(2),
        },
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(200));
  assert_eq!(float(service.value(&pool, value)), 0.0);
  assert_eq!(service.completed_cycles(&pool, handle), Some(2));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Finished));
}

#[test]
fn restart_repeat_samples_the_next_cycle_start_at_the_boundary() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 1.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        repeat: AnimationRepeatOptions {
          mode: AnimationRepeatMode::Restart,
          count: AnimationRepeatCount::Finite(2),
        },
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  assert_eq!(float(service.value(&pool, value)), 0.0);
  assert_eq!(service.completed_cycles(&pool, handle), Some(1));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
}

#[test]
fn cancel_commits_current_value_and_reset_restores_initial_value() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(2.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(2.0, 12.0, 1_000),
      vec![value_binding(value, 2.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(400));
  service.cancel(&mut pool, handle).unwrap();
  assert_eq!(float(service.value(&pool, value)), 6.0);
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Cancelled));
  service.reset(&mut pool, handle).unwrap();
  assert_eq!(float(service.value(&pool, value)), 2.0);
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Idle));
}

#[test]
fn restore_end_mode_removes_the_override_without_changing_base() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(3.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(3.0, 9.0, 100),
      vec![value_binding(value, 3.0)],
      AnimationPlaybackOptions {
        end_mode: AnimationEndMode::Restore,
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.finish(&mut pool, handle).unwrap();
  assert_eq!(float(service.value(&pool, value)), 3.0);
}

#[test]
fn controls_report_invalid_state_and_generation_ids_reject_stale_handles() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let options = AnimationPlaybackOptions {
    auto_play: false,
    ..AnimationPlaybackOptions::default()
  };
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 1.0, 100),
      vec![value_binding(value, 0.0)],
      options.clone(),
    )
    .unwrap();

  assert!(matches!(
    service.pause(&mut pool, handle),
    Err(AnimationError::InvalidPlaybackState { .. })
  ));
  service.start(&mut pool, handle).unwrap();
  service.pause(&mut pool, handle).unwrap();
  service.resume(&mut pool, handle).unwrap();
  service.remove(&mut pool, handle).unwrap();
  assert_eq!(service.state(&pool, handle), None);

  let replacement = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 1.0, 100),
      vec![value_binding(value, 0.0)],
      options,
    )
    .unwrap();
  assert_eq!(handle.id().index(), replacement.id().index());
  assert_ne!(handle.id().generation(), replacement.id().generation());
}

#[test]
fn markers_events_and_callbacks_preserve_occurrence_order() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let clip = AnimationClip {
    duration: Duration::from_millis(100),
    tracks: vec![AnimationTrack {
      property: AnimationProperty::Value,
      keyframes: vec![
        AnimationKeyframe {
          at: Duration::ZERO,
          value: AnimationValue::Float(0.0),
          easing: AnimationEasing::Linear,
          interpolation: AnimationInterpolation::Linear,
        },
        AnimationKeyframe {
          at: Duration::from_millis(100),
          value: AnimationValue::Float(1.0),
          easing: AnimationEasing::Linear,
          interpolation: AnimationInterpolation::Linear,
        },
      ],
    }],
    markers: vec![AnimationMarker {
      at: Duration::from_millis(50),
      name: "middle".into(),
    }],
  };
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      AnimationSource::Clip(Arc::new(clip)),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        emit_events: true,
        callback: Some(AnimationCallbackId(7)),
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  let kinds = service
    .take_events(&mut pool, handle)
    .into_iter()
    .map(|event| event.kind)
    .collect::<Vec<_>>();
  assert_eq!(
    kinds,
    vec![
      AnimationEventKind::Started,
      AnimationEventKind::Marker {
        name: "middle".into()
      },
      AnimationEventKind::Finished,
    ]
  );
  let callbacks = service.take_callback_requests(&mut pool);
  assert_eq!(callbacks.len(), 3);
  assert!(
    callbacks
      .iter()
      .all(|request| request.callback == AnimationCallbackId(7))
  );
}

#[test]
fn owner_cleanup_removes_only_owned_playbacks() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let first = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let second = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let first_handle = service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(1)),
      float_tween(0.0, 1.0, 100),
      vec![value_binding(first, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();
  let second_handle = service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(2)),
      float_tween(0.0, 1.0, 100),
      vec![value_binding(second, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.clear_owner(&mut pool, AnimationOwner::UiPool(UiPoolId(1)));
  assert_eq!(service.state(&pool, first_handle), None);
  assert!(service.state(&pool, second_handle).is_some());
}

#[test]
fn character_frames_normalize_newlines_and_allow_different_dimensions() {
  let clip = AnimationClip::character_frames_from_text(vec![
    (Duration::from_millis(80), "我\r\nA".into()),
    (Duration::from_millis(120), "🙂 wide\rsecond\nthird".into()),
  ])
  .unwrap();
  assert_eq!(clip.duration, Duration::from_millis(200));
  let AnimationValue::CharacterFrame(lines) = &clip.tracks[0].keyframes[0].value else {
    panic!("expected character frame")
  };
  assert_eq!(&**lines, &["我".to_string(), "A".to_string()]);
  assert_eq!(
    CharacterFrame::from_text(Duration::from_millis(1), "我A").display_size(),
    (3, 1)
  );

  let too_wide = CharacterFrame::from_text(Duration::from_millis(1), "x".repeat(513));
  assert!(matches!(
    AnimationClip::character_frames(vec![too_wide]),
    Err(AnimationError::CharacterFrameTooLarge { .. })
  ));
}

#[test]
fn character_frames_use_step_sampling_and_replace_the_whole_frame() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let initial = AnimationValue::CharacterFrame(Arc::from(["old".to_string()]));
  let value = service.create_value(&mut pool, initial.clone());
  let clip = AnimationClip::character_frames_from_text(vec![
    (Duration::from_millis(100), "long\nframe".into()),
    (Duration::from_millis(100), "短".into()),
  ])
  .unwrap();
  service
    .play(
      &mut pool,
      AnimationOwner::Host,
      AnimationSource::Clip(Arc::new(clip)),
      vec![AnimationBinding {
        track: 0,
        target: AnimationTarget::Value(value),
        property: AnimationProperty::Value,
        initial_value: initial,
      }],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  let Some(AnimationValue::CharacterFrame(lines)) = service.value(&pool, value) else {
    panic!("expected frame")
  };
  assert_eq!(&**lines, &["短".to_string()]);
}

#[test]
fn effect_parameters_are_animatable_without_per_cell_tweens() {
  let animation = AnimationService::new();
  let effects = CharacterEffectService::new();
  let mut pool = AnimationObjects::new();
  let effect = effects.create(
    &mut pool,
    HashMap::from([(EffectParameterId::PHASE, AnimationValue::Float(0.0))]),
  );
  let handle = animation
    .play(
      &mut pool,
      AnimationOwner::Object(AnimationTarget::Effect(effect)),
      float_tween(0.0, 1.0, 100),
      vec![AnimationBinding {
        track: 0,
        target: AnimationTarget::Effect(effect),
        property: AnimationProperty::EffectPhase,
        initial_value: AnimationValue::Float(0.0),
      }],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  animation.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(
    float(effects.parameter(&pool, effect, EffectParameterId::PHASE)),
    0.5
  );
  assert!(effects.remove(&mut pool, effect));
  assert_eq!(animation.state(&pool, handle), None);
}

#[derive(Default)]
struct RecordingRouter(Vec<AnimationWrite>);

impl AnimationTargetRouter for RecordingRouter {
  fn apply(&mut self, write: &AnimationWrite) -> Result<(), AnimationError> {
    self.0.push(write.clone());
    Ok(())
  }
}

struct MissingTargetRouter;

impl AnimationTargetRouter for MissingTargetRouter {
  fn apply(&mut self, write: &AnimationWrite) -> Result<(), AnimationError> {
    Err(AnimationError::TargetNotFound(write.target))
  }
}

#[test]
fn external_targets_are_applied_only_through_the_router() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let target = AnimationTarget::Ui(UiObjectRef {
    pool: UiPoolId(4),
    kind: UiObjectKind::ProgressBar,
    id: 9,
  });
  service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(4)),
      float_tween(0.0, 1.0, 100),
      vec![AnimationBinding {
        track: 0,
        target,
        property: AnimationProperty::Progress,
        initial_value: AnimationValue::Float(0.0),
      }],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();
  let mut router = RecordingRouter::default();
  service
    .update_and_apply(
      &mut pool,
      AnimationClock::Ui,
      Duration::from_millis(50),
      &mut router,
    )
    .unwrap();
  assert_eq!(router.0.len(), 1);
  assert_eq!(router.0[0].target, target);
  assert_eq!(router.0[0].operation, AnimationWriteOperation::Override);
}

#[test]
fn missing_external_target_cancels_its_animation() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let target = AnimationTarget::Ui(UiObjectRef {
    pool: UiPoolId(4),
    kind: UiObjectKind::ProgressBar,
    id: 9,
  });
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(4)),
      float_tween(0.0, 1.0, 100),
      vec![AnimationBinding {
        track: 0,
        target,
        property: AnimationProperty::Progress,
        initial_value: AnimationValue::Float(0.0),
      }],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  let error = service
    .update_and_apply(
      &mut pool,
      AnimationClock::Ui,
      Duration::from_millis(50),
      &mut MissingTargetRouter,
    )
    .unwrap_err();
  assert_eq!(error, AnimationError::TargetNotFound(target));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Cancelled));
}

#[test]
fn colors_interpolate_in_rgb_and_discrete_values_require_step() {
  let from = AnimationValue::Color(AnimationColor::rgb(0, 10, 20));
  let to = AnimationValue::Color(AnimationColor::rgb(100, 110, 120));
  assert_eq!(
    from
      .interpolate(&to, 0.5, AnimationInterpolation::Linear)
      .unwrap(),
    AnimationValue::Color(AnimationColor::rgb(50, 60, 70))
  );
  assert!(matches!(
    AnimationValue::Text("a".into()).interpolate(
      &AnimationValue::Text("b".into()),
      0.5,
      AnimationInterpolation::Linear
    ),
    Err(AnimationError::DiscreteInterpolationRequired(_))
  ));
}

#[test]
fn property_names_support_stable_aliases() {
  assert_eq!(
    AnimationProperty::from_str("style.foreground").unwrap(),
    AnimationProperty::Foreground
  );
  assert_eq!(
    AnimationProperty::from_str("text.visible_graphemes").unwrap(),
    AnimationProperty::VisibleGraphemes
  );
  assert!(AnimationProperty::from_str("future.magic").is_err());
}

#[test]
fn back_easing_can_overshoot_continuous_values() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let source = AnimationSource::Tween(Arc::new(TweenDefinition {
    from: AnimationValue::Float(0.0),
    to: AnimationValue::Float(10.0),
    duration: Duration::from_millis(100),
    easing: AnimationEasing::OutBack,
    interpolation: AnimationInterpolation::Linear,
  }));
  service
    .play(
      &mut pool,
      AnimationOwner::Host,
      source,
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(70));
  assert!(float(service.value(&pool, value)) > 10.0);
}

#[test]
fn step_values_switch_only_at_the_timeline_boundary() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Text("before".into()));
  let source = AnimationSource::Tween(Arc::new(TweenDefinition {
    from: AnimationValue::Text("before".into()),
    to: AnimationValue::Text("after".into()),
    duration: Duration::from_millis(100),
    easing: AnimationEasing::OutBack,
    interpolation: AnimationInterpolation::Step,
  }));
  service
    .play(
      &mut pool,
      AnimationOwner::Host,
      source,
      vec![AnimationBinding {
        track: 0,
        target: AnimationTarget::Value(value),
        property: AnimationProperty::Value,
        initial_value: AnimationValue::Text("before".into()),
      }],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(70));
  assert_eq!(
    service.value(&pool, value),
    Some(&AnimationValue::Text("before".into()))
  );
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(30));
  assert_eq!(
    service.value(&pool, value),
    Some(&AnimationValue::Text("after".into()))
  );
}

#[test]
fn ping_pong_markers_follow_the_current_playback_direction() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let clip = AnimationClip {
    duration: Duration::from_millis(100),
    tracks: vec![AnimationTrack {
      property: AnimationProperty::Value,
      keyframes: vec![
        AnimationKeyframe {
          at: Duration::ZERO,
          value: AnimationValue::Float(0.0),
          easing: AnimationEasing::Linear,
          interpolation: AnimationInterpolation::Linear,
        },
        AnimationKeyframe {
          at: Duration::from_millis(100),
          value: AnimationValue::Float(1.0),
          easing: AnimationEasing::Linear,
          interpolation: AnimationInterpolation::Linear,
        },
      ],
    }],
    markers: vec![
      AnimationMarker {
        at: Duration::from_millis(25),
        name: "first".into(),
      },
      AnimationMarker {
        at: Duration::from_millis(75),
        name: "second".into(),
      },
    ],
  };
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      AnimationSource::Clip(Arc::new(clip)),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        repeat: AnimationRepeatOptions {
          mode: AnimationRepeatMode::PingPong,
          count: AnimationRepeatCount::Finite(2),
        },
        emit_events: true,
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(200));
  let markers = service
    .take_events(&mut pool, handle)
    .into_iter()
    .filter_map(|event| match event.kind {
      AnimationEventKind::Marker { name } => Some(name),
      _ => None,
    })
    .collect::<Vec<_>>();
  assert_eq!(markers, ["first", "second", "second", "first"]);
}

#[test]
fn clip_samples_multiple_tracks_into_separate_writes() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let target = AnimationTarget::Ui(UiObjectRef {
    pool: UiPoolId(2),
    kind: UiObjectKind::Other,
    id: 3,
  });
  let clip = AnimationClip {
    duration: Duration::from_millis(100),
    tracks: vec![
      AnimationTrack {
        property: AnimationProperty::OffsetX,
        keyframes: vec![
          AnimationKeyframe {
            at: Duration::ZERO,
            value: AnimationValue::Float(-4.0),
            easing: AnimationEasing::Linear,
            interpolation: AnimationInterpolation::Linear,
          },
          AnimationKeyframe {
            at: Duration::from_millis(100),
            value: AnimationValue::Float(0.0),
            easing: AnimationEasing::Linear,
            interpolation: AnimationInterpolation::Linear,
          },
        ],
      },
      AnimationTrack {
        property: AnimationProperty::Foreground,
        keyframes: vec![
          AnimationKeyframe {
            at: Duration::ZERO,
            value: AnimationValue::Color(AnimationColor::rgb(0, 0, 0)),
            easing: AnimationEasing::Linear,
            interpolation: AnimationInterpolation::Linear,
          },
          AnimationKeyframe {
            at: Duration::from_millis(100),
            value: AnimationValue::Color(AnimationColor::rgb(100, 120, 140)),
            easing: AnimationEasing::Linear,
            interpolation: AnimationInterpolation::Linear,
          },
        ],
      },
    ],
    markers: Vec::new(),
  };
  service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(2)),
      AnimationSource::Clip(Arc::new(clip)),
      vec![
        AnimationBinding {
          track: 0,
          target,
          property: AnimationProperty::OffsetX,
          initial_value: AnimationValue::Float(-4.0),
        },
        AnimationBinding {
          track: 1,
          target,
          property: AnimationProperty::Foreground,
          initial_value: AnimationValue::Color(AnimationColor::rgb(0, 0, 0)),
        },
      ],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  let update = service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(update.writes.len(), 2);
  assert_eq!(update.writes[0].value, Some(AnimationValue::Float(-2.0)));
  assert_eq!(
    update.writes[1].value,
    Some(AnimationValue::Color(AnimationColor::rgb(50, 60, 70)))
  );
}

#[test]
fn unsupported_target_property_is_rejected_before_playback() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let result = service.play(
    &mut pool,
    AnimationOwner::Host,
    float_tween(0.0, 1.0, 100),
    vec![AnimationBinding {
      track: 0,
      target: AnimationTarget::Ui(UiObjectRef {
        pool: UiPoolId(1),
        kind: UiObjectKind::TextInput,
        id: 1,
      }),
      property: AnimationProperty::Progress,
      initial_value: AnimationValue::Float(0.0),
    }],
    AnimationPlaybackOptions::default(),
  );
  assert!(matches!(
    result,
    Err(AnimationError::PropertyNotSupported { .. })
  ));
}

#[test]
fn changing_base_value_during_restore_animation_keeps_the_override_layer() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        end_mode: AnimationEndMode::Restore,
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  service
    .set_value(&mut pool, value, AnimationValue::Float(20.0))
    .unwrap();
  assert_eq!(float(service.value(&pool, value)), 5.0);
  service.finish(&mut pool, handle).unwrap();
  assert_eq!(float(service.value(&pool, value)), 20.0);
}

#[test]
fn playback_speed_changes_only_future_time_advancement() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(25));
  assert_eq!(float(service.value(&pool, value)), 2.5);
  assert!(service.set_speed(&mut pool, handle, 2.0));
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(25));
  assert!((float(service.value(&pool, value)) - 7.5).abs() < f64::EPSILON * 8.0);
  assert!(!service.set_speed(&mut pool, handle, 0.0));
}

fn float_keyframe(at_ms: u64, value: f64, easing: AnimationEasing) -> AnimationKeyframe {
  AnimationKeyframe {
    at: Duration::from_millis(at_ms),
    value: AnimationValue::Float(value),
    easing,
    interpolation: AnimationInterpolation::Linear,
  }
}

fn float_clip_source(
  duration_ms: u64,
  keyframes: Vec<AnimationKeyframe>,
  markers: Vec<AnimationMarker>,
) -> AnimationSource {
  AnimationSource::Clip(Arc::new(AnimationClip {
    duration: Duration::from_millis(duration_ms),
    tracks: vec![AnimationTrack {
      property: AnimationProperty::Value,
      keyframes,
    }],
    markers,
  }))
}

fn eased_tween(from: f64, to: f64, milliseconds: u64, easing: AnimationEasing) -> AnimationSource {
  AnimationSource::Tween(Arc::new(TweenDefinition {
    from: AnimationValue::Float(from),
    to: AnimationValue::Float(to),
    duration: Duration::from_millis(milliseconds),
    easing,
    interpolation: AnimationInterpolation::Linear,
  }))
}

fn assert_close(actual: f64, expected: f64) {
  assert!(
    (actual - expected).abs() < 1e-9,
    "expected {expected}, got {actual}"
  );
}

#[test]
fn empty_clip_tracks_empty_keyframes_and_out_of_range_markers_are_rejected() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let bindings = vec![value_binding(value, 0.0)];
  let options = AnimationPlaybackOptions::default();

  let empty_tracks = AnimationSource::Clip(Arc::new(AnimationClip {
    duration: Duration::from_millis(100),
    tracks: Vec::new(),
    markers: Vec::new(),
  }));
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      empty_tracks,
      bindings.clone(),
      options.clone(),
    ),
    Err(AnimationError::InvalidDuration)
  ));

  let empty_keyframes = AnimationSource::Clip(Arc::new(AnimationClip {
    duration: Duration::from_millis(100),
    tracks: vec![AnimationTrack {
      property: AnimationProperty::Value,
      keyframes: Vec::new(),
    }],
    markers: Vec::new(),
  }));
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      empty_keyframes,
      bindings.clone(),
      options.clone(),
    ),
    Err(AnimationError::InvalidKeyframes(0))
  ));

  let equal_timestamps = float_clip_source(
    100,
    vec![
      float_keyframe(50, 1.0, AnimationEasing::Linear),
      float_keyframe(50, 2.0, AnimationEasing::Linear),
    ],
    Vec::new(),
  );
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      equal_timestamps,
      bindings.clone(),
      options.clone(),
    ),
    Err(AnimationError::InvalidKeyframes(0))
  ));

  let late_marker = float_clip_source(
    100,
    vec![
      float_keyframe(0, 0.0, AnimationEasing::Linear),
      float_keyframe(100, 1.0, AnimationEasing::Linear),
    ],
    vec![AnimationMarker {
      at: Duration::from_millis(101),
      name: "late".to_string(),
    }],
  );
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      late_marker,
      bindings,
      options,
    ),
    Err(AnimationError::InvalidDuration)
  ));
  assert_eq!(pool.animation_count(), 0);
}

#[test]
fn zero_duration_sources_and_zero_repeat_count_are_rejected() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let bindings = vec![value_binding(value, 0.0)];

  let zero_tween = AnimationSource::Tween(Arc::new(TweenDefinition {
    from: AnimationValue::Float(0.0),
    to: AnimationValue::Float(1.0),
    duration: Duration::ZERO,
    easing: AnimationEasing::Linear,
    interpolation: AnimationInterpolation::Linear,
  }));
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      zero_tween,
      bindings.clone(),
      AnimationPlaybackOptions::default(),
    ),
    Err(AnimationError::InvalidDuration)
  ));

  let zero_clip = float_clip_source(
    0,
    vec![float_keyframe(0, 0.0, AnimationEasing::Linear)],
    Vec::new(),
  );
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      zero_clip,
      bindings.clone(),
      AnimationPlaybackOptions::default(),
    ),
    Err(AnimationError::InvalidDuration)
  ));
  assert!(matches!(
    AnimationClip::character_frames(vec![CharacterFrame::from_text(Duration::ZERO, "frame")]),
    Err(AnimationError::InvalidCharacterFrames)
  ));

  let zero_repeat = AnimationPlaybackOptions {
    repeat: AnimationRepeatOptions {
      mode: AnimationRepeatMode::Restart,
      count: AnimationRepeatCount::Finite(0),
    },
    ..AnimationPlaybackOptions::default()
  };
  assert!(matches!(
    service.play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 1.0, 100),
      bindings,
      zero_repeat,
    ),
    Err(AnimationError::InvalidRepeatCount)
  ));
  assert_eq!(pool.animation_count(), 0);
}

#[test]
fn single_keyframe_track_holds_value_throughout_the_clip() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(7.0));
  let source = float_clip_source(
    100,
    vec![float_keyframe(50, 13.0, AnimationEasing::Linear)],
    Vec::new(),
  );
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      source,
      vec![value_binding(value, 7.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(40));
  assert_eq!(float(service.value(&pool, value)), 13.0);
  assert_eq!(
    service.elapsed(&pool, handle),
    Some(Duration::from_millis(40))
  );
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(60));
  assert_eq!(float(service.value(&pool, value)), 13.0);
  assert_eq!(
    service.elapsed(&pool, handle),
    Some(Duration::from_millis(100))
  );
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Finished));
}

#[test]
fn tween_midpoint_uses_selected_easing_curves() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let in_quad = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let out_cubic = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let in_out_sine = service.create_value(&mut pool, AnimationValue::Float(0.0));
  for (value, easing) in [
    (in_quad, AnimationEasing::InQuad),
    (out_cubic, AnimationEasing::OutCubic),
    (in_out_sine, AnimationEasing::InOutSine),
  ] {
    service
      .play(
        &mut pool,
        AnimationOwner::Host,
        eased_tween(0.0, 10.0, 100, easing),
        vec![value_binding(value, 0.0)],
        AnimationPlaybackOptions::default(),
      )
      .unwrap();
  }

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_close(float(service.value(&pool, in_quad)), 2.5);
  assert_close(float(service.value(&pool, out_cubic)), 8.75);
  assert_close(float(service.value(&pool, in_out_sine)), 5.0);
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(float(service.value(&pool, in_quad)), 10.0);
  assert_eq!(float(service.value(&pool, out_cubic)), 10.0);
  assert_eq!(float(service.value(&pool, in_out_sine)), 10.0);
}

#[test]
fn keyframe_segments_use_right_keyframe_easing() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let source = float_clip_source(
    200,
    vec![
      float_keyframe(0, 0.0, AnimationEasing::Linear),
      float_keyframe(100, 10.0, AnimationEasing::InQuad),
      float_keyframe(200, 20.0, AnimationEasing::OutCubic),
    ],
    Vec::new(),
  );
  service
    .play(
      &mut pool,
      AnimationOwner::Host,
      source,
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_close(float(service.value(&pool, value)), 2.5);
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_close(float(service.value(&pool, value)), 10.0);
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_close(float(service.value(&pool, value)), 18.75);
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_close(float(service.value(&pool, value)), 20.0);
}

#[test]
fn easing_curves_pin_endpoints_and_clamp_progress() {
  let curves = [
    AnimationEasing::Linear,
    AnimationEasing::InQuad,
    AnimationEasing::OutQuad,
    AnimationEasing::InOutQuad,
    AnimationEasing::InCubic,
    AnimationEasing::OutCubic,
    AnimationEasing::InOutCubic,
    AnimationEasing::OutInCubic,
    AnimationEasing::InSine,
    AnimationEasing::OutSine,
    AnimationEasing::InOutSine,
    AnimationEasing::InBack,
    AnimationEasing::OutBack,
    AnimationEasing::InOutBack,
  ];
  for easing in curves {
    assert_close(easing.sample(0.0), 0.0);
    assert_close(easing.sample(1.0), 1.0);
    assert_close(easing.sample(-0.5), easing.sample(0.0));
    assert_close(easing.sample(1.5), easing.sample(1.0));
  }
}

#[test]
fn zero_dt_update_samples_without_advancing_or_finishing() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::ZERO);
  assert_eq!(float(service.value(&pool, value)), 0.0);
  assert_eq!(service.elapsed(&pool, handle), Some(Duration::ZERO));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(float(service.value(&pool, value)), 5.0);

  let delayed = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let delayed_handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(delayed, 0.0)],
      AnimationPlaybackOptions {
        delay: Duration::from_millis(100),
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  assert_eq!(float(service.value(&pool, delayed)), 0.0);
  assert_eq!(service.elapsed(&pool, delayed_handle), Some(Duration::ZERO));
  assert_eq!(
    service.state(&pool, delayed_handle),
    Some(PlaybackState::Playing)
  );
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(float(service.value(&pool, delayed)), 5.0);
}

#[test]
fn restart_repeat_completes_finite_cycles_and_samples_mid_cycle() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        repeat: AnimationRepeatOptions {
          mode: AnimationRepeatMode::Restart,
          count: AnimationRepeatCount::Finite(2),
        },
        emit_events: true,
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();
  assert_eq!(
    service
      .take_events(&mut pool, handle)
      .into_iter()
      .map(|event| event.kind)
      .collect::<Vec<_>>(),
    [AnimationEventKind::Started]
  );

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(150));
  assert_eq!(float(service.value(&pool, value)), 5.0);
  assert_eq!(service.completed_cycles(&pool, handle), Some(1));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
  assert_eq!(
    service
      .take_events(&mut pool, handle)
      .into_iter()
      .map(|event| event.kind)
      .collect::<Vec<_>>(),
    [AnimationEventKind::Loop { completed: 1 }]
  );
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(float(service.value(&pool, value)), 10.0);
  assert_eq!(service.completed_cycles(&pool, handle), Some(2));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Finished));
  assert_eq!(
    service
      .take_events(&mut pool, handle)
      .into_iter()
      .map(|event| event.kind)
      .collect::<Vec<_>>(),
    [AnimationEventKind::Finished]
  );
}

#[test]
fn ping_pong_repeat_alternates_direction_until_finite_end() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      eased_tween(0.0, 10.0, 100, AnimationEasing::InQuad),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        repeat: AnimationRepeatOptions {
          mode: AnimationRepeatMode::PingPong,
          count: AnimationRepeatCount::Finite(3),
        },
        emit_events: true,
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();
  service.take_events(&mut pool, handle);

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(70));
  assert_close(float(service.value(&pool, value)), 4.9);
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  assert_close(float(service.value(&pool, value)), 0.9);
  assert_eq!(
    service.elapsed(&pool, handle),
    Some(Duration::from_millis(70))
  );
  assert_eq!(service.completed_cycles(&pool, handle), Some(1));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
  assert_eq!(
    service
      .take_events(&mut pool, handle)
      .into_iter()
      .map(|event| event.kind)
      .collect::<Vec<_>>(),
    [AnimationEventKind::Loop { completed: 1 }]
  );

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(30));
  assert_close(float(service.value(&pool, value)), 0.0);
  assert_eq!(service.elapsed(&pool, handle), Some(Duration::ZERO));
  assert_eq!(service.completed_cycles(&pool, handle), Some(2));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
  assert_eq!(
    service
      .take_events(&mut pool, handle)
      .into_iter()
      .map(|event| event.kind)
      .collect::<Vec<_>>(),
    [AnimationEventKind::Loop { completed: 2 }]
  );

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  assert_close(float(service.value(&pool, value)), 10.0);
  assert_eq!(service.completed_cycles(&pool, handle), Some(3));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Finished));
  assert_eq!(
    service
      .take_events(&mut pool, handle)
      .into_iter()
      .map(|event| event.kind)
      .collect::<Vec<_>>(),
    [AnimationEventKind::Finished]
  );
}

#[test]
fn infinite_repeat_keeps_running_across_large_time_steps() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 10.0, 100),
      vec![value_binding(value, 0.0)],
      AnimationPlaybackOptions {
        repeat: AnimationRepeatOptions {
          mode: AnimationRepeatMode::Restart,
          count: AnimationRepeatCount::Infinite,
        },
        ..AnimationPlaybackOptions::default()
      },
    )
    .unwrap();

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(350));
  assert_eq!(service.completed_cycles(&pool, handle), Some(3));
  assert_eq!(
    service.elapsed(&pool, handle),
    Some(Duration::from_millis(50))
  );
  assert_eq!(float(service.value(&pool, value)), 5.0);
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));

  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(1_000));
  assert_eq!(service.completed_cycles(&pool, handle), Some(13));
  assert_eq!(
    service.elapsed(&pool, handle),
    Some(Duration::from_millis(50))
  );
  assert_eq!(float(service.value(&pool, value)), 5.0);
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Playing));
}

#[test]
fn owner_cleanup_removes_all_owned_playbacks_and_reuses_released_slots() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let host_value = service.create_value(&mut pool, AnimationValue::Float(1.0));
  let first_value = service.create_value(&mut pool, AnimationValue::Float(2.0));
  let second_value = service.create_value(&mut pool, AnimationValue::Float(3.0));
  let replacement_value = service.create_value(&mut pool, AnimationValue::Float(4.0));
  let host = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(1.0, 2.0, 100),
      vec![value_binding(host_value, 1.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();
  let owned_options = AnimationPlaybackOptions {
    emit_events: true,
    callback: Some(AnimationCallbackId(1)),
    ..AnimationPlaybackOptions::default()
  };
  let first_owned = service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(7)),
      float_tween(0.0, 1.0, 100),
      vec![value_binding(first_value, 2.0)],
      owned_options.clone(),
    )
    .unwrap();
  let second_owned = service
    .play(
      &mut pool,
      AnimationOwner::UiPool(UiPoolId(7)),
      float_tween(0.0, 1.0, 100),
      vec![value_binding(second_value, 3.0)],
      owned_options,
    )
    .unwrap();
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));

  let update = service.clear_owner(&mut pool, AnimationOwner::UiPool(UiPoolId(7)));
  assert_eq!(update.writes.len(), 4);
  assert_eq!(
    update
      .writes
      .iter()
      .filter(|write| write.operation == AnimationWriteOperation::Commit)
      .count(),
    2
  );
  assert_eq!(
    update
      .writes
      .iter()
      .filter(|write| write.operation == AnimationWriteOperation::ClearOverride)
      .count(),
    2
  );
  assert_eq!(float(service.value(&pool, first_value)), 2.0);
  assert_eq!(float(service.value(&pool, second_value)), 3.0);
  assert_close(float(service.value(&pool, host_value)), 1.5);
  assert_eq!(service.state(&pool, first_owned), None);
  assert_eq!(service.state(&pool, second_owned), None);
  assert_eq!(service.state(&pool, host), Some(PlaybackState::Playing));
  assert!(service.take_events(&mut pool, first_owned).is_empty());
  assert!(service.take_events(&mut pool, second_owned).is_empty());
  assert!(service.take_callback_requests(&mut pool).is_empty());

  let replacement = service
    .play(
      &mut pool,
      AnimationOwner::Host,
      float_tween(0.0, 1.0, 100),
      vec![value_binding(replacement_value, 4.0)],
      AnimationPlaybackOptions::default(),
    )
    .unwrap();
  assert_eq!(replacement.id().index(), first_owned.id().index());
  assert_ne!(replacement.id().generation(), first_owned.id().generation());
  assert_eq!(service.state(&pool, first_owned), None);
  assert!(matches!(
    service.remove(&mut pool, first_owned),
    Err(AnimationError::StaleAnimation)
  ));
  assert!(matches!(
    service.remove(&mut pool, second_owned),
    Err(AnimationError::StaleAnimation)
  ));
  assert_eq!(
    service.state(&pool, replacement),
    Some(PlaybackState::Playing)
  );
}

#[test]
fn strict_tracks_validate_frames_and_clamp_to_explicit_parameter_bounds() {
  use ParameterTrackValidationError::{DuplicateTimestamp, EmptyTrack, TimestampExceedsDuration};
  let at = Duration::from_millis;
  let frame = |millis, values: &[(&str, i32)]| ParameterKeyframe {
    timestamp: at(millis),
    values: values
      .iter()
      .map(|&(key, value)| (key.into(), value))
      .collect(),
  };
  assert!(matches!(
    ParameterTrack::<i32>::new_strict(at(100), vec![]),
    Err(EmptyTrack)
  ));
  assert!(matches!(
    ParameterTrack::new_strict(at(100), vec![frame(20, &[])]),
    Err(EmptyTrack)
  ));
  assert!(matches!(
    ParameterTrack::new_strict(at(100), vec![frame(101, &[("x", 1)])]),
    Err(TimestampExceedsDuration)
  ));
  assert!(matches!(
    ParameterTrack::new_strict(at(100), vec![frame(20, &[("x", 1)]), frame(20, &[("x", 2)])]),
    Err(DuplicateTimestamp(timestamp)) if timestamp == at(20)
  ));

  let track = ParameterTrack::new_strict(
    at(100),
    vec![
      frame(100, &[("padding", 0)]),
      frame(25, &[("x", 2), ("constant", 9)]),
      frame(75, &[("x", 8)]),
      frame(0, &[("padding", 0)]),
    ],
  )
  .unwrap();
  let before = track.sample_segment("x", at(10)).unwrap();
  assert_eq!((*before.start_value, before.progress), (2, 0.0));
  assert_eq!(track.sample_segment("x", at(50)).unwrap().progress, 0.5);
  let after = track.sample_segment("x", at(200)).unwrap();
  assert_eq!((*after.end_value, after.progress), (8, 1.0));
  let constant = track.sample_segment("constant", at(200)).unwrap();
  assert_eq!(
    (
      *constant.start_value,
      *constant.end_value,
      constant.progress
    ),
    (9, 9, 0.0)
  );
  assert!(track.sample_segment("absent", at(0)).is_none());
  assert!(
    ParameterTrack::<i32>::new(at(100), vec![])
      .unwrap()
      .sample_segment("x", at(0))
      .is_none()
  );
}

#[test]
fn fill_modes_sample_delay_and_keep_explicit_restore() {
  let service = AnimationService::new();
  for (fill_mode, end_mode, delayed, finished) in [
    (AnimationFillMode::None, AnimationEndMode::Commit, 3.0, 10.0),
    (
      AnimationFillMode::Backwards,
      AnimationEndMode::Commit,
      0.0,
      10.0,
    ),
    (
      AnimationFillMode::Forwards,
      AnimationEndMode::Commit,
      3.0,
      10.0,
    ),
    (AnimationFillMode::Both, AnimationEndMode::Restore, 0.0, 3.0),
  ] {
    let mut pool = AnimationObjects::new();
    let id = service.create_value(&mut pool, AnimationValue::Float(3.0));
    let options = AnimationPlaybackOptions {
      delay: Duration::from_millis(100),
      end_mode,
      ..Default::default()
    }
    .with_fill_mode(fill_mode);
    service
      .play_scalar_tween(
        &mut pool,
        AnimationOwner::Host,
        id,
        [0.0, 10.0],
        Duration::from_millis(100),
        options,
      )
      .unwrap();
    service.update(&mut pool, AnimationClock::Ui, Duration::ZERO);
    assert_eq!(service.value_f64(&pool, id), Some(delayed));
    service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(200));
    assert_eq!(service.value_f64(&pool, id), Some(finished));
  }

  let mut pool = AnimationObjects::new();
  let id = service.create_value(&mut pool, AnimationValue::Float(3.0));
  let handle = service
    .play_scalar_tween(
      &mut pool,
      AnimationOwner::Host,
      id,
      [0.0, 10.0],
      Duration::from_millis(100),
      AnimationPlaybackOptions {
        delay: Duration::from_millis(100),
        ..Default::default()
      }
      .with_fill_mode(AnimationFillMode::Both),
    )
    .unwrap();
  pool.animations.get_mut(handle.id()).unwrap().direction = PlaybackDirection::Reverse;
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(1));
  assert_eq!(service.value_f64(&pool, id), Some(10.0));
}

#[test]
fn large_updates_bound_output_and_preserve_repeat_position() {
  let service = AnimationService::new();
  for (mode, count, speed, dt, duration, cycles, elapsed, value, state) in [
    (
      AnimationRepeatMode::Restart,
      AnimationRepeatCount::Infinite,
      1.0,
      100_325,
      100,
      1003,
      25,
      0.25,
      PlaybackState::Playing,
    ),
    (
      AnimationRepeatMode::PingPong,
      AnimationRepeatCount::Infinite,
      1.0,
      100_325,
      100,
      1003,
      25,
      0.75,
      PlaybackState::Playing,
    ),
    (
      AnimationRepeatMode::PingPong,
      AnimationRepeatCount::Finite(101),
      f64::MAX,
      1,
      10,
      101,
      10,
      1.0,
      PlaybackState::Finished,
    ),
    (
      AnimationRepeatMode::PingPong,
      AnimationRepeatCount::Infinite,
      2.0_f64.powi(800),
      1,
      10,
      u32::MAX,
      6,
      0.4,
      PlaybackState::Playing,
    ),
  ] {
    let mut pool = AnimationObjects::new();
    let id = service.create_value(&mut pool, AnimationValue::Float(0.0));
    let handle = service
      .play_scalar_tween(
        &mut pool,
        AnimationOwner::Host,
        id,
        [0.0, 1.0],
        Duration::from_nanos(duration),
        AnimationPlaybackOptions {
          speed,
          emit_events: true,
          repeat: AnimationRepeatOptions { mode, count },
          ..Default::default()
        },
      )
      .unwrap();
    let output = service.update(&mut pool, AnimationClock::Ui, Duration::from_nanos(dt));
    assert!(output.events.len() <= 64);
    assert!(output.writes.len() <= 131);
    assert_eq!(service.completed_cycles(&pool, handle), Some(cycles));
    assert_eq!(
      service.elapsed(&pool, handle),
      Some(Duration::from_nanos(elapsed))
    );
    assert_eq!(service.state(&pool, handle), Some(state));
    assert_close(service.value_f64(&pool, id).unwrap(), value);
  }
}

#[test]
fn active_queries_track_playing_paused_finished_and_cancelled() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let value = service.create_value(&mut pool, AnimationValue::Float(0.0));
  let handle = service
    .play_scalar_tween(
      &mut pool,
      AnimationOwner::Host,
      value,
      [0.0, 1.0],
      Duration::from_millis(100),
      Default::default(),
    )
    .unwrap();
  assert!(service.has_active(&pool, AnimationClock::Ui));
  assert!(!service.has_active(&pool, AnimationClock::Game));
  service.pause(&mut pool, handle).unwrap();
  assert!(!service.has_any_active(&pool));
  service.resume(&mut pool, handle).unwrap();
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(100));
  assert_eq!(service.state(&pool, handle), Some(PlaybackState::Finished));
  assert!(!service.has_any_active(&pool));

  let phase = service
    .play_looping_phase(
      &mut pool,
      AnimationOwner::Host,
      value,
      Duration::from_millis(100),
      Default::default(),
    )
    .unwrap();
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(225));
  assert_eq!(service.value_f64(&pool, value), Some(0.25));
  assert!(service.has_any_active(&pool));
  service.cancel(&mut pool, phase).unwrap();
  assert_eq!(service.state(&pool, phase), Some(PlaybackState::Cancelled));
  assert!(!service.has_any_active(&pool));
}

#[test]
fn typed_values_and_color_tweens_keep_their_value_kinds() {
  let service = AnimationService::new();
  let mut pool = AnimationObjects::new();
  let integer = service.create_value(&mut pool, AnimationValue::Integer(42));
  assert_eq!(service.value_i64(&pool, integer), Some(42));
  assert_eq!(service.value_f64(&pool, integer), None);
  let start = AnimationColor::rgb(0, 10, 20);
  let end = AnimationColor::rgb(100, 30, 40);
  let color = service.create_value(&mut pool, AnimationValue::Color(start));
  service
    .play_color_tween(
      &mut pool,
      AnimationOwner::Host,
      color,
      [start, end],
      Duration::from_millis(100),
      Default::default(),
    )
    .unwrap();
  service.update(&mut pool, AnimationClock::Ui, Duration::from_millis(50));
  assert_eq!(
    service.value_color(&pool, color),
    Some(AnimationColor::rgb(50, 20, 30))
  );
  assert_eq!(service.value_i64(&pool, color), None);
}
