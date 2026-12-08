#![allow(
    dead_code,
    unused_imports,
    clippy::enum_variant_names,
    clippy::useless_conversion,
    clippy::unnecessary_sort_by,
    clippy::unnecessary_cast,
    clippy::type_complexity,
    clippy::ptr_arg,
    clippy::upper_case_acronyms
)]

#[path = "../src/ai.rs"]
mod ai;
#[path = "../src/app.rs"]
mod app;
#[path = "../src/core_service.rs"]
mod core_service;
#[path = "../src/disk.rs"]
mod disk;
#[path = "../src/fs_core.rs"]
mod fs_core;
#[path = "../src/layer.rs"]
mod layer;
#[path = "../src/messages.rs"]
mod messages;
#[path = "../src/radar.rs"]
mod radar;
#[path = "../src/settings.rs"]
mod settings;
#[path = "../src/store.rs"]
mod store;

// app.rs 的 UI action 分派在独立契约测试中由真实 ui 模块覆盖；本 worker
// 集成测试只提供最小 stub，避免把渲染层拖进无头测试。
mod ui {
    use crate::app::SurfaceId;
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum UiAction {
        DragSurface(SurfaceId),
        CollectDesktop,
        PreviewDesktop,
        PreviewDownloads,
        UndoLast,
        UndoAll,
        ToggleGroup(String),
        OpenPath(String),
        RevealPath(String),
        IngestPaths(Vec<String>),
        SaveUrl(String),
        AddTodo(String),
        RequestAddTodo,
        ToggleTodo(usize),
        DeleteTodo(usize),
        SaveNote(String),
        FocusNote,
        FocusTodoInput,
        OpenRadar(String),
        RadarToTodo(usize),
        CycleTheme,
    }
    pub mod shelf {
        use crate::{app::AppState, ui::UiAction};
        pub fn action_at_with_button(
            _state: &AppState,
            _rect: crate::app::CardRect,
            _point: (f32, f32),
            _secondary: bool,
        ) -> Option<UiAction> {
            None
        }
    }
    pub mod widgets {
        use crate::{app::AppState, ui::UiAction};
        pub fn action_at(
            _surface: crate::app::SurfaceId,
            _rect: crate::app::CardRect,
            _state: &AppState,
            _point: (f32, f32),
            _secondary: bool,
        ) -> Option<UiAction> {
            None
        }
    }
}

mod overlay_ui {
    use crate::app::{AppState, SettingsTab};
    #[derive(Clone, Debug, PartialEq)]
    pub enum OverlayAction {
        SelectSearch(usize),
        SettingsTab(SettingsTab),
        ToggleWatch,
        ToggleRadar,
        VolumeDown,
        VolumeUp,
        SetVolume(f32),
        BrightnessDown,
        BrightnessUp,
        SetBrightness(u8),
        CyclePower,
        MediaPrevious,
        MediaPlayPause,
        MediaNext,
        SaveText,
        CancelText,
        Close,
        CollectDesktop,
        ConfirmIngestPreview,
        CancelIngestPreview,
        UndoLast,
        UndoAll,
        CycleTheme,
        CycleWallpaper,
        PickWallpaper,
        ResetWallpaper,
        ToggleFocus,
        CycleAccent,
        EditAccent,
        ResetAccent,
        DismissOnboarding,
        StartOnboarding,
        SuggestPlan,
        ApplyPlan,
        AddRuleGroup,
        ExportYaml,
        ImportYaml,
        RefreshBatches,
        ToggleBatch(String),
        UndoSelectedBatches,
        RefreshDuplicates,
        ToggleDuplicate(String),
        ArchiveSelectedDuplicates,
        ToggleKeepNewest,
        ScanDisk,
        DrillDisk(String),
        RefreshRadar,
        AddRadarFeed,
        RadarIntervalDown,
        RadarIntervalUp,
        ClassifyAi,
        EditAiBaseUrl,
        EditAiModel,
        ApplyAi,
        RefreshWeekly,
        ExportWeekly,
        ToggleAutostart,
        ToggleContextMenu,
        LaunchLegacy,
    }
    pub fn visible_search_limit(results: &[crate::app::SearchResult]) -> usize {
        results.len()
    }
    pub fn action_at(_state: &AppState, _point: (f32, f32)) -> Option<OverlayAction> {
        None
    }
}

mod shell {
    pub mod control_center {
        pub fn refresh(_state: &mut crate::app::ControlCenterState) {}
    }
    pub mod app_catalog {
        pub fn cached() -> Vec<()> {
            Vec::new()
        }
    }
    pub mod search {
        use crate::{
            app::TodoItem,
            fs_core::{DeskItem, GroupStat},
            radar::FeedItem,
        };
        pub struct SearchSources<'a> {
            pub apps: &'a [()],
            pub files: &'a [DeskItem],
            pub nest: &'a [GroupStat],
            pub todos: &'a [TodoItem],
            pub radar: &'a [FeedItem],
        }
        pub fn search(
            _query: &str,
            _sources: SearchSources<'_>,
            _limit: usize,
        ) -> Vec<crate::app::SearchResult> {
            Vec::new()
        }
    }
    pub mod system_controls {
        #[derive(Clone, Copy, Debug, serde::Serialize)]
        pub enum MediaCommand {
            PlayPause,
            Next,
            Previous,
            Stop,
        }
    }
}

use core_service::CoreService;
use messages::{Command, CommandPayload, Event, WatchStatus, WorkerEvent, WorkerResult};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

struct Harness {
    root: PathBuf,
    data_dir: PathBuf,
    cfg: fs_core::Config,
    service: CoreService,
    events: Receiver<Event>,
}

impl Harness {
    fn new(auto_watch: bool) -> Self {
        Self::new_with_setup(auto_watch, |_| {})
    }

    fn new_with_setup(auto_watch: bool, setup: impl FnOnce(&Path)) -> Self {
        let root = unique_dir("core-service");
        let data_dir = root.join("data");
        let desktop = root.join("desktop");
        let inbox = root.join("inbox");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::create_dir_all(&inbox).unwrap();
        setup(&root);
        let cfg = fs_core::Config {
            desktop,
            inbox_root: inbox,
            journal: data_dir.join("journal.jsonl"),
            groups: None,
        };
        let mut initial = settings::settings_defaults();
        initial.auto_watch = auto_watch;
        let (tx, events) = channel();
        let service = CoreService::start(cfg.clone(), initial, tx).unwrap();
        Self {
            root,
            data_dir,
            cfg,
            service,
            events,
        }
    }

    fn submit(&self, request_id: u64, payload: CommandPayload) -> Result<(), String> {
        self.service.submit(Command {
            request_id,
            payload,
        })
    }

    fn recv(&self) -> WorkerEvent {
        loop {
            match self.events.recv_timeout(Duration::from_secs(5)) {
                Ok(Event::Worker(event)) => return event,
                Ok(_) => continue,
                Err(error) => panic!("timed out waiting for worker event: {error}"),
            }
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn unique_dir(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "nestdesk-{tag}-{}-{nanos}-{seq}",
        std::process::id()
    ))
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

mod core_service_worker_tests {
    use super::*;

    #[test]
    fn preview_download_staging_reads_completed_files_without_moving_them() {
        let h = Harness::new(false);
        let staging = h.data_dir.join("DownloadStaging");
        std::fs::create_dir_all(&staging).unwrap();
        let downloaded = staging.join("cloud-report.pdf");
        write_file(&downloaded, b"downloaded bytes");
        h.submit(12, CommandPayload::PreviewDownloads).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::IngestPreview(preview) => {
                assert_eq!(preview.ready, 1);
                assert_eq!(preview.items[0].group.as_deref(), Some("文档"));
                assert_eq!(preview.items[0].size_bytes, 16);
            }
            other => panic!("expected IngestPreview, got {other:?}"),
        }
        assert_eq!(std::fs::read(&downloaded).unwrap(), b"downloaded bytes");
        assert!(!h.cfg.journal.exists());
    }

    #[test]
    fn custom_wallpaper_is_copied_into_managed_storage() {
        let h = Harness::new(false);
        let source = h.root.join("selected.png");
        write_file(&source, b"selected wallpaper bytes");
        h.submit(
            41,
            CommandPayload::SetCustomWallpaper {
                path: source.to_string_lossy().to_string(),
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::WallpaperSaved(wallpaper) => {
                assert_eq!(wallpaper.preset, "custom");
                let path = PathBuf::from(wallpaper.custom_path.unwrap());
                assert_eq!(std::fs::read(&path).unwrap(), b"selected wallpaper bytes");
                assert!(path.starts_with(&h.data_dir));
            }
            other => panic!("expected WallpaperSaved, got {other:?}"),
        }
    }

    #[test]
    fn preview_ingest_returns_plan_without_moving_files_or_creating_journal() {
        let h = Harness::new(false);
        let source = h.cfg.desktop.join("report.txt");
        write_file(&source, b"contents");
        h.submit(
            9,
            CommandPayload::PreviewIngest {
                paths: vec![source.to_string_lossy().into_owned()],
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::IngestPreview(preview) => {
                assert_eq!(preview.ready, 1);
                assert_eq!(preview.items[0].group.as_deref(), Some("文档"));
                assert!(preview.items[0]
                    .destination
                    .as_deref()
                    .unwrap()
                    .ends_with("report.txt"));
            }
            other => panic!("expected IngestPreview, got {other:?}"),
        }
        assert_eq!(std::fs::read(&source).unwrap(), b"contents");
        assert!(std::fs::read_dir(&h.cfg.inbox_root)
            .unwrap()
            .next()
            .is_none());
        assert!(!h.cfg.journal.exists());
    }

    #[test]
    fn snapshot_replies_with_the_same_request_id() {
        let h = Harness::new(false);
        write_file(&h.cfg.desktop.join("a.txt"), b"a");
        h.submit(41, CommandPayload::Snapshot).unwrap();
        let event = h.recv();
        assert_eq!(event.request_id, 41);
        match event.result.unwrap() {
            WorkerResult::Snapshot(snapshot) => assert_eq!(snapshot.desktop_files, 1),
            other => panic!("expected Snapshot, got {other:?}"),
        }
    }

    #[test]
    fn worker_executes_commands_serially_in_submission_order() {
        let h = Harness::new(false);
        h.submit(100, CommandPayload::Snapshot).unwrap();
        h.submit(101, CommandPayload::DeskItems).unwrap();
        assert_eq!(h.recv().request_id, 100);
        assert_eq!(h.recv().request_id, 101);
    }

    #[test]
    fn url_sentinel_is_dispatched_to_downloader_not_filesystem() {
        let h = Harness::new(false);
        h.submit(
            7,
            CommandPayload::Ingest {
                paths: vec!["@url|not-a-url".into()],
            },
        )
        .unwrap();
        let error = h.recv().result.expect_err("invalid URL must fail");
        assert!(error.contains("not an http(s) link"), "{error}");
        assert!(!error.contains("文件不存在"), "{error}");
    }

    #[test]
    fn ingest_and_undo_last_round_trip_the_file() {
        let h = Harness::new(false);
        let source = h.cfg.desktop.join("a.png");
        write_file(&source, b"png");
        h.submit(
            1,
            CommandPayload::Ingest {
                paths: vec![source.to_string_lossy().into_owned()],
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Ingested(result) => {
                assert_eq!(result.moved.len(), 1);
                assert!(result.failed.is_empty());
            }
            other => panic!("expected Ingested, got {other:?}"),
        }
        assert!(!source.exists());
        h.submit(2, CommandPayload::UndoLast).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Undone(report) => {
                assert_eq!(report.restored, 1);
                assert!(report.missing.is_empty());
            }
            other => panic!("expected Undone, got {other:?}"),
        }
        assert!(source.exists());
    }

    #[test]
    fn command_error_does_not_kill_the_worker() {
        let h = Harness::new(false);
        h.submit(
            1,
            CommandPayload::Ingest {
                paths: vec![h
                    .cfg
                    .desktop
                    .join("missing.txt")
                    .to_string_lossy()
                    .into_owned()],
            },
        )
        .unwrap();
        assert!(h.recv().result.is_err());
        h.submit(2, CommandPayload::Snapshot).unwrap();
        assert!(matches!(
            h.recv().result.unwrap(),
            WorkerResult::Snapshot(_)
        ));
    }

    #[test]
    fn save_note_and_todos_are_persisted_and_capped_at_one_hundred() {
        let h = Harness::new(false);
        h.submit(
            1,
            CommandPayload::SaveNote {
                text: "hello".into(),
            },
        )
        .unwrap();
        assert!(matches!(h.recv().result.unwrap(), WorkerResult::NoteSaved));
        assert_eq!(
            std::fs::read_to_string(h.data_dir.join("note.txt")).unwrap(),
            "hello"
        );

        let todos = (0..105)
            .map(|index| app::TodoItem {
                text: format!("todo-{index}"),
                done: false,
                created: index,
            })
            .collect();
        h.submit(2, CommandPayload::SaveTodos { todos }).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::TodosSaved(saved) => assert_eq!(saved.len(), 100),
            other => panic!("expected TodosSaved, got {other:?}"),
        }
        let raw = std::fs::read_to_string(h.data_dir.join("todo.json")).unwrap();
        let persisted: Vec<app::TodoItem> = serde_json::from_str(&raw).unwrap();
        assert_eq!(persisted.len(), 100);
    }

    #[test]
    fn radar_to_todo_inserts_at_the_head_and_persists() {
        let h = Harness::new(false);
        h.submit(
            1,
            CommandPayload::RadarToTodo {
                title: "Rust".into(),
                link: "https://example.test/rust".into(),
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::TodosSaved(saved) => {
                assert_eq!(saved.len(), 1);
                assert_eq!(saved[0].text, "Rust — https://example.test/rust");
            }
            other => panic!("expected TodosSaved, got {other:?}"),
        }
        let raw = std::fs::read_to_string(h.data_dir.join("todo.json")).unwrap();
        assert!(raw.contains("https://example.test/rust"));
    }

    #[test]
    fn apply_ai_rejects_paths_outside_the_current_desktop_whitelist() {
        let h = Harness::new(false);
        let outside = h.root.join("outside.txt");
        write_file(&outside, b"outside");
        let suggestion = ai::AiSuggestion {
            path: outside.to_string_lossy().into_owned(),
            name: "outside.txt".into(),
            group: "文档".into(),
            reason: String::new(),
        };
        h.submit(
            1,
            CommandPayload::ApplyAi {
                suggestions: vec![suggestion],
            },
        )
        .unwrap();
        assert!(h.recv().result.is_err());
        assert!(outside.exists());
    }

    #[test]
    fn apply_ai_sanitizes_group_before_moving_a_whitelisted_file() {
        let h = Harness::new(false);
        let source = h.cfg.desktop.join("report.pdf");
        write_file(&source, b"pdf");
        let suggestion = ai::AiSuggestion {
            path: source.to_string_lossy().into_owned(),
            name: "report.pdf".into(),
            group: "../../evil".into(),
            reason: String::new(),
        };
        h.submit(
            1,
            CommandPayload::ApplyAi {
                suggestions: vec![suggestion],
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Ingested(result) => {
                assert_eq!(result.moved.len(), 1);
                assert_eq!(result.moved[0].group, "其他");
            }
            other => panic!("expected Ingested, got {other:?}"),
        }
        assert!(!source.exists());
        assert_eq!(fs_core::read_entries(&h.cfg).len(), 1);
    }

    #[test]
    fn watch_tick_seeds_disabled_baseline_without_moving_files() {
        let h = Harness::new(false);
        let baseline = h.cfg.desktop.join("baseline.txt");
        write_file(&baseline, b"baseline");
        h.submit(1, CommandPayload::WatchTick).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::WatchStatus(status) => {
                assert!(!status.enabled);
                assert_eq!(status.last_moved, 0);
                assert!(status.last_tick_ms > 0);
            }
            other => panic!("expected WatchStatus, got {other:?}"),
        }
        assert!(baseline.exists());
    }

    #[test]
    fn watch_tick_moves_only_new_files_after_two_stable_rounds() {
        let h = Harness::new_with_setup(true, |root| {
            write_file(&root.join("desktop/baseline.txt"), b"baseline");
        });
        let baseline = h.cfg.desktop.join("baseline.txt");
        let new_file = h.cfg.desktop.join("new.txt");
        write_file(&new_file, b"new");

        h.submit(1, CommandPayload::WatchTick).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::WatchStatus(status) => assert_eq!(status.last_moved, 0),
            other => panic!("expected WatchStatus, got {other:?}"),
        }
        assert!(new_file.exists());

        h.submit(2, CommandPayload::WatchTick).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::WatchStatus(status) => assert_eq!(status.last_moved, 1),
            other => panic!("expected WatchStatus, got {other:?}"),
        }
        assert!(!new_file.exists());
        assert!(baseline.exists());
    }

    #[test]
    fn disk_scan_reports_truncation_at_the_node_limit() {
        let h = Harness::new(false);
        write_file(&h.root.join("scan/a.txt"), b"a");
        write_file(&h.root.join("scan/b.txt"), b"b");
        h.submit(
            1,
            CommandPayload::ScanDisk {
                root: h.root.join("scan"),
                max_nodes: 1,
                max_ms: 1_000,
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::DiskScanned(scan) => assert!(scan.truncated),
            other => panic!("expected DiskScanned, got {other:?}"),
        }
    }

    #[test]
    fn duplicates_can_be_scanned_and_archived_by_current_sha() {
        let h = Harness::new(false);
        write_file(&h.cfg.inbox_root.join("a.bin"), b"same");
        write_file(&h.cfg.inbox_root.join("b.bin"), b"same");
        h.submit(1, CommandPayload::FindDuplicates).unwrap();
        let sha = match h.recv().result.unwrap() {
            WorkerResult::Duplicates(sets) => {
                assert_eq!(sets.len(), 1);
                sets[0].sha.clone()
            }
            other => panic!("expected Duplicates, got {other:?}"),
        };
        h.submit(
            2,
            CommandPayload::ArchiveDuplicates {
                shas: vec![sha],
                keep_newest: true,
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Ingested(result) => assert_eq!(result.moved.len(), 1),
            other => panic!("expected Ingested, got {other:?}"),
        }
    }

    #[test]
    fn invalid_yaml_import_returns_the_parser_error() {
        let h = Harness::new(false);
        h.submit(
            1,
            CommandPayload::ImportYaml {
                text: "groups:\n  - name: ../../evil\n    exts: [zip]\n".into(),
            },
        )
        .unwrap();
        assert!(h.recv().result.is_err());
    }

    #[test]
    fn settings_save_propagates_persistence_errors() {
        let h = Harness::new(false);
        std::fs::remove_dir_all(&h.data_dir).unwrap();
        std::fs::write(&h.data_dir, b"not a directory").unwrap();
        h.submit(
            1,
            CommandPayload::SaveSettings {
                settings: settings::settings_defaults(),
            },
        )
        .unwrap();
        assert!(h.recv().result.is_err());
    }

    #[test]
    fn shutdown_replies_once_and_then_rejects_new_commands() {
        let h = Harness::new(false);
        h.submit(99, CommandPayload::Shutdown).unwrap();
        let event = h.recv();
        assert_eq!(event.request_id, 99);
        assert!(matches!(event.result.unwrap(), WorkerResult::Unit));
        std::thread::sleep(Duration::from_millis(100));
        assert!(h
            .service
            .submit(Command {
                request_id: 100,
                payload: CommandPayload::Snapshot
            })
            .is_err());
    }

    #[test]
    fn watch_status_is_the_frozen_public_shape() {
        let status = WatchStatus {
            enabled: true,
            last_tick_ms: 123,
            last_moved: 2,
        };
        assert!(status.enabled);
        assert_eq!(status.last_tick_ms, 123);
        assert_eq!(status.last_moved, 2);
        let _: Sender<Event> = channel().0;
    }

    #[test]
    fn collect_list_and_undo_selected_batches_round_trip() {
        let h = Harness::new(false);
        write_file(&h.cfg.desktop.join("a.png"), b"a");
        write_file(&h.cfg.desktop.join("b.pdf"), b"b");
        h.submit(1, CommandPayload::CollectDesktop).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Ingested(result) => assert_eq!(result.moved.len(), 2),
            other => panic!("expected Ingested, got {other:?}"),
        }
        h.submit(2, CommandPayload::ListBatches).unwrap();
        let batch = match h.recv().result.unwrap() {
            WorkerResult::Batches(batches) => {
                assert_eq!(batches.len(), 1);
                batches[0].batch.clone()
            }
            other => panic!("expected Batches, got {other:?}"),
        };
        h.submit(
            3,
            CommandPayload::UndoBatches {
                batches: vec![batch],
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Undone(report) => assert_eq!(report.restored, 2),
            other => panic!("expected Undone, got {other:?}"),
        }
        assert!(h.cfg.desktop.join("a.png").exists());
        assert!(h.cfg.desktop.join("b.pdf").exists());
    }

    #[test]
    fn desk_items_suggestions_yaml_and_weekly_report_are_served() {
        let h = Harness::new(false);
        write_file(&h.cfg.desktop.join("drawing.dwg"), b"dwg");
        h.submit(1, CommandPayload::DeskItems).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::DeskItems(items) => assert_eq!(items.len(), 1),
            other => panic!("expected DeskItems, got {other:?}"),
        }
        h.submit(2, CommandPayload::SuggestPlan { threshold: 1 })
            .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::SuggestPlan(plan) => {
                assert!(plan.suggested.iter().any(|group| group.name == "CAD图纸"))
            }
            other => panic!("expected SuggestPlan, got {other:?}"),
        }
        h.submit(3, CommandPayload::ExportYaml).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::Yaml(text) => assert!(text.starts_with("groups:\n")),
            other => panic!("expected Yaml, got {other:?}"),
        }
        h.submit(4, CommandPayload::WeeklyReport).unwrap();
        assert!(matches!(
            h.recv().result.unwrap(),
            WorkerResult::WeeklyReport(_)
        ));
    }

    #[test]
    fn clear_radar_persists_an_empty_store() {
        let h = Harness::new(false);
        let path = h.data_dir.join("radar.json");
        write_file(
        &path,
        br#"{"items":[{"title":"old","link":"https://example.test/old","summary":"","source":"","ts":1}],"last_fetch":1,"last_error":"","fetch_count":1}"#,
    );
        h.submit(1, CommandPayload::ClearRadar).unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::RadarStore(store) => assert!(store.items.is_empty()),
            other => panic!("expected RadarStore, got {other:?}"),
        }
        let persisted: radar::RadarStore =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(persisted.items.is_empty());
    }

    #[test]
    fn save_settings_normalizes_groups_alpha_and_radar_feeds() {
        let h = Harness::new(false);
        let mut next = settings::settings_defaults();
        next.groups = vec![settings::GroupRule {
            name: "../../evil".into(),
            exts: vec![" .PDF ".into(), "bad/ext".into()],
        }];
        next.alpha.insert("shelf".into(), 999);
        next.radar.feeds = vec![" https://example.test/feed ".into()];
        h.submit(1, CommandPayload::SaveSettings { settings: next })
            .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::SettingsSaved(saved) => {
                assert_eq!(saved.groups[0].name, "其他");
                assert!(saved.groups.iter().any(|group| group.name == "其他"));
                assert_eq!(saved.groups[0].exts, vec!["pdf".to_string()]);
                assert_eq!(saved.alpha.get("shelf"), Some(&250));
                assert_eq!(
                    saved.radar.feeds,
                    vec!["https://example.test/feed".to_string()]
                );
            }
            other => panic!("expected SettingsSaved, got {other:?}"),
        }
        let raw = std::fs::read_to_string(h.data_dir.join("settings.json")).unwrap();
        assert!(raw.contains("https://example.test/feed"));
    }

    #[test]
    fn radar_and_ai_validation_errors_do_not_stop_the_worker() {
        let h = Harness::new(false);
        h.submit(1, CommandPayload::FetchRadar).unwrap();
        assert!(h.recv().result.is_err());
        h.submit(2, CommandPayload::ClassifyAi { files: vec![] })
            .unwrap();
        assert!(h.recv().result.is_err());
        h.submit(3, CommandPayload::Snapshot).unwrap();
        assert!(matches!(
            h.recv().result.unwrap(),
            WorkerResult::Snapshot(_)
        ));
    }

    #[test]
    fn export_and_import_bundle_round_trip_note() {
        let h = Harness::new(false);
        h.submit(
            1,
            CommandPayload::SaveNote {
                text: "bundle-note".into(),
            },
        )
        .unwrap();
        assert!(matches!(h.recv().result.unwrap(), WorkerResult::NoteSaved));
        let bundle = h.root.join("bundle");
        h.submit(
            2,
            CommandPayload::ExportBundle {
                destination: bundle.clone(),
            },
        )
        .unwrap();
        match h.recv().result.unwrap() {
            WorkerResult::BundleExported(path) => assert_eq!(path, bundle),
            other => panic!("expected BundleExported, got {other:?}"),
        }
        std::fs::remove_file(h.data_dir.join("note.txt")).unwrap();
        h.submit(3, CommandPayload::ImportBundle { source: bundle })
            .unwrap();
        assert!(matches!(
            h.recv().result.unwrap(),
            WorkerResult::BundleImported(_)
        ));
        assert_eq!(
            std::fs::read_to_string(h.data_dir.join("note.txt")).unwrap(),
            "bundle-note"
        );
    }
}
