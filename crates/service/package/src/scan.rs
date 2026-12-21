//! Package scanning and snapshot assembly.

use super::*;

pub(super) fn scan_all_packages(
  request: &ScanRequest,
  emit_event: &mut impl FnMut(PackageEvent),
  total: usize,
) -> ScanReport {
  let mut report = ScanReport {
    snapshot: PackageSnapshot::default(),
    events: Vec::new(),
    errors: 0,
    duplicates: 0,
    watched_files: Vec::new(),
  };
  let mut scanned = 0;

  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "scripts/game",
      expected_type: PackageType::Game,
      source: PackageSource::Official,
    },
  );
  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "scripts/screensaver",
      expected_type: PackageType::Screensaver,
      source: PackageSource::Official,
    },
  );
  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "data/mod/game",
      expected_type: PackageType::Game,
      source: PackageSource::Mod,
    },
  );
  scan_dir(
    &mut report,
    request,
    emit_event,
    total,
    &mut scanned,
    ScanTarget {
      relative: "data/mod/screensaver",
      expected_type: PackageType::Screensaver,
      source: PackageSource::Mod,
    },
  );

  report
}

struct ScanTarget {
  relative: &'static str,
  expected_type: PackageType,
  source: PackageSource,
}

fn scan_dir(
  report: &mut ScanReport,
  request: &ScanRequest,
  emit_event: &mut impl FnMut(PackageEvent),
  total: usize,
  scanned: &mut usize,
  target: ScanTarget,
) {
  let ScanTarget {
    relative,
    expected_type,
    source,
  } = target;
  let dir = request.root.join(relative);
  let Some((canonical_root, canonical_dir)) = canonical_scan_root(&request.root, &dir) else {
    if dir.try_exists().unwrap_or(true) {
      report.snapshot.incomplete = true;
    }
    return;
  };
  if !canonical_dir.starts_with(&canonical_root) {
    return;
  }
  let entries = match std::fs::read_dir(&dir) {
    Ok(e) => e,
    Err(_) => {
      report.snapshot.incomplete = true;
      return;
    }
  };

  for entry in entries {
    let Ok(entry) = entry else {
      report.snapshot.incomplete = true;
      continue;
    };
    let path = entry.path();
    if path.try_exists().is_err() {
      report.snapshot.incomplete = true;
      continue;
    }
    if !path.is_dir() {
      continue;
    }
    let dir_name = path.file_name().unwrap().to_string_lossy().to_string();
    let package_is_direct_child = path
      .canonicalize()
      .ok()
      .and_then(|canonical| canonical.parent().map(|parent| parent == canonical_dir))
      .unwrap_or(false);
    if !package_is_direct_child {
      report.events.push(PackageEvent::Warn(
        HostLogMessage::new(
          "log_info.package.path_rejected",
          "Package directory {path} escapes its scan root and was rejected.",
        )
        .param("path", format!("{relative}/{dir_name}")),
      ));
      report.errors += 1;
      *scanned += 1;
      emit_event(PackageEvent::ScanProgress {
        scanned: *scanned,
        total,
      });
      continue;
    }

    match read_package(&path, &dir_name, &expected_type, &source, request) {
      Ok(info) => {
        if has_package_id(&report.snapshot, &info.id) {
          report.events.push(PackageEvent::PackageWarn {
            package_id: info.id.clone(),
            message: HostLogMessage::new(
              "log_info.package.duplicate",
              "Duplicate package id {package} was found at {path}; the first package was kept.",
            )
            .param("package", info.id.to_string())
            .param("path", dir_name),
          });
          report.duplicates += 1;
          *scanned += 1;
          emit_event(PackageEvent::ScanProgress {
            scanned: *scanned,
            total,
          });
          continue;
        }
        report.watched_files.extend(info.watched_files.clone());
        report.events.push(PackageEvent::Loaded {
          package_id: info.id.clone(),
          relative_package_path: format!("{relative}/{dir_name}/package.json"),
        });
        insert(&mut report.snapshot, info);
      }
      Err(error) => {
        if error.code == "read_failed"
          && std::fs::File::open(path.join(error.source_file.name()))
            .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        {
          report.snapshot.incomplete = true;
        }
        if let Ok(raw) = read_package_config_file::<serde_json::Value>(
          &path,
          config_file_for(expected_type),
          MAX_PACKAGE_MANIFEST_BYTES,
        ) && let Some(value) = raw["entry"].as_str()
          && let Ok(entry) = resolve_entry(&path, value)
        {
          let file = path.join("scripts").join(entry);
          report.snapshot.repair_files.push(file.clone());
          report.watched_files.push(file);
        }
        let package_id = read_manifest_package_id(&path, source);
        if let Some(id) = &package_id {
          report.snapshot.invalid.insert(id.clone());
        }
        let relative_package_path = format!("{relative}/{dir_name}/package.json");
        report.events.extend(
          error
            .into_diagnostics(relative_package_path)
            .into_iter()
            .map(|diagnostic| PackageEvent::Diagnostic {
              package_id: package_id.clone(),
              diagnostic,
            }),
        );
        report.errors += 1;
      }
    }
    *scanned += 1;
    emit_event(PackageEvent::ScanProgress {
      scanned: *scanned,
      total,
    });
  }
}

pub(super) fn canonical_scan_root(root: &Path, category: &Path) -> Option<(PathBuf, PathBuf)> {
  let canonical_root = root.canonicalize().ok()?;
  let canonical_category = category.canonicalize().ok()?;
  canonical_category
    .starts_with(&canonical_root)
    .then_some((canonical_root, canonical_category))
}

pub(super) fn count_package_candidates(request: &ScanRequest) -> usize {
  [
    "scripts/game",
    "scripts/screensaver",
    "data/mod/game",
    "data/mod/screensaver",
  ]
  .into_iter()
  .map(|relative| count_child_dirs(&request.root.join(relative)))
  .sum()
}

fn count_child_dirs(dir: &Path) -> usize {
  std::fs::read_dir(dir)
    .map(|entries| {
      entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .count()
    })
    .unwrap_or(0)
}
