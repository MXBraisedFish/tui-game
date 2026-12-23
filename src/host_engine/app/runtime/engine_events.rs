//! Completion routing, profile reconciliation, and context-aware failure logging.

use super::*;
use crate::host_engine::services::{ExportAsyncEvent, GameSaveCapabilities};

/// The runtime engine events representation used by this module.
///
/// # Fields
///
/// * `package` - The ordered package retained by this owner.
/// * `export` - The ordered export retained by this owner.
pub(super) struct RuntimeEngineEvents {
  /// The ordered package retained by this owner.
  pub package: Vec<PackageEvent>,
  /// The ordered export retained by this owner.
  pub export: Vec<ExportAsyncEvent>,
}

/// Drain and return the queued engine events.
///
/// # Arguments
///
/// * `services` - The application services supplied by the lifecycle phase.
/// * `lua_events` - The Lua events.
/// * `frame` - The composed terminal-cell frame.
/// * `export` - Archive export awaiting a terminal event.
pub(super) fn drain_engine_events(
  services: &mut EngineServices,
  lua_events: &mut LuaEventBroker,
  frame: u64,
  export: Option<TaskId>,
) -> RuntimeEngineEvents {
  let mut package_events = Vec::new();
  let mut export_events = Vec::new();

  for event in services.engine_events.drain() {
    let routed = event
      .lua_routable()
      .map(|routable| lua_events.route_service_event(frame, routable));
    if let Some(Err(error)) = routed {
      match error {
        LuaEnqueueError::StaleTaskCompletion(_) => {}
        error => services.log.warn_message(
          LogSource::Lua,
          HostLogMessage::new(
            "log_info.fallback.activated",
            "{domain} entered fallback mode: {reason}",
          )
          .param("domain", "lua-event-router")
          .param("reason", format!("{error:?}")),
        ),
      }
    }
    match event {
      EngineEvent::CommittedText(event) => services.input.queue_committed_text(event),
      EngineEvent::InputKey(event) => services.input.queue_key_event(event, &mut services.log),
      EngineEvent::System(event) => services.input.queue_system_event(event, &mut services.log),
      EngineEvent::Package(event) => {
        let Some(event) = services
          .package
          .handle_async_event(event, &mut services.log)
        else {
          continue;
        };
        if matches!(event, PackageEvent::ScanFinished { .. }) {
          synchronize_key_bindings_profile(services, true);
          reconcile_game_save_profile(services);
        }
        if matches!(event, PackageEvent::WatchChanged { .. }) {
          let _ = services.package.request_rescan(&services.async_runtime);
        }
        package_events.push(event);
      }
      EngineEvent::Export(event) => export_events.push(event),
      EngineEvent::Image(event) => {
        if services.package_previews.handle_image_event(&event) {
          services.layers.request_render();
        }
      }
      EngineEvent::File(_) | EngineEvent::Time(_) => {}
      EngineEvent::Task(status) => {
        use tg_service_async::TaskStatusEvent::*;
        use tg_service_lua::LuaAsyncErrorCode as Code;
        let (id, code) = match &status {
          Finished { id } => (*id, Code::Internal),
          Failed { id, .. } | Panicked { id } => (*id, Code::Internal),
          Expired { id } => (*id, Code::Busy),
          Cancelled { id } => (*id, Code::Cancelled),
        };
        if !matches!(status, Finished { .. }) {
          services.package.scan_aborted(id);
          services.package_previews.handle_task_aborted(id);
          let reason = format!("{status:?}");
          // A scheduler rejection or panic can preempt the service completion.
          if export == Some(id) && !export_events.iter().any(|event|matches!(event,ExportAsyncEvent::Failed{task_id,..}|ExportAsyncEvent::Finished{task_id,..} if *task_id==id)) {
            export_events.push(ExportAsyncEvent::Failed {task_id:id,error:reason.clone()});
          }
          let message = match status {
            Expired { .. } => {
              HostLogMessage::new("log_info.async.task_expired", "Task {id} expired.")
            }
            Panicked { .. } => {
              HostLogMessage::new("log_info.async.worker_panic", "Worker panic in task {id}.")
            }
            _ => HostLogMessage::new("log_info.async.task_failed", "Task {id} failed: {reason}")
              .param("reason", reason),
          };
          if !matches!(status, Cancelled { .. }) {
            services
              .log
              .warn_message(LogSource::Engine, message.param("id", id.0.to_string()));
          }
        }
        if let Err(error) = lua_events.fail_task(id, code) {
          log_lua_enqueue_error(services, error);
        }
      }
      EngineEvent::Log { source, message } => {
        services
          .log
          .warn_operation_failed(source, "async_task", "engine_event", message);
      }
    }
  }

  services.package.poll_rescan(&services.async_runtime);
  RuntimeEngineEvents {
    package: package_events,
    export: export_events,
  }
}

/// Report unavailable saves without changing the profile.
pub(super) fn reconcile_game_save_profile(services: &mut EngineServices) {
  let games = services
    .package
    .games()
    .into_iter()
    .filter_map(|package| {
      let game = package.game.as_ref()?;
      Some(GameSaveCapabilities {
        package_id: package.id.clone(),
        save_enabled: game.save,
        score_enabled: game.score.as_ref().is_some_and(|score| score.enabled),
      })
    })
    .collect::<Vec<_>>();
  if services.storage.continue_package_id().is_some()
    && !services.storage.continue_available(&games)
  {
    services.log.warn_message(
      LogSource::Storage,
      HostLogMessage::new(
        "log_info.storage.save_preserved",
        "Continuation is unavailable. The save was preserved.",
      ),
    );
  }
}
