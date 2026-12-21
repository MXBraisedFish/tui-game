//! Package filesystem watcher and debounce routing.

use super::*;

pub(super) fn run_package_watcher<E: From<PackageAsyncEvent> + Send + 'static>(
  request: ScanRequest,
  command_rx: Receiver<PackageWatcherCommand>,
  event_tx: Sender<E>,
  stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
  std::thread::spawn(move || {
    let roots = package_scan_roots(&request);
    let (raw_event_tx, raw_event_rx) = crossbeam_channel::bounded::<Event>(2048);
    let lost_events = Arc::new(AtomicBool::new(false));
    let overflow = lost_events.clone();

    let mut watcher = match RecommendedWatcher::new(
      move |result: notify::Result<Event>| {
        if result.is_err() || result.is_ok_and(|event| raw_event_tx.try_send(event).is_err()) {
          overflow.store(true, Ordering::Release);
        }
      },
      Config::default(),
    ) {
      Ok(watcher) => watcher,
      Err(error) => {
        send_package_event(
          &event_tx,
          PackageEvent::Warn(
            HostLogMessage::new(
              "log_info.package.watch_failed",
              "Package watcher could not start: {error}",
            )
            .param("error", error.to_string()),
          ),
        );
        // Keep hot reload available even when native notifications are unavailable.
        while !stop.load(Ordering::Acquire) {
          for _ in 0..50 {
            if stop.load(Ordering::Acquire) {
              return;
            }
            std::thread::sleep(Duration::from_millis(100));
          }
          while command_rx.try_recv().is_ok() {}
          let _ = event_tx.try_send(E::from(PackageAsyncEvent::WatchChanged {
            package_dirs: roots.clone(),
          }));
        }
        return;
      }
    };

    let mut watched_dirs = HashSet::<PathBuf>::new();
    let mut watched_files = HashMap::<PathBuf, PathBuf>::new();

    for root in &roots {
      if root.exists() {
        watch_package_dir(&mut watcher, &mut watched_dirs, root, &event_tx);
      } else {
        send_package_event(
          &event_tx,
          PackageEvent::Warn(
            HostLogMessage::new(
              "log_info.package.root_missing",
              "Package watch root does not exist: {path}",
            )
            .param("path", root.display().to_string()),
          ),
        );
      }
    }
    send_package_event(
      &event_tx,
      PackageEvent::Info(
        HostLogMessage::new(
          "log_info.package.watch_started",
          "Package watcher started on {count} roots.",
        )
        .param("count", roots.len().to_string()),
      ),
    );

    let debounce = Duration::from_millis(500);
    let mut pending = HashSet::<PathBuf>::new();
    let mut last_repair = Instant::now();
    let mut first_pending = None;
    let mut last_event_at: Option<Instant> = None;

    while !stop.load(Ordering::SeqCst) {
      if lost_events.swap(false, Ordering::AcqRel)
        || (last_repair.elapsed() >= Duration::from_secs(5)
          && roots
            .iter()
            .any(|root| root.is_dir() && !watched_dirs.contains(root)))
      {
        pending.extend(roots.iter().cloned());
        last_repair = Instant::now();
        sync_package_watch_dirs(
          &mut watcher,
          &mut watched_dirs,
          &roots,
          watched_files.keys(),
          &event_tx,
        );
      }
      for command in command_rx.try_iter() {
        match command {
          PackageWatcherCommand::SetFiles(files) => {
            watched_files = watched_file_package_dirs(&roots, files);
            sync_package_watch_dirs(
              &mut watcher,
              &mut watched_dirs,
              &roots,
              watched_files.keys(),
              &event_tx,
            );
          }
        }
      }

      match raw_event_rx.recv_timeout(Duration::from_millis(100)) {
        Ok(event) => {
          queue_package_watch_event(
            &mut watcher,
            &mut watched_dirs,
            &roots,
            &watched_files,
            event,
            &event_tx,
            &mut pending,
          );
          last_event_at = Some(Instant::now());
        }
        Err(RecvTimeoutError::Timeout) => {}
        Err(RecvTimeoutError::Disconnected) => break,
      }

      for event in raw_event_rx.try_iter().take(255) {
        queue_package_watch_event(
          &mut watcher,
          &mut watched_dirs,
          &roots,
          &watched_files,
          event,
          &event_tx,
          &mut pending,
        );
        last_event_at = Some(Instant::now());
      }

      if !pending.is_empty()
        && (first_pending.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1)
          || last_event_at.is_some_and(|time| time.elapsed() >= debounce))
      {
        first_pending = None;
        let mut package_dirs = pending.drain().collect::<Vec<_>>();
        package_dirs.sort();
        if event_tx
          .try_send(E::from(PackageAsyncEvent::WatchChanged { package_dirs }))
          .is_err()
        {
          lost_events.store(true, Ordering::Release);
        }
        last_event_at = None;
      }
    }
  })
}
