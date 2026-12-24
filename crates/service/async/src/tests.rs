//! Ordering, wakeup and lifetime invariants of the public scheduler.

use super::*;
use crossbeam_channel::{Sender, TryRecvError};
use std::thread;

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq)]
enum Event {
  Value(usize),
  Status(TaskStatusEvent),
}
impl From<TaskStatusEvent> for Event {
  fn from(event: TaskStatusEvent) -> Self {
    Self::Status(event)
  }
}

struct Report;
impl AsyncJob<Event> for Report {
  fn run(
    self: Box<Self>,
    _: TaskId,
    events: &TaskEmitter<Event>,
    _: &TaskCancellation,
  ) -> Result<(), String> {
    assert_eq!(thread::current().name(), Some("tg-async-worker-0"));
    events.emit(Event::Value(2048));
    Ok(())
  }
}

#[test]
fn domain_result_precedes_status_across_the_overflow_boundary() {
  for filled in [2047, 2048] {
    let runtime = AsyncRuntime::<Event>::with_worker_count(1);
    let tx = runtime.task_emitter();
    for i in 0..filled {
      tx.emit(Event::Value(i));
    }
    let id = runtime.try_submit(Report).unwrap();
    let deadline = Instant::now() + TIMEOUT;
    while runtime.task_state(id) != Some(TaskState::Finished) {
      assert!(Instant::now() < deadline);
      thread::yield_now();
    }
    // Even space freed in the main queue cannot let a later event overtake overflow.
    assert_eq!(
      runtime.event_rx.try_recv().map(|(_, event)| event),
      Ok(Event::Value(0))
    );
    assert!(!tx.try_emit_progress(Event::Value(42)));
    tx.emit(Event::Value(2049));
    runtime.stop_admission();
    let rejected = runtime.submit(Report);
    let mut expected: Vec<_> = (1..filled).map(Event::Value).collect();
    expected.extend([
      Event::Value(2048),
      Event::Status(TaskStatusEvent::Finished { id }),
      Event::Value(2049),
      Event::Status(TaskStatusEvent::Failed {
        id: rejected,
        error: "admission failed: Closed".into(),
      }),
    ]);
    assert_eq!(runtime.poll_events(), expected);
    assert!(runtime.poll_events().is_empty());
  }
}

#[test]
fn saturated_progress_does_not_wait_or_use_overflow() {
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let tx = runtime.task_emitter();
  for i in 0..2048 {
    assert!(tx.try_emit_progress(Event::Value(i)));
  }
  let (done, finished) = bounded(1);
  let producer = thread::spawn(move || {
    for i in 0..10000 {
      assert!(!tx.try_emit_progress(Event::Value(i)));
    }
    done.send(()).unwrap();
  });
  finished.recv_timeout(TIMEOUT).unwrap();
  producer.join().unwrap();
  assert!(runtime.pool.emitter.overflow().is_empty());
  assert_eq!(runtime.poll_events().len(), 2048);
}

#[test]
fn wakeups_survive_the_poll_wait_gap_and_interrupt_long_waits() {
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let queue = WakeChannel::bounded(1, runtime.wake_handle());
  runtime.wake_handle().wake();
  let start = Instant::now();
  runtime.wait_timeout(TIMEOUT);
  assert!(start.elapsed() < Duration::from_secs(1));
  for source in 0..3 {
    let wake = runtime.wake_handle();
    let writer = queue.clone();
    let tx = runtime.task_emitter();
    let producer = thread::spawn(move || {
      thread::sleep(Duration::from_millis(20));
      match source {
        0 => wake.wake(),
        1 => writer.try_send(7).unwrap(),
        _ => tx.emit(Event::Value(8)),
      }
    });
    let start = Instant::now();
    runtime.wait_until(start + TIMEOUT);
    assert!(start.elapsed() < Duration::from_secs(1));
    producer.join().unwrap();
  }
  assert_eq!(queue.try_iter().collect::<Vec<_>>(), [7]);
  assert_eq!(runtime.poll_events(), [Event::Value(8)]);
}

#[test]
fn cancellation_checks_are_independent_of_the_queue_lock_and_other_tasks() {
  let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  let first = runtime.admission().reserve(0).unwrap();
  let _second = runtime.admission().reserve(0).unwrap();
  let q = runtime.pool.lock();
  let token = q.active[0].cancellation.clone();
  let other = q.active[1].cancellation.clone();
  token.cancel();
  assert!(q.active[0].cancellation.is_cancelled());
  assert!(!other.is_cancelled());
  assert!(!TaskCancellation::new(first.id()).is_cancelled());
}

#[test]
fn result_handles_cancel_on_drop_or_request_and_retain_rejections() {
  let runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  for explicit in [false, true] {
    let (started, ready) = bounded(1);
    let handle = runtime
      .submit_handle(move |token| {
        started.send(()).unwrap();
        let deadline = Instant::now() + TIMEOUT;
        while !token.is_cancelled() {
          assert!(Instant::now() < deadline);
          thread::yield_now();
        }
      })
      .unwrap();
    ready.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(handle.poll(), Err(TryRecvError::Empty));
    if explicit {
      handle.cancel();
    } else {
      drop(handle);
    }
    assert!(matches!(
      runtime.event_rx.recv_timeout(TIMEOUT),
      Ok((_, TaskStatusEvent::Cancelled { .. }))
    ));
  }
  let handle = runtime.submit_handle(|_| 9).unwrap();
  assert!(matches!(
    runtime.event_rx.recv_timeout(TIMEOUT),
    Ok((_, TaskStatusEvent::Finished { .. }))
  ));
  assert_eq!(handle.poll(), Ok(9));
  assert_eq!(handle.poll(), Err(TryRecvError::Disconnected));
  let lease = runtime.admission().reserve(BYTE_LIMIT).unwrap();
  assert!(matches!(
    runtime.submit_handle(|_| ()),
    Err(Rejection::Bytes)
  ));
  drop(lease);
  runtime.stop_admission();
  assert!(matches!(
    runtime.submit_handle(|_| ()),
    Err(Rejection::Closed)
  ));
}

#[test]
fn stopping_one_named_thread_interrupts_only_its_own_wait() {
  let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  let (tx, rx) = bounded(2);
  let listener = |sender: Sender<String>| {
    move |stop: StopSignal, _: WakeHandle| {
      assert!(stop.wait_timeout(Duration::from_secs(30)));
      assert!(stop.is_stopped());
      sender
        .send(thread::current().name().unwrap().to_owned())
        .unwrap();
    }
  };
  let first =
    runtime.spawn_managed_thread("first", ManagedThreadPolicy::Joinable, listener(tx.clone()));
  runtime.spawn_managed_thread("second", ManagedThreadPolicy::Joinable, listener(tx));
  let deadline = Instant::now() + TIMEOUT;
  assert!(runtime.stop_managed_thread(first, deadline));
  assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["first"]);
  assert!(runtime.stop_all_managed_threads_until(deadline));
  assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["second"]);
}

#[test]
fn timed_out_threads_are_collected_on_retry_without_resetting_the_deadline() {
  let mut runtime = AsyncRuntime::<TaskStatusEvent>::with_worker_count(1);
  let (release, gate) = bounded(3);
  let (stopped, seen) = bounded(3);
  for _ in 0..3 {
    let gate = gate.clone();
    let stopped = stopped.clone();
    runtime.spawn_managed_thread("blocked", ManagedThreadPolicy::Joinable, move |stop, _| {
      assert!(stop.wait_timeout(TIMEOUT));
      stopped.send(()).unwrap();
      gate.recv_timeout(TIMEOUT).unwrap();
    });
  }
  let start = Instant::now();
  assert!(!runtime.shutdown_until(start + Duration::from_millis(50)));
  assert!(start.elapsed() < Duration::from_millis(500));
  assert_eq!(runtime.managed_threads.len(), 3);
  for _ in 0..3 {
    seen.recv_timeout(TIMEOUT).unwrap();
  }
  for _ in 0..3 {
    release.send(()).unwrap();
  }
  assert!(runtime.shutdown_until(Instant::now() + TIMEOUT));
}

#[test]
fn event_sequence_is_unique_and_strictly_monotonic_across_threads() {
  let workers = 8;
  let per_worker = 256;
  let mut joins = Vec::new();
  for _ in 0..workers {
    joins.push(thread::spawn(move || {
      (0..per_worker)
        .map(|_| next_event_seq())
        .collect::<Vec<_>>()
    }));
  }
  let mut values = joins
    .into_iter()
    .flat_map(|join| join.join().expect("sequence worker panicked"))
    .collect::<Vec<_>>();
  values.sort_unstable();
  assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn sequenced_events_are_strictly_monotonic_across_channel_and_overflow() {
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let tx = runtime.task_emitter();

  for i in 0..2047 {
    assert!(tx.try_emit_progress(Event::Value(i)));
  }
  tx.emit(Event::Value(2047));
  // Channel is now saturated; further reliable emits spill into overflow.
  let id = runtime.try_submit(Report).unwrap();
  let deadline = Instant::now() + TIMEOUT;
  while runtime.task_state(id) != Some(TaskState::Finished) {
    assert!(Instant::now() < deadline);
    thread::yield_now();
  }
  assert!(!tx.try_emit_progress(Event::Value(9999)));
  tx.emit(Event::Value(2049));

  let drained = runtime.poll_sequenced_events();
  assert_eq!(drained.len(), 2051);
  assert!(drained[0].0 > 0);
  assert!(drained.windows(2).all(|pair| pair[0].0 < pair[1].0));

  let mut expected: Vec<_> = (0..2048).map(Event::Value).collect();
  expected.extend([
    Event::Value(2048),
    Event::Status(TaskStatusEvent::Finished { id }),
    Event::Value(2049),
  ]);
  let payloads: Vec<_> = drained.into_iter().map(|(_, event)| event).collect();
  assert_eq!(payloads, expected);
}

#[test]
fn wake_channel_and_async_runtime_merge_preserves_cross_thread_causal_order() {
  let runtime = AsyncRuntime::<Event>::with_worker_count(1);
  let input_channel = WakeChannel::<(u64, &'static str)>::bounded(8, runtime.wake_handle());
  let emitter = runtime.task_emitter();
  let (a_to_b_tx, a_to_b_rx) = bounded::<()>(1);
  let (b_to_a_tx, b_to_a_rx) = bounded::<()>(1);

  let input_sender = input_channel.clone();
  let input_thread = thread::spawn(move || {
    input_sender
      .try_send((next_event_seq(), "input-1"))
      .unwrap();
    a_to_b_tx.send(()).unwrap();
    b_to_a_rx.recv_timeout(TIMEOUT).unwrap();
    input_sender
      .try_send((next_event_seq(), "input-3"))
      .unwrap();
    a_to_b_tx.send(()).unwrap();
  });

  let async_thread = thread::spawn(move || {
    a_to_b_rx.recv_timeout(TIMEOUT).unwrap();
    emitter.emit(Event::Value(2));
    b_to_a_tx.send(()).unwrap();
    a_to_b_rx.recv_timeout(TIMEOUT).unwrap();
    emitter.emit(Event::Value(4));
  });

  input_thread.join().unwrap();
  async_thread.join().unwrap();

  let mut merged: Vec<(u64, &'static str)> = input_channel.try_iter().collect();
  for (seq, event) in runtime.poll_sequenced_events() {
    let label = match event {
      Event::Value(2) => "async-2",
      Event::Value(4) => "async-4",
      other => panic!("unexpected async event: {other:?}"),
    };
    merged.push((seq, label));
  }

  merged.sort_by_key(|(seq, _)| *seq);
  assert!(merged.windows(2).all(|pair| pair[0].0 < pair[1].0));
  let labels: Vec<_> = merged.into_iter().map(|(_, label)| label).collect();
  assert_eq!(labels, ["input-1", "async-2", "input-3", "async-4"]);
}
