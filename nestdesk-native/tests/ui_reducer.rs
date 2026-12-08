use nestdesk_native::app::{AppState, Route, SettingsTab, SurfaceId, TextTarget, ThemeId};
use nestdesk_native::fs_core;
use nestdesk_native::messages::{
    Effect, Event, Hotkey, TrayCommand, WindowEvent, WindowTarget, WorkerEvent, WorkerResult,
};
use nestdesk_native::store::Store;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("nestdesk-ui-reducer-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn test_state(tag: &str) -> (PathBuf, AppState) {
    let root = temp_dir(tag);
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(root.join("desktop")).unwrap();
    std::fs::create_dir_all(root.join("inbox")).unwrap();
    let store = Store::new(data);
    let cfg = fs_core::Config {
        desktop: root.join("desktop"),
        inbox_root: root.join("inbox"),
        journal: root.join("journal.jsonl"),
        groups: None,
    };
    let mut state = AppState::load(&store, cfg).unwrap();
    state.native.onboarding_done = true;
    state.ui.route = Route::Desktop;
    (root, state)
}

fn submitted_payload(effect: &Effect) -> &nestdesk_native::messages::CommandPayload {
    match effect {
        Effect::Submit(command) => &command.payload,
        other => panic!("expected Submit, got {other:?}"),
    }
}

#[test]
fn desktop_collect_is_previewed_then_only_confirmed_paths_are_ingested() {
    let (root, mut state) = test_state("ingest-preview-flow");
    let source = root.join("desktop").join("report.txt");
    std::fs::write(&source, b"important report").unwrap();
    let start = state.layout.cards[&SurfaceId::Shelf].rect;
    let x = start.x + 20.0;
    let y = start.y + 52.0;
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x,
            y,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        10,
    );
    let opened = state.reduce(
        Event::Window(WindowEvent::PointerUp {
            target: WindowTarget::Desktop,
            x,
            y,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        11,
    );
    assert_eq!(state.ui.route, Route::IngestPreview);
    assert!(matches!(
        opened.effects.iter().find_map(|effect| match effect {
            Effect::Submit(command) => Some(&command.payload),
            _ => None,
        }),
        Some(nestdesk_native::messages::CommandPayload::PreviewDesktop)
    ));
    assert!(source.exists(), "preview must not move the source file");
    assert!(!root.join("inbox").join("文档").exists());
    assert!(!root.join("journal.jsonl").exists());

    let request_id = state.workers.pending.keys().next().copied().unwrap();
    let preview = nestdesk_native::fs_core::preview_ingest(
        &fs_core::Config {
            desktop: root.join("desktop"),
            inbox_root: root.join("inbox"),
            journal: root.join("journal.jsonl"),
            groups: None,
        },
        &[source.to_string_lossy().into_owned()],
    );
    state.reduce(
        Event::Worker(WorkerEvent {
            request_id,
            result: Ok(WorkerResult::IngestPreview(preview)),
        }),
        12,
    );
    assert_eq!(state.ingest_preview.as_ref().unwrap().ready, 1);

    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Overlay,
            x: 520.0,
            y: 480.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        13,
    );
    let confirmed = state.reduce(
        Event::Window(WindowEvent::PointerUp {
            target: WindowTarget::Overlay,
            x: 520.0,
            y: 480.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        14,
    );
    assert_eq!(state.ui.route, Route::Desktop);
    assert!(matches!(
        confirmed.effects.iter().find_map(|effect| match effect {
            Effect::Submit(command) => Some(&command.payload),
            _ => None,
        }),
        Some(nestdesk_native::messages::CommandPayload::Ingest { paths }) if paths == &[source.to_string_lossy().into_owned()]
    ));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn theme_default_and_unknown_config_fall_back_to_glass() {
    assert_eq!(ThemeId::default(), ThemeId::Glass);
    assert_eq!(ThemeId::from_config("unknown"), ThemeId::Glass);
}

#[test]
fn load_reads_store_theme_and_clamps_native_fps() {
    let root = temp_dir("load");
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(root.join("desktop")).unwrap();
    std::fs::create_dir_all(root.join("inbox")).unwrap();
    std::fs::write(
        data.join("native-settings.json"),
        r#"{"schema_version":2,"glass":{"max_fps":0}}"#,
    )
    .unwrap();
    std::fs::write(data.join("config.json"), r#"{"theme":"cyber"}"#).unwrap();
    std::fs::write(data.join("note.txt"), "persisted note").unwrap();
    std::fs::write(
        data.join("todo.json"),
        r#"[{"text":"persisted todo","done":false,"created":1}]"#,
    )
    .unwrap();
    let store = Store::new(data);
    let cfg = fs_core::Config {
        desktop: root.join("desktop"),
        inbox_root: root.join("inbox"),
        journal: root.join("journal.jsonl"),
        groups: None,
    };

    let state = AppState::load(&store, cfg).unwrap();
    assert_eq!(state.native.glass.max_fps, 1);
    assert_eq!(state.theme, ThemeId::Cyber);
    assert_eq!(state.note, "persisted note");
    assert_eq!(state.todos[0].text, "persisted todo");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn ready_only_submits_worker_commands_and_does_not_write_files() {
    let (root, mut state) = test_state("ready");
    let before = std::fs::read_dir(&root).unwrap().count();
    let result = state.reduce(Event::Window(WindowEvent::Ready), 10);

    assert!(result.redraw);
    assert_eq!(result.effects.len(), 2);
    assert!(matches!(
        submitted_payload(&result.effects[0]),
        nestdesk_native::messages::CommandPayload::Snapshot
    ));
    assert!(matches!(
        submitted_payload(&result.effects[1]),
        nestdesk_native::messages::CommandPayload::DeskItems
    ));
    assert_eq!(state.workers.pending.len(), 2);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), before);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn worker_results_update_state_and_clear_pending_requests() {
    let (_root, mut state) = test_state("worker");
    let radar_id = state.allocate_request_id();
    state.workers.pending.insert(radar_id, "radar");
    let radar = nestdesk_native::radar::RadarStore {
        fetch_count: 4,
        ..Default::default()
    };
    let result = state.reduce(
        Event::Worker(WorkerEvent {
            request_id: radar_id,
            result: Ok(WorkerResult::RadarStore(radar)),
        }),
        100,
    );
    assert!(result.redraw);
    assert_eq!(state.radar.fetch_count, 4);
    assert!(!state.workers.pending.contains_key(&radar_id));

    let todos_id = state.allocate_request_id();
    state.workers.pending.insert(todos_id, "todos");
    state.reduce(
        Event::Worker(WorkerEvent {
            request_id: todos_id,
            result: Ok(WorkerResult::TodosSaved(vec![
                nestdesk_native::app::TodoItem {
                    text: "saved".into(),
                    done: true,
                    created: 9,
                },
            ])),
        }),
        101,
    );
    assert_eq!(state.todos[0].text, "saved");
    assert!(state.todos[0].done);
    assert!(!state.workers.pending.contains_key(&todos_id));

    let watch_id = state.allocate_request_id();
    state.reduce(
        Event::Worker(WorkerEvent {
            request_id: watch_id,
            result: Ok(WorkerResult::WatchStatus(
                nestdesk_native::messages::WatchStatus {
                    enabled: true,
                    last_tick_ms: 101,
                    last_moved: 2,
                },
            )),
        }),
        102,
    );
    assert!(state.ui.control_center.watch_enabled);
}

#[test]
fn hotkey_tray_and_quit_emit_only_effects() {
    let (_root, mut state) = test_state("commands");
    let search = state.reduce(Event::Hotkey(Hotkey::OpenSearch), 1);
    assert_eq!(state.ui.route, Route::Search);
    assert!(matches!(search.effects.as_slice(), [Effect::FocusOverlay]));

    let collect = state.reduce(Event::Tray(TrayCommand::CollectDesktop), 2);
    assert_eq!(state.ui.route, Route::IngestPreview);
    assert!(matches!(
        collect.effects.first(),
        Some(Effect::FocusOverlay)
    ));
    assert!(matches!(
        submitted_payload(collect.effects.last().unwrap()),
        nestdesk_native::messages::CommandPayload::PreviewDesktop
    ));
    let quit = state.reduce(Event::Tray(TrayCommand::Quit), 3);
    assert!(matches!(quit.effects.as_slice(), [Effect::Quit]));
}

#[test]
fn dragging_card_persists_layout_on_pointer_up() {
    let (_root, mut state) = test_state("drag");
    let down = state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x: 1_500.0,
            y: 50.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        10,
    );
    assert!(down.redraw);
    assert!(state.is_animating());
    assert_eq!(state.ui.drag.as_ref().unwrap().surface, SurfaceId::Clock);

    state.reduce(
        Event::Window(WindowEvent::PointerMove {
            target: WindowTarget::Desktop,
            x: 1_560.0,
            y: 100.0,
        }),
        11,
    );
    assert_eq!(state.layout.cards[&SurfaceId::Clock].rect.x, 1_480.0);
    assert_eq!(state.layout.cards[&SurfaceId::Clock].rect.y, 90.0);

    let up = state.reduce(
        Event::Window(WindowEvent::PointerUp {
            target: WindowTarget::Desktop,
            x: 1_560.0,
            y: 100.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        12,
    );
    assert!(!state.is_animating());
    assert!(matches!(
        up.effects.as_slice(),
        [Effect::PersistNativeLayout(_)]
    ));
}

#[test]
fn drag_threshold_is_strictly_greater_than_four_pixels() {
    let (_root, mut state) = test_state("drag-threshold");
    let before = state.layout.cards[&SurfaceId::Clock].rect;
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x: before.x + 10.0,
            y: before.y + 10.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        1,
    );
    state.reduce(
        Event::Window(WindowEvent::PointerMove {
            target: WindowTarget::Desktop,
            x: before.x + 14.0,
            y: before.y + 10.0,
        }),
        2,
    );
    assert_eq!(state.layout.cards[&SurfaceId::Clock].rect.x, before.x);
    assert!(!state.ui.drag.as_ref().unwrap().moved);

    state.reduce(
        Event::Window(WindowEvent::PointerMove {
            target: WindowTarget::Desktop,
            x: before.x + 15.0,
            y: before.y + 10.0,
        }),
        3,
    );
    assert_eq!(state.layout.cards[&SurfaceId::Clock].rect.x, before.x + 5.0);
    assert!(state.ui.drag.as_ref().unwrap().moved);
}

#[test]
fn file_and_uri_drops_open_a_read_only_preview() {
    let (_root, mut state) = test_state("drop");
    let files = state.reduce(
        Event::Window(WindowEvent::DropFiles {
            target: WindowTarget::Desktop,
            paths: vec!["C:/tmp/a.txt".into()],
        }),
        1,
    );
    assert_eq!(state.ui.route, Route::IngestPreview);
    assert!(matches!(files.effects.first(), Some(Effect::FocusOverlay)));
    assert!(matches!(
        submitted_payload(files.effects.last().unwrap()),
        nestdesk_native::messages::CommandPayload::PreviewIngest { paths } if paths == &["C:/tmp/a.txt".to_string()]
    ));

    let uris = state.reduce(
        Event::Window(WindowEvent::DropUriList {
            target: WindowTarget::Desktop,
            uris: vec!["https://example.invalid/a".into()],
        }),
        2,
    );
    assert!(matches!(
        submitted_payload(uris.effects.last().unwrap()),
        nestdesk_native::messages::CommandPayload::PreviewIngest { paths } if paths == &["@url|https://example.invalid/a".to_string()]
    ));
}

#[test]
fn tick_expires_toast_and_worker_error_is_non_panicking() {
    let (_root, mut state) = test_state("tick");
    state.ui.toast = Some(nestdesk_native::app::Toast {
        text: "old".into(),
        until_ms: 100,
    });
    let expired = state.tick(101);
    assert!(expired.redraw);
    assert!(state.ui.toast.is_none());
    // Idle ticks stay silent; the next 10s system-metrics sample requests redraw.
    assert!(!state.tick(102).redraw);
    assert!(state.tick(10_101).redraw);

    let result = state.reduce(
        Event::Worker(WorkerEvent {
            request_id: 77,
            result: Err("worker failed".into()),
        }),
        103,
    );
    assert!(result.redraw);
    assert_eq!(state.ui.toast.as_ref().unwrap().text, "worker failed");
}

#[test]
fn note_edit_debounces_save_after_500ms() {
    let (_root, mut state) = test_state("note-debounce");
    state.ui.route = Route::TextInput;
    state.ui.text_target = TextTarget::Note;
    state.ui.text_buffer = "draft note".into();
    state.note_dirty_since = Some(1_000);

    let early = state.tick(1_499);
    assert!(!early.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::SaveNote { .. })
    )));

    let due = state.tick(1_500);
    assert!(due.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::SaveNote { .. })
    )));
    assert_eq!(state.note, "draft note");
    assert!(state.note_dirty_since.is_none());
}

#[test]
fn tick_schedules_watch_and_radar_without_duplicate_workers() {
    let (_root, mut state) = test_state("scheduler");
    state.settings.auto_watch = true;
    state.settings.radar.enabled = true;
    state.settings.radar.interval_min = 5;

    let first = state.tick(10_000);
    assert!(first.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::WatchTick)
    )));
    assert!(first.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::FetchRadar)
    )));

    let second = state.tick(10_100);
    assert!(!second.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(
                command.payload,
                nestdesk_native::messages::CommandPayload::WatchTick
                    | nestdesk_native::messages::CommandPayload::FetchRadar
            )
    )));
}

#[test]
fn sysmon_samples_at_ten_second_intervals() {
    let (_root, mut state) = test_state("sysmon-interval");
    state.settings.auto_watch = false;
    state.settings.radar.enabled = false;
    state.last_sysmon_sample_ms = 1_000;

    assert!(!state.tick(10_999).redraw);
    assert!(state.tick(11_000).redraw);
}

#[test]
fn wallpaper_controls_cycle_persist_and_reload() {
    let (_root, mut state) = test_state("wallpaper-controls");
    state.ui.route = Route::Settings;
    state.ui.settings_tab = SettingsTab::Desktop;

    for (y, expected) in [(383.0, "aurora"), (383.0, "dusk"), (455.0, "system")] {
        state.reduce(
            Event::Window(WindowEvent::PointerDown {
                target: WindowTarget::Overlay,
                x: 378.0,
                y,
                button: nestdesk_native::messages::MouseButton::Left,
            }),
            1,
        );
        let result = state.reduce(
            Event::Window(WindowEvent::PointerUp {
                target: WindowTarget::Overlay,
                x: 378.0,
                y,
                button: nestdesk_native::messages::MouseButton::Left,
            }),
            2,
        );
        assert_eq!(state.native.wallpaper.preset, expected);
        assert!(result
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::PersistNativeSettings(_))));
        assert!(result
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::ReloadWallpaper)));
    }
}

#[test]
fn settings_tab_click_loads_domain_data() {
    let (_root, mut state) = test_state("settings-click");
    state.ui.route = Route::Settings;
    state.ui.settings_tab = SettingsTab::Desktop;
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Overlay,
            x: 320.0,
            y: 76.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        1,
    );
    let result = state.reduce(
        Event::Window(WindowEvent::PointerUp {
            target: WindowTarget::Overlay,
            x: 320.0,
            y: 76.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        2,
    );
    assert_eq!(state.ui.settings_tab, SettingsTab::Transactions);
    assert!(result.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::ListBatches)
    )));
}

#[test]
fn undo_report_is_retained_for_the_transactions_page() {
    let (_root, mut state) = test_state("undo-report");
    let report = fs_core::UndoReport {
        restored: 3,
        renamed: 1,
        restored_bytes: 4096,
        missing: vec!["C:/Nest/收件箱/文档/a.pdf (locked)".into()],
        batches_left: 2,
    };
    state.reduce(
        Event::Worker(WorkerEvent {
            request_id: 77,
            result: Ok(WorkerResult::Undone(report)),
        }),
        100,
    );
    let saved = state.last_undo_report.as_ref().unwrap();
    assert_eq!(saved.restored, 3);
    assert_eq!(saved.restored_bytes, 4096);
    assert_eq!(saved.missing.len(), 1);
}

#[test]
fn undo_all_requires_second_confirmation_click() {
    let (_root, mut state) = test_state("undo-all-confirm");
    state.ui.route = Route::Settings;
    state.ui.settings_tab = SettingsTab::Desktop;
    let click = |state: &mut AppState, now| {
        state.reduce(
            Event::Window(WindowEvent::PointerDown {
                target: WindowTarget::Overlay,
                x: 100.0,
                y: 305.0,
                button: nestdesk_native::messages::MouseButton::Left,
            }),
            now,
        );
        state.reduce(
            Event::Window(WindowEvent::PointerUp {
                target: WindowTarget::Overlay,
                x: 100.0,
                y: 305.0,
                button: nestdesk_native::messages::MouseButton::Left,
            }),
            now,
        )
    };
    let first = click(&mut state, 1_000);
    assert!(!first.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::UndoAll)
    )));
    assert!(state.ui.undo_all_armed_until > 1_000);

    let second = click(&mut state, 1_500);
    assert!(second.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::UndoAll)
    )));
    assert_eq!(state.ui.undo_all_armed_until, 0);
}

#[test]
fn yaml_export_emits_atomic_text_effect() {
    let (_root, mut state) = test_state("yaml-export");
    let request = state.allocate_request_id();
    state.workers.pending.insert(request, "export-yaml");
    let result = state.reduce(
        Event::Worker(WorkerEvent {
            request_id: request,
            result: Ok(WorkerResult::Yaml("groups: []".into())),
        }),
        100,
    );
    assert_eq!(state.yaml_text, "groups: []");
    assert!(result.effects.iter().any(|effect| matches!(
        effect,
        Effect::WriteTextFile { text, .. } if text == "groups: []"
    )));
}

#[test]
fn dock_click_launches_the_hovered_item() {
    let (_root, mut state) = test_state("dock-click");
    state.dock_items = vec![nestdesk_native::app::DockItem {
        name: "Explorer".into(),
        launch: "shell:AppsFolder\\Explorer".into(),
        running: true,
    }];
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Dock,
            x: 700.0,
            y: 1_010.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        1,
    );
    let result = state.reduce(
        Event::Window(WindowEvent::PointerUp {
            target: WindowTarget::Dock,
            x: 700.0,
            y: 1_010.0,
            button: nestdesk_native::messages::MouseButton::Left,
        }),
        2,
    );
    assert!(result.effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchApp(spec) if spec == "shell:AppsFolder\\Explorer"
    )));
}

#[test]
fn control_center_open_refreshes_system_state_on_worker() {
    let (_root, mut state) = test_state("control-center");
    let opened = state.reduce(Event::Tray(TrayCommand::OpenControlCenter), 1);
    assert_eq!(state.ui.route, Route::ControlCenter);
    assert!(opened
        .effects
        .iter()
        .any(|effect| matches!(effect, Effect::FocusOverlay)));
    assert!(opened.effects.iter().any(|effect| matches!(
        effect,
        Effect::Submit(command)
            if matches!(command.payload, nestdesk_native::messages::CommandPayload::RefreshControlCenter)
    )));

    let request = state.allocate_request_id();
    state.workers.pending.insert(request, "control-center");
    state.reduce(
        Event::Worker(WorkerEvent {
            request_id: request,
            result: Ok(WorkerResult::ControlCenter(
                nestdesk_native::app::ControlCenterState {
                    volume: Some(0.42),
                    brightness: Some(67),
                    power_mode: 1,
                    ..Default::default()
                },
            )),
        }),
        2,
    );
    assert_eq!(state.ui.control_center.volume, Some(0.42));
    assert_eq!(state.ui.control_center.brightness, Some(67));
    assert_eq!(state.ui.control_center.power_mode, 1);
}
