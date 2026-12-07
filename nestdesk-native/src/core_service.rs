//! CoreService — one serial worker for every filesystem, network and integration command.
//!
//! The UI thread only submits `Command`s and receives `WorkerEvent`s.  Long-running work
//! never runs on the UI thread, and every command is mapped back to its original request id.

use crate::ai;
use crate::disk;
use crate::fs_core;
use crate::messages::{Command, CommandPayload, Event, WatchStatus, WorkerEvent, WorkerResult};
use crate::radar;
use crate::settings::{self, AppSettings};
use crate::store::Store;
use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_INGEST_PATHS: usize = 20_000;
const MAX_TREE_NODES: u64 = 200_000;
const MAX_TREE_MS: u64 = 15_000;
const MAX_TOP_LEVEL_ENTRIES: usize = 100_000;
const MAX_JOURNAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_JOURNAL_ENTRIES: usize = 200_000;
const MAX_HISTORY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_EXPORT_NODES: u64 = 1_000_000;
const MAX_EXPORT_MS: u64 = 30_000;
const MAX_AI_FILES: usize = 1_000;
const MAX_AI_REQUEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_RADAR_FEEDS: usize = 20;
const MAX_RADAR_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const RADAR_SOURCE_TIMEOUT_SECS: u64 = 20;
const RADAR_OVERALL_TIMEOUT: Duration = Duration::from_secs(240);
const MAX_TODOS: usize = 100;
const MAX_SETTINGS_GROUPS: usize = 512;
const MAX_SETTINGS_EXTS_TOTAL: usize = 50_000;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub struct CoreService {
    command_tx: Sender<Command>,
}

impl CoreService {
    pub fn start(
        mut config: fs_core::Config,
        settings: AppSettings,
        event_tx: Sender<Event>,
    ) -> Result<Self, String> {
        let settings = normalize_settings(settings)?;
        if config.groups.is_none() {
            config.groups = Some(
                settings
                    .groups
                    .iter()
                    .map(|group| (group.name.clone(), group.exts.clone()))
                    .collect(),
            );
        }
        let data_dir = config
            .journal
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        fs::create_dir_all(&data_dir)
            .map_err(|error| format!("create CoreService data directory failed: {error}"))?;

        let store = Store::new(data_dir);
        let watch_active = settings.auto_watch;
        let watch_state = if watch_active {
            fs_core::WatchState::seed(&config.desktop)
        } else {
            fs_core::WatchState::default()
        };
        let worker = Worker {
            config,
            settings,
            store,
            event_tx,
            watch_state,
            watch_active,
            last_tick_ms: 0,
            last_moved: 0,
        };
        let (command_tx, command_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("nestdesk-core-service".to_string())
            .spawn(move || worker.run(command_rx))
            .map_err(|error| format!("spawn CoreService worker failed: {error}"))?;
        Ok(Self { command_tx })
    }

    pub fn submit(&self, command: Command) -> Result<(), String> {
        self.command_tx
            .send(command)
            .map_err(|_| "CoreService worker is stopped".to_string())
    }
}

struct Worker {
    config: fs_core::Config,
    settings: AppSettings,
    store: Store,
    event_tx: Sender<Event>,
    watch_state: fs_core::WatchState,
    watch_active: bool,
    last_tick_ms: u64,
    last_moved: usize,
}

impl Worker {
    fn run(mut self, commands: Receiver<Command>) {
        while let Ok(command) = commands.recv() {
            let request_id = command.request_id;
            let shutdown = matches!(&command.payload, CommandPayload::Shutdown);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.execute(command.payload)
            }))
            .unwrap_or_else(|_| Err("CoreService command panicked".to_string()));
            let event = Event::Worker(WorkerEvent { request_id, result });
            if self.event_tx.send(event).is_err() {
                break;
            }
            if shutdown {
                break;
            }
        }
    }

    fn execute(&mut self, payload: CommandPayload) -> Result<WorkerResult, String> {
        match payload {
            CommandPayload::Snapshot => {
                ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                ensure_top_level_budget(&self.config.inbox_root, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                Ok(WorkerResult::Snapshot(fs_core::snapshot(&self.config)))
            }
            CommandPayload::Ingest { paths } => {
                if paths.len() > MAX_INGEST_PATHS {
                    return Err(format!(
                        "ingest accepts at most {MAX_INGEST_PATHS} paths per command"
                    ));
                }
                let groups = self.groups();
                let mut files = Vec::new();
                let mut downloads = Vec::new();
                for path in paths {
                    if let Some(url) = path.strip_prefix("@url|") {
                        downloads.push(fs_core::save_url(&self.config, &groups, url));
                    } else {
                        files.push(path);
                    }
                }
                ensure_paths_budget(&files, MAX_TREE_NODES, MAX_TREE_MS)?;
                let mut report = fs_core::ingest(&self.config, files);
                for downloaded in downloads {
                    if report.moved.is_empty() && report.failed.is_empty() {
                        report.batch = downloaded.batch.clone();
                    }
                    report.moved.extend(downloaded.moved);
                    report.failed.extend(downloaded.failed);
                }
                ingest_result(report)
            }
            CommandPayload::PreviewIngest { paths } => {
                if paths.len() > MAX_INGEST_PATHS {
                    return Err(format!("preview accepts at most {MAX_INGEST_PATHS} paths"));
                }
                ensure_paths_budget(&paths, MAX_TREE_NODES, MAX_TREE_MS)?;
                Ok(WorkerResult::IngestPreview(fs_core::preview_ingest(
                    &self.config,
                    &paths,
                )))
            }
            CommandPayload::PreviewDesktop => {
                ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                let paths = fs_core::desktop_paths(&self.config, MAX_TOP_LEVEL_ENTRIES)
                    .map_err(|error| format!("读取桌面预演清单失败: {error}"))?;
                Ok(WorkerResult::IngestPreview(fs_core::preview_ingest(
                    &self.config,
                    &paths,
                )))
            }
            CommandPayload::PreviewDownloads => {
                let staging = self.store.download_staging_dir();
                let paths = fs_core::preview_directory(&staging, MAX_TOP_LEVEL_ENTRIES)
                    .map_err(|error| format!("读取下载暂存目录失败: {error}"))?;
                Ok(WorkerResult::IngestPreview(fs_core::preview_ingest(
                    &self.config,
                    &paths,
                )))
            }
            CommandPayload::CollectDesktop => {
                ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                let result = fs_core::collect_desktop(&self.config);
                ingest_result(result)
            }
            CommandPayload::UndoLast => {
                ensure_journal_budget(&self.config)?;
                Ok(WorkerResult::Undone(fs_core::undo_last(&self.config)))
            }
            CommandPayload::UndoAll => {
                ensure_journal_budget(&self.config)?;
                Ok(WorkerResult::Undone(fs_core::undo_all(&self.config)))
            }
            CommandPayload::UndoBatches { batches } => {
                ensure_journal_budget(&self.config)?;
                if batches.len() > MAX_JOURNAL_ENTRIES {
                    return Err("too many batch ids".into());
                }
                Ok(WorkerResult::Undone(fs_core::undo_batches(
                    &self.config,
                    batches,
                )))
            }
            CommandPayload::DeskItems => {
                ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                Ok(WorkerResult::DeskItems(fs_core::desk_items(
                    &self.config,
                    &self.groups(),
                )))
            }
            CommandPayload::SuggestPlan { threshold } => {
                ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                ensure_top_level_budget(&self.config.inbox_root, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
                Ok(WorkerResult::SuggestPlan(fs_core::suggest_plan(
                    &self.config,
                    threshold.min(10_000),
                )))
            }
            CommandPayload::ExportYaml => {
                Ok(WorkerResult::Yaml(fs_core::export_yaml(&self.groups())))
            }
            CommandPayload::ImportYaml { text } => {
                if text.len() > MAX_AI_REQUEST_BYTES {
                    return Err("YAML input is too large".into());
                }
                let imported = fs_core::import_yaml(&text)?;
                if imported.is_empty() {
                    return Err("未解析出任何归纳文件夹规则".into());
                }
                let mut next = self.settings.clone();
                next.groups = imported
                    .into_iter()
                    .map(|(name, exts)| settings::GroupRule { name, exts })
                    .collect();
                let next = normalize_settings(next)?;
                self.persist_settings(next)
            }
            CommandPayload::SaveSettings { settings } => {
                let normalized = normalize_settings(settings)?;
                self.persist_settings(normalized)
            }
            CommandPayload::SetCustomWallpaper { path } => {
                let destination = self.store.save_custom_wallpaper(Path::new(&path))?;
                Ok(WorkerResult::WallpaperSaved(
                    crate::app::WallpaperSettings {
                        preset: "custom".into(),
                        custom_path: Some(destination.to_string_lossy().to_string()),
                    },
                ))
            }
            CommandPayload::ListBatches => {
                ensure_journal_budget(&self.config)?;
                Ok(WorkerResult::Batches(fs_core::list_batches(&self.config)))
            }
            CommandPayload::FindDuplicates => {
                ensure_tree_budget(&self.config.inbox_root, MAX_TREE_NODES, MAX_TREE_MS)?;
                Ok(WorkerResult::Duplicates(fs_core::find_dups(
                    &self.config.inbox_root,
                )?))
            }
            CommandPayload::ArchiveDuplicates { shas, keep_newest } => {
                if shas.is_empty() {
                    return ingest_result(fs_core::archive_dups(&self.config, &[], keep_newest));
                }
                if shas.len() > MAX_JOURNAL_ENTRIES {
                    return Err("too many duplicate hashes".into());
                }
                ensure_tree_budget(&self.config.inbox_root, MAX_TREE_NODES, MAX_TREE_MS)?;
                let current = fs_core::find_dups(&self.config.inbox_root)?;
                let selected: Vec<fs_core::DupSet> = current
                    .into_iter()
                    .filter(|set| shas.iter().any(|sha| sha == &set.sha))
                    .collect();
                let result = fs_core::archive_dups(&self.config, &selected, keep_newest);
                ingest_result(result)
            }
            CommandPayload::ScanDisk {
                root,
                max_nodes,
                max_ms,
            } => {
                let metadata = fs::metadata(&root)
                    .map_err(|error| format!("disk scan root is unavailable: {error}"))?;
                if !metadata.is_dir() {
                    return Err("disk scan root must be a directory".into());
                }
                let max_nodes = max_nodes.clamp(1, 2_000_000);
                let max_ms = max_ms.clamp(1, 120_000);
                Ok(WorkerResult::DiskScanned(disk::scan_dir(
                    &root, max_nodes, max_ms,
                )))
            }
            CommandPayload::FetchRadar => self.fetch_radar(),
            CommandPayload::LoadRadar => Ok(WorkerResult::RadarStore(radar::load_store(
                &radar::store_path(&self.store.data_dir),
            ))),
            CommandPayload::RefreshControlCenter => {
                let mut state = crate::app::ControlCenterState::default();
                crate::shell::control_center::refresh(&mut state);
                Ok(WorkerResult::ControlCenter(state))
            }
            CommandPayload::ClearRadar => {
                let cleared = radar::RadarStore::default();
                self.store
                    .save_radar(&cleared)
                    .map_err(|error| format!("clear radar failed: {error}"))?;
                Ok(WorkerResult::RadarStore(cleared))
            }
            CommandPayload::RadarToTodo { title, link } => {
                let text = if link.trim().is_empty() {
                    title
                } else {
                    format!("{title} — {link}")
                };
                if text.trim().is_empty() {
                    return Err("radar item has no title or link".into());
                }
                if text.len() > 64 * 1024 {
                    return Err("radar item is too large for a todo".into());
                }
                let mut todos = self.store.load_todos();
                todos.insert(
                    0,
                    crate::app::TodoItem {
                        text,
                        done: false,
                        created: fs_core::now_ms(),
                    },
                );
                todos.truncate(MAX_TODOS);
                self.store
                    .save_todos(&todos)
                    .map_err(|error| format!("save radar todo failed: {error}"))?;
                Ok(WorkerResult::TodosSaved(todos))
            }
            CommandPayload::ClassifyAi { files } => self.classify_ai(files),
            CommandPayload::ApplyAi { suggestions } => self.apply_ai(suggestions),
            CommandPayload::WeeklyReport => {
                ensure_file_budget(&history_path(&self.config), MAX_HISTORY_BYTES)?;
                Ok(WorkerResult::WeeklyReport(fs_core::weekly_report(
                    &self.config,
                )))
            }
            CommandPayload::WatchTick => self.watch_tick(),
            CommandPayload::SaveNote { text } => {
                if text.len() > MAX_AI_REQUEST_BYTES {
                    return Err("note is too large".into());
                }
                self.store
                    .save_note(&text)
                    .map_err(|error| format!("save note failed: {error}"))?;
                Ok(WorkerResult::NoteSaved)
            }
            CommandPayload::SaveTodos { mut todos } => {
                todos.truncate(MAX_TODOS);
                self.store
                    .save_todos(&todos)
                    .map_err(|error| format!("save todos failed: {error}"))?;
                Ok(WorkerResult::TodosSaved(todos))
            }
            CommandPayload::SetAutostart { enabled } => {
                set_autostart(enabled)?;
                Ok(WorkerResult::IntegrationStatus {
                    autostart: autostart_enabled(),
                    context_menu: context_menu_enabled(),
                })
            }
            CommandPayload::QueryIntegrations => Ok(WorkerResult::IntegrationStatus {
                autostart: autostart_enabled(),
                context_menu: context_menu_enabled(),
            }),
            CommandPayload::SetContextMenu { enabled } => {
                set_context_menu(enabled)?;
                Ok(WorkerResult::IntegrationStatus {
                    autostart: autostart_enabled(),
                    context_menu: context_menu_enabled(),
                })
            }
            CommandPayload::ExportBundle { destination } => {
                ensure_tree_budget(&self.store.data_dir, MAX_EXPORT_NODES, MAX_EXPORT_MS)?;
                self.store
                    .export_bundle(&destination)
                    .map_err(|error| format!("export bundle failed: {error}"))?;
                Ok(WorkerResult::BundleExported(destination))
            }
            CommandPayload::ImportBundle { source } => {
                let metadata = fs::metadata(&source)
                    .map_err(|error| format!("import bundle is unavailable: {error}"))?;
                if !metadata.is_dir() {
                    return Err("import bundle must be a directory".into());
                }
                ensure_tree_budget(&source, 10_000, 5_000)?;
                let report = self
                    .store
                    .import_bundle(&source)
                    .map_err(|error| format!("import bundle failed: {error}"))?;
                Ok(WorkerResult::BundleImported(report))
            }
            CommandPayload::Shutdown => Ok(WorkerResult::Unit),
        }
    }

    fn groups(&self) -> Vec<(String, Vec<String>)> {
        self.settings
            .groups
            .iter()
            .map(|group| (group.name.clone(), group.exts.clone()))
            .collect()
    }

    fn persist_settings(&mut self, settings: AppSettings) -> Result<WorkerResult, String> {
        self.store
            .save_settings(&settings)
            .map_err(|error| format!("save settings failed: {error}"))?;
        self.config.groups = Some(
            settings
                .groups
                .iter()
                .map(|group| (group.name.clone(), group.exts.clone()))
                .collect(),
        );
        self.settings = settings.clone();
        Ok(WorkerResult::SettingsSaved(settings))
    }

    fn fetch_radar(&self) -> Result<WorkerResult, String> {
        let path = radar::store_path(&self.store.data_dir);
        let mut store = radar::load_store(&path);
        let feeds: Vec<String> = self
            .settings
            .radar
            .feeds
            .iter()
            .filter(|url| is_http_url(url))
            .take(MAX_RADAR_FEEDS)
            .cloned()
            .collect();
        if feeds.is_empty() {
            return Err("未配置任何资讯源（RSS/Atom URL 或 JSON API URL）".into());
        }

        let started = Instant::now();
        let mut fresh = Vec::new();
        let mut errors = Vec::new();
        let mut successes = 0usize;
        for url in &feeds {
            let remaining = RADAR_OVERALL_TIMEOUT.saturating_sub(started.elapsed());
            if remaining < Duration::from_secs(1) {
                errors.push("overall radar timeout".to_string());
                break;
            }
            let timeout = remaining
                .min(Duration::from_secs(RADAR_SOURCE_TIMEOUT_SECS))
                .as_secs()
                .max(1);
            match http_get_to_file(url, MAX_RADAR_RESPONSE_BYTES, timeout) {
                Ok(body) => {
                    successes += 1;
                    let trimmed = body.trim_start();
                    let mut items = if trimmed.starts_with('{') || trimmed.starts_with('[') {
                        radar::parse_json_feed(&body, url)
                    } else {
                        let mut parsed = radar::parse_feed(&body);
                        for item in &mut parsed {
                            item.source = url.clone();
                            item.ts = fs_core::now_ms();
                        }
                        parsed
                    };
                    items.retain(|item| {
                        radar::matches_keywords(item, &self.settings.radar.keywords)
                    });
                    fresh.extend(items);
                }
                Err(error) => errors.push(format!("{url}: {error}")),
            }
        }

        let mut seen: HashSet<String> = store.items.iter().map(radar_item_key).collect();
        let mut added = 0usize;
        for item in fresh {
            if seen.insert(radar_item_key(&item)) {
                store.items.push(item);
                added += 1;
            }
        }
        store.items.sort_by(|left, right| right.ts.cmp(&left.ts));
        store.items.truncate(200);
        store.last_fetch = fs_core::now_ms();
        store.last_error = errors.join(" | ");
        if !store.last_error.is_empty() || added > 0 {
            store.fetch_count += 1;
        }
        self.store
            .save_radar(&store)
            .map_err(|error| format!("save radar failed: {error}"))?;
        if successes == 0 {
            return Err(if store.last_error.is_empty() {
                "all radar feeds failed".to_string()
            } else {
                store.last_error
            });
        }
        Ok(WorkerResult::RadarRefreshed(added))
    }

    fn classify_ai(&self, files: Vec<(String, String)>) -> Result<WorkerResult, String> {
        if files.is_empty() {
            return Err("桌面没有可分析的文件".into());
        }
        if files.len() > MAX_AI_FILES {
            return Err(format!(
                "AI accepts at most {MAX_AI_FILES} files per command"
            ));
        }
        let mut request_name_bytes = 0usize;
        for (path, name) in &files {
            request_name_bytes = request_name_bytes.saturating_add(name.len());
            if path.len() > 32_768 || name.len() > 1_024 {
                return Err("AI file path or name is too long".into());
            }
            if path.chars().any(|ch| ch.is_control()) || name.chars().any(|ch| ch.is_control()) {
                return Err("AI file path or name contains control characters".into());
            }
        }
        if request_name_bytes > 512 * 1024 {
            return Err("AI file list is too large".into());
        }

        ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
        let current = fs_core::desk_items(&self.config, &self.groups());
        let allowed: HashSet<&str> = current
            .iter()
            .filter(|item| !item.is_dir)
            .map(|item| item.path.as_str())
            .collect();
        for (path, name) in &files {
            if !allowed.contains(path.as_str()) {
                return Err(format!("AI file is not on the current desktop: {path}"));
            }
            let expected = Path::new(path)
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            if name != expected {
                return Err(format!("AI file name does not match its path: {path}"));
            }
        }

        if self.settings.ai.model.trim().is_empty() {
            return Err("请先填写模型名".into());
        }
        let suggestions = ai::classify(
            &self.settings.ai.base_url,
            &self.settings.ai.api_key,
            &self.settings.ai.model,
            &files,
        )?;
        Ok(WorkerResult::AiClassified(suggestions))
    }

    fn apply_ai(&self, suggestions: Vec<ai::AiSuggestion>) -> Result<WorkerResult, String> {
        if suggestions.is_empty() {
            return Err("没有可应用的建议".into());
        }
        if suggestions.len() > MAX_AI_FILES {
            return Err("too many AI suggestions".into());
        }
        ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
        let current = fs_core::desk_items(&self.config, &self.groups());
        let allowed: std::collections::HashMap<&str, &str> = current
            .iter()
            .map(|item| (item.path.as_str(), item.name.as_str()))
            .collect();
        let mut assignments = Vec::with_capacity(suggestions.len());
        let mut seen = HashSet::new();
        for suggestion in suggestions {
            let expected_name = allowed.get(suggestion.path.as_str()).ok_or_else(|| {
                format!(
                    "AI suggestion path is not on the current desktop: {}",
                    suggestion.path
                )
            })?;
            if !suggestion.name.is_empty() && suggestion.name != *expected_name {
                return Err(format!(
                    "AI suggestion name does not match its path: {}",
                    suggestion.path
                ));
            }
            if seen.insert(suggestion.path.clone()) {
                assignments.push((suggestion.path, fs_core::safe_group(&suggestion.group)));
            }
        }
        if assignments.is_empty() {
            return Err("没有可应用的建议".into());
        }
        let result = fs_core::ingest_assigned(&self.config, &assignments);
        ingest_result(result)
    }

    fn watch_tick(&mut self) -> Result<WorkerResult, String> {
        ensure_top_level_budget(&self.config.desktop, MAX_TOP_LEVEL_ENTRIES, 5_000)?;
        if self.settings.auto_watch != self.watch_active {
            self.watch_active = self.settings.auto_watch;
            self.watch_state = fs_core::WatchState::seed(&self.config.desktop);
        }

        let mut moved = 0usize;
        if self.watch_active {
            let (next, result) = fs_core::watch_once(&self.config, &self.watch_state);
            self.watch_state = next;
            if let Some(result) = result {
                moved = result.moved.len();
                if moved == 0 && !result.failed.is_empty() {
                    self.last_tick_ms = fs_core::now_ms();
                    self.last_moved = 0;
                    return Err(summarize_ingest_failure(&result));
                }
            }
        } else {
            // Disabled watching still refreshes the baseline, so enabling never moves old files.
            self.watch_state = fs_core::WatchState::seed(&self.config.desktop);
        }
        self.last_tick_ms = fs_core::now_ms();
        self.last_moved = moved;
        Ok(WorkerResult::WatchStatus(WatchStatus {
            enabled: self.watch_active,
            last_tick_ms: self.last_tick_ms,
            last_moved: self.last_moved,
        }))
    }
}

fn ingest_result(result: fs_core::IngestResult) -> Result<WorkerResult, String> {
    if result.moved.is_empty() && !result.failed.is_empty() {
        return Err(summarize_ingest_failure(&result));
    }
    Ok(WorkerResult::Ingested(result))
}

fn summarize_ingest_failure(result: &fs_core::IngestResult) -> String {
    let detail = result
        .failed
        .first()
        .map(|failure| format!("{}: {}", failure.path, failure.reason))
        .unwrap_or_else(|| "unknown filesystem failure".to_string());
    format!(
        "filesystem operation failed for {} item(s); first error: {detail}",
        result.failed.len()
    )
}

fn normalize_settings(mut value: AppSettings) -> Result<AppSettings, String> {
    if value.groups.len() > MAX_SETTINGS_GROUPS {
        return Err(format!(
            "settings support at most {MAX_SETTINGS_GROUPS} groups"
        ));
    }
    let mut seen = HashSet::new();
    let mut groups = Vec::with_capacity(value.groups.len());
    let mut total_exts = 0usize;
    for group in value.groups {
        let name = fs_core::safe_group(&group.name);
        if !seen.insert(name.clone()) {
            continue;
        }
        if group.exts.len() > 512 {
            return Err(format!("group {name} has too many extensions"));
        }
        let mut exts = Vec::with_capacity(group.exts.len());
        for extension in group.exts {
            let cleaned = extension
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if cleaned.is_empty()
                || cleaned.len() > 16
                || !cleaned
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            {
                continue;
            }
            if !exts.contains(&cleaned) {
                exts.push(cleaned);
                total_exts += 1;
                if total_exts > MAX_SETTINGS_EXTS_TOTAL {
                    return Err("settings contain too many extensions".into());
                }
            }
        }
        exts.sort();
        groups.push(settings::GroupRule { name, exts });
    }
    if groups.is_empty() {
        return Err("至少保留一个分组".into());
    }
    if !groups.iter().any(|group| group.name == "其他") {
        groups.push(settings::GroupRule {
            name: "其他".into(),
            exts: vec![],
        });
    }
    value.groups = groups;

    if value.alpha.len() > 64 {
        return Err("settings contain too many alpha entries".into());
    }
    value.alpha.retain(|_, alpha| (30..=255).contains(alpha));
    for surface in settings::SURFACES {
        value.alpha.entry(surface.to_string()).or_insert(250);
    }

    value.radar.interval_min = value.radar.interval_min.clamp(10, 1_440);
    if value.radar.feeds.len() > MAX_RADAR_FEEDS {
        return Err(format!("radar supports at most {MAX_RADAR_FEEDS} feeds"));
    }
    for feed in &mut value.radar.feeds {
        *feed = feed.trim().to_string();
        if !is_http_url(feed) || feed.len() > 2_048 {
            return Err("radar feed must be an http(s) URL no longer than 2048 bytes".into());
        }
    }
    if value.radar.keywords.len() > 100 {
        return Err("radar supports at most 100 keywords".into());
    }
    for keyword in &mut value.radar.keywords {
        *keyword = keyword.trim().to_string();
        if keyword.len() > 128 {
            return Err("radar keyword is too long".into());
        }
    }
    value.radar.keywords.retain(|keyword| !keyword.is_empty());

    value.ai.base_url = value.ai.base_url.trim().trim_end_matches('/').to_string();
    value.ai.api_key = value.ai.api_key.trim().to_string();
    value.ai.model = value.ai.model.trim().to_string();
    if value.ai.model.is_empty() {
        value.ai.model = settings::settings_defaults().ai.model;
    }
    if value.ai.base_url.len() > 4_096
        || value.ai.api_key.len() > 8_192
        || value.ai.model.len() > 256
    {
        return Err("AI settings exceed the allowed length".into());
    }
    if value.ai.api_key.chars().any(|ch| ch.is_control()) {
        return Err("AI api_key contains control characters".into());
    }
    ai::endpoint(&value.ai.base_url)?;
    Ok(value)
}

fn is_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn history_path(config: &fs_core::Config) -> PathBuf {
    config.journal.with_file_name("history.jsonl")
}

fn ensure_file_budget(path: &Path, max_bytes: u64) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.len() > max_bytes => Err(format!(
            "{} exceeds the {max_bytes} byte worker limit",
            path.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("inspect {} failed: {error}", path.display())),
    }
}

fn ensure_journal_budget(config: &fs_core::Config) -> Result<(), String> {
    ensure_file_budget(&config.journal, MAX_JOURNAL_BYTES)?;
    if fs_core::read_entries(config).len() > MAX_JOURNAL_ENTRIES {
        return Err(format!(
            "journal exceeds the {MAX_JOURNAL_ENTRIES} entry worker limit"
        ));
    }
    Ok(())
}

fn ensure_top_level_budget(root: &Path, max_entries: usize, max_ms: u64) -> Result<(), String> {
    let started = Instant::now();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("read directory {} failed: {error}", root.display())),
    };
    let mut count = 0usize;
    for entry in entries {
        let _entry = entry.map_err(|error| error.to_string())?;
        count += 1;
        if count > max_entries {
            return Err(format!(
                "{} exceeds the {max_entries} entry worker limit",
                root.display()
            ));
        }
        if started.elapsed().as_millis() as u64 > max_ms {
            return Err(format!("directory budget exceeded for {}", root.display()));
        }
    }
    Ok(())
}

fn ensure_paths_budget(paths: &[String], max_nodes: u64, max_ms: u64) -> Result<(), String> {
    let started = Instant::now();
    let mut remaining = max_nodes;
    for raw in paths {
        let path = Path::new(raw);
        let metadata = fs::symlink_metadata(path)
            .map_err(|error| format!("inspect ingest path {raw} failed: {error}"))?;
        if is_reparse_point(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            count_tree(path, &mut remaining, started, max_ms)?;
        } else {
            if remaining == 0 {
                return Err("ingest exceeds the worker node limit".into());
            }
            remaining -= 1;
        }
        if started.elapsed().as_millis() as u64 > max_ms {
            return Err("ingest preflight exceeded the worker time limit".into());
        }
    }
    Ok(())
}

fn count_tree(
    root: &Path,
    remaining: &mut u64,
    started: Instant,
    max_ms: u64,
) -> Result<u64, String> {
    let root_metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("inspect {} failed: {error}", root.display()))?;
    if is_reparse_point(&root_metadata) {
        return Ok(0);
    }
    if *remaining == 0 {
        return Err("ingest tree exceeds the worker node limit".into());
    }
    *remaining -= 1;
    let mut count = 1u64;
    if !root_metadata.is_dir() {
        return Ok(count);
    }

    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        if started.elapsed().as_millis() as u64 > max_ms {
            return Err("ingest preflight exceeded the worker time limit".into());
        }
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("read directory {} failed: {error}", directory.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let entry_metadata = fs::symlink_metadata(entry.path())
                .map_err(|error| format!("inspect {} failed: {error}", entry.path().display()))?;
            if is_reparse_point(&entry_metadata) {
                continue;
            }
            if *remaining == 0 {
                return Err("ingest tree exceeds the worker node limit".into());
            }
            *remaining -= 1;
            count += 1;
            if entry_metadata.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    Ok(count)
}

fn ensure_tree_budget(root: &Path, max_nodes: u64, max_ms: u64) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "scan root {} is unavailable: {error}",
                root.display()
            ))
        }
    };
    if is_reparse_point(&metadata) {
        return Err(format!("scan root {} is a reparse point", root.display()));
    }
    if !metadata.is_dir() {
        return Err(format!("scan root {} is not a directory", root.display()));
    }
    let started = Instant::now();
    let mut stack = vec![root.to_path_buf()];
    let mut nodes = 1u64;
    while let Some(path) = stack.pop() {
        if started.elapsed().as_millis() as u64 > max_ms {
            return Err(format!("scan exceeded the {max_ms} ms worker limit"));
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("inspect {} failed: {error}", path.display()))?;
        if is_reparse_point(&metadata) || !metadata.is_dir() {
            continue;
        }
        let entries = fs::read_dir(&path)
            .map_err(|error| format!("read directory {} failed: {error}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let entry_metadata = fs::symlink_metadata(entry.path())
                .map_err(|error| format!("inspect {} failed: {error}", entry.path().display()))?;
            if is_reparse_point(&entry_metadata) {
                continue;
            }
            nodes += 1;
            if nodes > max_nodes {
                return Err(format!("scan exceeds the {max_nodes} node worker limit"));
            }
            if entry_metadata.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn create(directory: &Path, prefix: &str, extension: &str) -> Result<Self, String> {
        for _ in 0..256 {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default();
            let path = directory.join(format!(
                "{prefix}-{}-{nanos}-{sequence}.{extension}",
                std::process::id()
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Self { path }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "create temporary file {} failed: {error}",
                        path.display()
                    ))
                }
            }
        }
        Err("could not allocate a unique temporary file".into())
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn read_response_file(path: &Path, max_bytes: usize) -> Result<String, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("inspect HTTP response failed: {error}"))?;
    if metadata.len() > max_bytes as u64 {
        return Err(format!("HTTP response exceeds the {max_bytes} byte limit"));
    }
    let file = File::open(path).map_err(|error| format!("open HTTP response failed: {error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read HTTP response failed: {error}"))?;
    if bytes.len() > max_bytes {
        return Err(format!("HTTP response exceeds the {max_bytes} byte limit"));
    }
    String::from_utf8(bytes).map_err(|error| format!("HTTP response is not UTF-8: {error}"))
}

fn http_get_to_file(url: &str, max_bytes: usize, timeout_secs: u64) -> Result<String, String> {
    if !is_http_url(url) {
        return Err("only http(s) supported".into());
    }
    let temp_dir = std::env::temp_dir();
    let output = TempFile::create(&temp_dir, "nestdesk-http", "body")?;
    http_get_to_path(url, &output.path, max_bytes, timeout_secs)?;
    read_response_file(&output.path, max_bytes)
}

fn http_get_to_path(
    url: &str,
    output_path: &Path,
    max_bytes: usize,
    timeout_secs: u64,
) -> Result<(), String> {
    if url.contains('\n') || url.contains('\r') || output_path.to_string_lossy().contains('\n') {
        return Err("HTTP helper input contains a line break".into());
    }
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$url = [Console]::In.ReadLine()
$output = [Console]::In.ReadLine()
$max = [long][Console]::In.ReadLine()
$timeout = [int][Console]::In.ReadLine()
try {
  Add-Type -AssemblyName System.Net.Http
  $client = New-Object System.Net.Http.HttpClient
  $client.Timeout = [TimeSpan]::FromSeconds($timeout)
  $response = $client.GetAsync($url, [System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
  $response.EnsureSuccessStatusCode()
  $inputStream = $response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
  $outputStream = [IO.File]::Create($output)
  $buffer = New-Object byte[] 65536
  $total = [long]0
  while (($read = $inputStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
    $total += $read
    if ($total -gt $max) {
      $outputStream.Dispose()
      exit 4
    }
    $outputStream.Write($buffer, 0, $read)
  }
  $outputStream.Flush($true)
  $outputStream.Dispose()
  $inputStream.Dispose()
  $response.Dispose()
  $client.Dispose()
  exit 0
} catch {
  exit 3
}
"#;
    let mut child = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("spawn HTTP helper failed: {error}"))?;
    let write_result = {
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("HTTP helper stdin is unavailable".into());
        };
        (|| -> io::Result<()> {
            writeln!(stdin, "{url}")?;
            writeln!(stdin, "{}", output_path.to_string_lossy())?;
            writeln!(stdin, "{max_bytes}")?;
            writeln!(stdin, "{timeout_secs}")?;
            stdin.flush()
        })()
    };
    if let Err(error) = write_result {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("write HTTP helper input failed: {error}"));
    }

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.saturating_add(10));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("wait for HTTP helper failed: {error}"));
            }
        }
    };
    match status {
        Some(status) if status.success() => Ok(()),
        Some(status) if status.code() == Some(4) => {
            Err(format!("HTTP response exceeds the {max_bytes} byte limit"))
        }
        Some(status) => Err(format!("HTTP helper failed (exit {:?})", status.code())),
        None => Err("HTTP request timed out".into()),
    }
}

fn radar_item_key(item: &radar::FeedItem) -> String {
    if item.link.is_empty() {
        format!("title:{}", item.title)
    } else {
        item.link.clone()
    }
}

// ---- Windows integration parity with v0.9 (raw registry FFI, no winreg dependency) ----

const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
const KEY_READ: u32 = 0x0002_0019;
const KEY_SET_VALUE: u32 = 0x0000_0002;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_BINARY: u32 = 3;
const AUTOSTART_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const AUTOSTART_VALUE: &str = "NestDesk";
const CONTEXT_KEYS: [&str; 2] = [
    r"Software\Classes\Directory\shell\NestDesk",
    r"Software\Classes\*\shell\NestDesk",
];
const STARTUP_APPROVED_ENABLED: [u8; 12] = [
    0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

#[cfg(windows)]
struct RegistryKey(*mut c_void);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { RegCloseKey(self.0) };
        }
    }
}

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        key: *mut c_void,
        sub_key: *const u16,
        options: u32,
        desired_access: u32,
        result: *mut *mut c_void,
    ) -> i32;
    fn RegCreateKeyExW(
        key: *mut c_void,
        sub_key: *const u16,
        reserved: u32,
        class: *mut u16,
        options: u32,
        desired_access: u32,
        security_attributes: *mut c_void,
        result: *mut *mut c_void,
        disposition: *mut u32,
    ) -> i32;
    fn RegCloseKey(key: *mut c_void) -> i32;
    fn RegSetValueExW(
        key: *mut c_void,
        value_name: *const u16,
        reserved: u32,
        value_type: u32,
        data: *const u8,
        data_len: u32,
    ) -> i32;
    fn RegQueryValueExW(
        key: *mut c_void,
        value_name: *const u16,
        reserved: *mut u32,
        value_type: *mut u32,
        data: *mut u8,
        data_len: *mut u32,
    ) -> i32;
    fn RegDeleteValueW(key: *mut c_void, value_name: *const u16) -> i32;
    fn RegDeleteTreeW(key: *mut c_void, sub_key: *const u16) -> i32;
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn open_registry_key(sub_key: &str, access: u32) -> Result<RegistryKey, String> {
    let sub_key = wide(sub_key);
    let mut raw = std::ptr::null_mut();
    let result = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub_key.as_ptr(), 0, access, &mut raw) };
    if result != 0 {
        return Err(format!("open registry key failed (win32 {result})"));
    }
    Ok(RegistryKey(raw))
}

#[cfg(windows)]
fn create_registry_key(sub_key: &str, access: u32) -> Result<RegistryKey, String> {
    let sub_key = wide(sub_key);
    let mut raw = std::ptr::null_mut();
    let mut disposition = 0u32;
    let result = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub_key.as_ptr(),
            0,
            std::ptr::null_mut(),
            0,
            access,
            std::ptr::null_mut(),
            &mut raw,
            &mut disposition,
        )
    };
    if result != 0 {
        return Err(format!("create registry key failed (win32 {result})"));
    }
    Ok(RegistryKey(raw))
}

#[cfg(windows)]
fn registry_key_exists(sub_key: &str) -> bool {
    open_registry_key(sub_key, KEY_READ).is_ok()
}

#[cfg(windows)]
fn set_registry_string(
    key: &RegistryKey,
    value_name: Option<&str>,
    value: &str,
) -> Result<(), String> {
    let name = value_name.map(wide);
    let mut data = wide(value);
    let byte_len = (data.len() * std::mem::size_of::<u16>()) as u32;
    let result = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ref()
                .map_or(std::ptr::null(), |value| value.as_ptr()),
            0,
            REG_SZ,
            data.as_mut_ptr().cast::<u8>(),
            byte_len,
        )
    };
    if result != 0 {
        return Err(format!("set registry value failed (win32 {result})"));
    }
    Ok(())
}

#[cfg(windows)]
fn set_registry_binary(key: &RegistryKey, value_name: &str, value: &[u8]) -> Result<(), String> {
    let name = wide(value_name);
    let result = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            REG_BINARY,
            value.as_ptr(),
            value.len() as u32,
        )
    };
    if result != 0 {
        return Err(format!("set registry value failed (win32 {result})"));
    }
    Ok(())
}

#[cfg(windows)]
fn query_registry_value(
    key: &RegistryKey,
    value_name: &str,
) -> Result<Option<(u32, Vec<u8>)>, String> {
    let name = wide(value_name);
    let mut value_type = 0u32;
    let mut length = 0u32;
    let result = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut length,
        )
    };
    if result == 2 || result == 3 {
        return Ok(None);
    }
    if result != 0 {
        return Err(format!("query registry value failed (win32 {result})"));
    }
    if length > 1024 * 1024 {
        return Err("registry value is too large".into());
    }
    let mut data = vec![0u8; length as usize];
    let result = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            data.as_mut_ptr(),
            &mut length,
        )
    };
    if result == 2 || result == 3 {
        return Ok(None);
    }
    if result != 0 {
        return Err(format!("query registry value failed (win32 {result})"));
    }
    data.truncate(length as usize);
    Ok(Some((value_type, data)))
}

#[cfg(windows)]
fn query_registry_string(key: &RegistryKey, value_name: &str) -> Option<String> {
    let (value_type, bytes) = query_registry_value(key, value_name).ok()??;
    if !matches!(value_type, REG_SZ | REG_EXPAND_SZ) || bytes.len() % 2 != 0 {
        return None;
    }
    let mut words = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        words.push(u16::from_le_bytes([pair[0], pair[1]]));
    }
    while words.last() == Some(&0) {
        words.pop();
    }
    let value = String::from_utf16_lossy(&words);
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

#[cfg(windows)]
fn delete_registry_value(key: &RegistryKey, value_name: &str) -> Result<(), String> {
    let name = wide(value_name);
    let result = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
    if result == 0 || result == 2 || result == 3 {
        Ok(())
    } else {
        Err(format!("delete registry value failed (win32 {result})"))
    }
}

#[cfg(windows)]
fn current_executable_quoted() -> Result<String, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(format!("\"{}\"", executable.to_string_lossy()))
}

#[cfg(windows)]
fn set_autostart(enabled: bool) -> Result<(), String> {
    let run = open_registry_key(AUTOSTART_RUN_KEY, KEY_SET_VALUE)?;
    if enabled {
        set_registry_string(&run, Some(AUTOSTART_VALUE), &current_executable_quoted()?)?;
        drop(run);
        if let Ok(approved) = open_registry_key(AUTOSTART_APPROVED_KEY, KEY_SET_VALUE) {
            set_registry_binary(&approved, AUTOSTART_VALUE, &STARTUP_APPROVED_ENABLED)?;
        }
        Ok(())
    } else {
        let result = delete_registry_value(&run, AUTOSTART_VALUE);
        drop(run);
        result
    }
}

#[cfg(windows)]
fn autostart_enabled() -> bool {
    let Ok(run) = open_registry_key(AUTOSTART_RUN_KEY, KEY_READ) else {
        return false;
    };
    if query_registry_string(&run, AUTOSTART_VALUE).is_none() {
        return false;
    }
    if let Ok(approved) = open_registry_key(AUTOSTART_APPROVED_KEY, KEY_READ) {
        if let Ok(Some((value_type, bytes))) = query_registry_value(&approved, AUTOSTART_VALUE) {
            if value_type == REG_BINARY
                && bytes.len() >= 8
                && !bytes[bytes.len() - 8..].iter().all(|byte| *byte == 0)
            {
                return false;
            }
        }
    }
    true
}

#[cfg(windows)]
fn set_context_menu(enabled: bool) -> Result<(), String> {
    if !enabled {
        for sub_key in CONTEXT_KEYS {
            let wide_key = wide(sub_key);
            let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide_key.as_ptr()) };
            if result != 0 && result != 2 && result != 3 {
                return Err(format!("delete context menu failed (win32 {result})"));
            }
        }
        return Ok(());
    }

    let quoted = current_executable_quoted()?;
    for sub_key in CONTEXT_KEYS {
        let key = create_registry_key(sub_key, KEY_SET_VALUE)?;
        set_registry_string(&key, None, "整理到归巢")?;
        set_registry_string(&key, Some("Icon"), &quoted)?;
        let command_path = format!(r"{sub_key}\command");
        let command = create_registry_key(&command_path, KEY_SET_VALUE)?;
        set_registry_string(&command, None, &format!("{quoted} --organize \"%1\""))?;
    }
    Ok(())
}

#[cfg(windows)]
fn context_menu_enabled() -> bool {
    CONTEXT_KEYS.iter().all(|key| registry_key_exists(key))
}

#[cfg(not(windows))]
fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("autostart is only supported on Windows".into())
}

#[cfg(not(windows))]
fn autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
fn set_context_menu(_enabled: bool) -> Result<(), String> {
    Err("context menu is only supported on Windows".into())
}

#[cfg(not(windows))]
fn context_menu_enabled() -> bool {
    false
}
