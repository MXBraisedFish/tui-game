//! Exercise storage commands with isolated deployment data.
use super::*;
use std::fs;

#[test]
fn failed_toolbar_submit_can_retry() {
  let root = std::env::temp_dir().join(format!(
    "tg-settings-{}",
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  fs::create_dir_all(root.join("data/profiles")).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  services.i18n.load_embedded_fallback();
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut display = DisplaySettingsUi::init(
    &services.hit_area,
    services.storage.display_settings_profile().clone(),
  );
  let mut toolbar_custom = ToolbarCustomUi::init(
    &services.text_input,
    services
      .storage
      .display_settings_profile()
      .top_toolbar_custom_text
      .clone(),
  );
  let path = services.storage.profile_display_settings_path();
  fs::write(&path, b"{").unwrap();
  world.state.enter_ui_node(UiNodeState::toolbar_custom());
  apply_toolbar_custom_command(
    ToolbarCustomCommand::Submit("draft".into()),
    Some(&mut display),
    &mut toolbar_custom,
    &mut services,
    &mut world,
  );
  assert_eq!(display.custom_text(), "draft");
  assert_eq!(
    services
      .storage
      .display_settings_profile()
      .top_toolbar_custom_text,
    ""
  );
  assert!(services.popup.view().is_some());
  assert_eq!(fs::read(&path).unwrap(), b"{");
  fs::remove_file(&path).unwrap();
  apply_toolbar_custom_command(
    ToolbarCustomCommand::Submit("draft".into()),
    Some(&mut display),
    &mut toolbar_custom,
    &mut services,
    &mut world,
  );
  assert_eq!(
    services
      .storage
      .reload_display_settings_profile(&mut services.log)
      .top_toolbar_custom_text,
    "draft"
  );
  let reopened =
    crate::host_engine::services::StorageService::new(root.clone(), &mut services.log).unwrap();
  assert_eq!(
    reopened.display_settings_profile().top_toolbar_custom_text,
    "draft"
  );
  drop(services);
  fs::remove_dir_all(root).unwrap();
}

#[test]
fn cleanup_waits_for_active_writes_and_preserves_other_storage() {
  let root = std::env::temp_dir().join(format!(
    "tg-cleanup-{}",
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  let mut services = EngineServices::for_test(root.clone());
  services.i18n.load_embedded_fallback();
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut ui = ClearWarningUi::init(&services.hit_area);
  let cache = services.storage.cache_dir_path();
  let products = services.storage.mod_dir_path();
  fs::create_dir_all(&cache).unwrap();
  fs::create_dir_all(&products).unwrap();
  let source = cache.join("probe");
  let product = products.join("probe");
  fs::write(&source, b"source").unwrap();
  fs::write(&product, b"product").unwrap();
  ui.start(ClearWarningTarget::Cache, cache);
  world.state.push_clear_warning_overlay();
  let barrier = services.async_runtime.write_barrier();
  let id = TaskId(800000);
  assert!(barrier.register(id, source.clone(), None));
  for active in [false, true] {
    if active {
      barrier.start(id);
    }
    apply_clear_warning_command(
      ClearWarningCommand::Confirm,
      &mut ui,
      &mut services,
      &mut world,
    );
    assert_eq!(fs::read(&source).unwrap(), b"source");
    assert!(services.popup.view().is_some());
  }
  barrier.finish(id);
  let archive = root.join("backup.zip");
  assert!(barrier.register(id, archive, None));
  apply_clear_warning_command(
    ClearWarningCommand::Confirm,
    &mut ui,
    &mut services,
    &mut world,
  );
  assert_eq!(fs::read(&source).unwrap(), b"source");
  barrier.fail(id, "cancelled".into());
  assert!(barrier.register(id, root.join("data/log/unrelated.log"), None));

  apply_clear_warning_command(
    ClearWarningCommand::Confirm,
    &mut ui,
    &mut services,
    &mut world,
  );
  barrier.finish(id);
  assert!(!source.exists());
  assert_eq!(fs::read(&product).unwrap(), b"product");
  drop(services);
  fs::remove_dir_all(root).unwrap();
}

#[test]
fn unavailable_language_does_not_replace_the_active_session() {
  let root = std::env::temp_dir().join(format!(
    "tg-language-{}",
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  fs::create_dir_all(root.join("data/profiles")).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  services.i18n.load_embedded_fallback();
  services.i18n.set_current_language("active");
  services.storage.write_language_code("active").unwrap();
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut loading = LanguageLoadingRuntime::default();
  let mut ui = LanguageLoadingUi::init(&services.progress_bar, &services.time);
  apply_language_select_command(
    LanguageSelectCommand::ConfirmAndApply("missing".into()),
    &mut services,
    &mut world,
    &mut ui,
    &mut loading,
  );
  assert!(!loading.active);
  assert_eq!(loading.pending_language.as_deref(), Some("missing"));
  assert_eq!(services.i18n.current_language(), "active");
  assert_eq!(
    services
      .storage
      .read_language_code(&mut services.log)
      .as_deref(),
    Some("active")
  );
  drop(services);
  fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_binding_writes_keep_the_editor_open_until_retry() {
  let root = std::env::temp_dir().join(format!(
    "tg-key-retry-{}",
    SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap()
      .as_nanos()
  ));
  fs::create_dir_all(root.join("data/profiles")).unwrap();
  let mut services = EngineServices::for_test(root.clone());
  services.i18n.load_embedded_fallback();
  let mut world = RuntimeWorld::new();
  world.state.enter_runtime();
  let mut game_bindings = GameKeyBindingsUi::init(
    &services.hit_area,
    &services.text_input,
    &services.scroll_box,
  );
  let path = services.storage.profile_key_bindings_path();
  let mut profile = synchronize_key_bindings_profile(&mut services, false);
  profile
    .user
    .global
    .insert(HOST_KEY_COPY_MODE.into(), vec![vec!["f9".into()]]);
  for global in [true, false] {
    world.state.enter_ui_node(if global {
      UiNodeState::global_key_bindings()
    } else {
      UiNodeState::game_key_bindings()
    });
    let editor = world.state.current_ui_kind();
    let previous = fs::read(&path).ok();
    if previous.is_some() {
      fs::remove_file(&path).unwrap();
    }
    fs::create_dir_all(&path).unwrap();
    let submit = |services: &mut EngineServices,
                  world: &mut RuntimeWorld,
                  game_bindings: &mut GameKeyBindingsUi| {
      if global {
        apply_global_key_bindings_command(
          GlobalKeyBindingsCommand::Back(profile.clone()),
          services,
          world,
        );
      } else {
        apply_game_key_bindings_command(
          GameKeyBindingsCommand::Back(profile.clone(), Default::default()),
          game_bindings,
          services,
          world,
        );
      }
    };
    submit(&mut services, &mut world, &mut game_bindings);
    assert_eq!(world.state.current_ui_kind(), editor);
    assert!(services.popup.view().is_some());
    services.popup.clear();
    fs::remove_dir(&path).unwrap();
    if let Some(previous) = previous {
      fs::write(&path, previous).unwrap();
    }
    submit(&mut services, &mut world, &mut game_bindings);
    assert_ne!(world.state.current_ui_kind(), editor);
    assert_eq!(
      services
        .storage
        .read_key_bindings_profile(&mut services.log)
        .user
        .global,
      profile.user.global
    );
  }
  drop(services);
  fs::remove_dir_all(root).unwrap();
}
