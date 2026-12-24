//! Independent async smoke entry exercising the public API and checking its results.

use std::time::{Duration, Instant};

use tg_service_async::{
  AsyncJob, AsyncRuntime, TaskCancellation, TaskEmitter, TaskId, TaskState, TaskStatusEvent,
};

#[derive(Debug, PartialEq)]
enum Event {
  Answer(u32),
  Status(TaskStatusEvent),
}

impl From<TaskStatusEvent> for Event {
  fn from(event: TaskStatusEvent) -> Self {
    Self::Status(event)
  }
}

struct Answer;

impl AsyncJob<Event> for Answer {
  fn run(
    self: Box<Self>,
    _id: TaskId,
    events: &TaskEmitter<Event>,
    _cancellation: &TaskCancellation,
  ) -> Result<(), String> {
    events.emit(Event::Answer(42));
    Ok(())
  }
}

fn main() {
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let id = runtime.submit(Answer);
  let deadline = Instant::now() + Duration::from_secs(5);
  let mut sequenced = Vec::new();
  while sequenced.len() < 2 && Instant::now() < deadline {
    runtime.wait_until(deadline);
    sequenced.extend(runtime.poll_sequenced_events());
  }
  assert!(sequenced.windows(2).all(|pair| pair[0].0 < pair[1].0));
  let events: Vec<_> = sequenced.into_iter().map(|(_, event)| event).collect();
  assert_eq!(
    events,
    [
      Event::Answer(42),
      Event::Status(TaskStatusEvent::Finished { id })
    ]
  );
  assert_eq!(runtime.task_state(id), Some(TaskState::Finished));
  println!("async ok: {events:?}");
}
