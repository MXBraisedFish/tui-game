//! Exercise admission and compute isolation with actual retained buffers and controlled workers.
use crossbeam_channel::{Receiver, Sender, bounded};
use std::time::{Duration, Instant};
use tg_service_async::{
  AsyncJob, AsyncRuntime, BYTE_LIMIT, Rejection, TaskCancellation, TaskEmitter, TaskId, TaskLane,
  TaskStatusEvent,
};

struct Payload {
  bytes: Vec<u8>,
  lane: TaskLane,
  started: Sender<TaskId>,
  gate: Receiver<()>,
}

impl AsyncJob<TaskStatusEvent> for Payload {
  fn retained_bytes(&self) -> usize {
    self.bytes.len()
  }
  fn lane(&self) -> TaskLane {
    self.lane
  }
  fn run(
    self: Box<Self>,
    id: TaskId,
    _: &TaskEmitter<TaskStatusEvent>,
    _: &TaskCancellation,
  ) -> Result<(), String> {
    self.started.send(id).unwrap();
    self.gate.recv_timeout(Duration::from_secs(6)).unwrap();
    assert!(self.bytes.iter().all(|&b| b == 1));
    Ok(())
  }
}

#[test]
fn compute_slots_do_not_block_io_and_byte_capacity_is_reusable() {
  let runtime = AsyncRuntime::<TaskStatusEvent>::new();
  let (started, events) = bounded(64);
  let (release, gate) = bounded(64);
  let job = |lane, bytes| Payload {
    lane,
    bytes: vec![1; bytes],
    started: started.clone(),
    gate: gate.clone(),
  };
  let mib = 1024 * 1024;
  let mut ids = Vec::new();
  for _ in 0..8 {
    ids.push(runtime.try_submit(job(TaskLane::Compute, 1024)).unwrap());
  }
  for _ in 0..31 {
    ids.push(runtime.try_submit(job(TaskLane::Io, mib)).unwrap());
  }
  let running: Vec<_> = (0..8)
    .map(|_| events.recv_timeout(Duration::from_secs(2)).unwrap())
    .collect();
  assert_eq!(running.iter().filter(|id| ids[..8].contains(id)).count(), 4);
  assert_eq!(
    runtime.try_submit(job(TaskLane::Io, mib)),
    Err(Rejection::Bytes)
  );
  let last = runtime.try_submit(job(TaskLane::Io, mib - 8192)).unwrap();
  ids.push(last);
  assert_eq!(
    runtime.admission().reserve(1).unwrap_err(),
    Rejection::Bytes
  );
  for _ in &ids {
    release.send(()).unwrap();
  }
  let until = Instant::now() + Duration::from_secs(5);
  while !ids.is_empty() {
    for event in runtime.poll_events() {
      let TaskStatusEvent::Finished { id } = event else {
        panic!("{event:?}")
      };
      let index = ids.iter().position(|other| *other == id).unwrap();
      ids.swap_remove(index);
    }
    assert!(Instant::now() < until);
    std::thread::sleep(Duration::from_millis(2));
  }
  assert!(runtime.admission().reserve(BYTE_LIMIT).is_ok());
  let timing = runtime.task_info(last).unwrap();
  assert!(timing.started_at.unwrap() < timing.deadline);
  assert!(timing.finished_at.unwrap() >= timing.started_at.unwrap());
}

#[test]
fn zero_wait_budget_always_expires_before_immediate_worker_start() {
  let runtime = AsyncRuntime::<TaskStatusEvent>::with_budget(8, Duration::ZERO);
  let (started, events) = bounded(64);
  let (_release, gate) = bounded(64);
  let mut ids: Vec<_> = (0..64)
    .map(|_| {
      runtime
        .try_submit(Payload {
          bytes: vec![],
          lane: TaskLane::Io,
          started: started.clone(),
          gate: gate.clone(),
        })
        .unwrap()
    })
    .collect();
  let end = Instant::now() + Duration::from_secs(3);
  while !ids.is_empty() {
    for event in runtime.poll_events() {
      let TaskStatusEvent::Expired { id } = event else {
        panic!("{event:?}")
      };
      let pos = ids.iter().position(|other| *other == id).unwrap();
      ids.swap_remove(pos);
      let info = runtime.task_info(id).unwrap();
      assert_eq!(info.submitted_at, info.deadline);
      assert!(info.started_at.is_none());
    }
    assert!(Instant::now() < end);
    std::thread::sleep(Duration::from_millis(2));
  }
  assert!(events.is_empty());
}
