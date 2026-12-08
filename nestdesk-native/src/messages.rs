use serde::{Deserialize, Serialize};

pub type RequestId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum WindowTarget {
    Desktop,
    Dock,
    Overlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DamageRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Debug, Serialize)]
pub enum WindowEvent {
    Ready,
    Resized {
        target: WindowTarget,
        width: u32,
        height: u32,
    },
    Moved {
        target: WindowTarget,
        placement: WindowPlacement,
    },
    PointerMove {
        target: WindowTarget,
        x: f32,
        y: f32,
    },
    PointerLeave {
        target: WindowTarget,
    },
    PointerDown {
        target: WindowTarget,
        x: f32,
        y: f32,
        button: MouseButton,
    },
    PointerUp {
        target: WindowTarget,
        x: f32,
        y: f32,
        button: MouseButton,
    },
    Wheel {
        target: WindowTarget,
        delta: i32,
    },
    Char {
        target: WindowTarget,
        ch: char,
    },
    Key {
        target: WindowTarget,
        vk: u32,
    },
    FocusChanged {
        target: WindowTarget,
        focused: bool,
    },
    DropFiles {
        target: WindowTarget,
        paths: Vec<String>,
    },
    DropUriList {
        target: WindowTarget,
        uris: Vec<String>,
    },
    DisplayChanged,
    DpiChanged {
        target: WindowTarget,
        dpi: u32,
    },
    WallpaperChanged,
    CloseRequested {
        target: WindowTarget,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Hotkey {
    CollectDesktop,
    ToggleSurfaces,
    UndoLast,
    OpenSearch,
    ToggleFocus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TrayCommand {
    CollectDesktop,
    UndoLast,
    TogglePause,
    OpenSearch,
    OpenControlCenter,
    OpenSettings,
    Quit,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct BackdropNotice {
    pub generation: u64,
    pub layout_changed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub enum Event {
    Window(WindowEvent),
    Tick { now_ms: u64 },
    AnimationTick { now_ms: u64 },
    Hotkey(Hotkey),
    Tray(TrayCommand),
    Worker(WorkerEvent),
    Backdrop(BackdropNotice),
    FirstFrame,
    Quit,
}

#[derive(Clone, Debug, Serialize)]
pub struct WatchStatus {
    pub enabled: bool,
    pub last_tick_ms: u64,
    pub last_moved: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportReport {
    pub imported: Vec<String>,
    pub skipped: Vec<String>,
    pub backup_dir: std::path::PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub enum CommandPayload {
    Snapshot,
    Ingest {
        paths: Vec<String>,
    },
    PreviewIngest {
        paths: Vec<String>,
    },
    PreviewDesktop,
    PreviewDownloads,
    CollectDesktop,
    UndoLast,
    UndoAll,
    UndoBatches {
        batches: Vec<String>,
    },
    DeskItems,
    SuggestPlan {
        threshold: usize,
    },
    ExportYaml,
    ImportYaml {
        text: String,
    },
    SaveSettings {
        settings: crate::settings::AppSettings,
    },
    SetCustomWallpaper {
        path: String,
    },
    ListBatches,
    FindDuplicates,
    ArchiveDuplicates {
        shas: Vec<String>,
        keep_newest: bool,
    },
    ScanDisk {
        root: std::path::PathBuf,
        max_nodes: u64,
        max_ms: u64,
    },
    FetchRadar,
    LoadRadar,
    RefreshControlCenter,
    ClearRadar,
    RadarToTodo {
        title: String,
        link: String,
    },
    ClassifyAi {
        files: Vec<(String, String)>,
    },
    ApplyAi {
        suggestions: Vec<crate::ai::AiSuggestion>,
    },
    WeeklyReport,
    WatchTick,
    SaveNote {
        text: String,
    },
    SaveTodos {
        todos: Vec<crate::app::TodoItem>,
    },
    SetAutostart {
        enabled: bool,
    },
    QueryIntegrations,
    SetContextMenu {
        enabled: bool,
    },
    ExportBundle {
        destination: std::path::PathBuf,
    },
    ImportBundle {
        source: std::path::PathBuf,
    },
    Shutdown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Command {
    pub request_id: RequestId,
    pub payload: CommandPayload,
}

#[derive(Clone, Serialize)]
pub enum WorkerResult {
    Snapshot(crate::fs_core::Snapshot),
    Ingested(crate::fs_core::IngestResult),
    IngestPreview(crate::fs_core::IngestPreview),
    Undone(crate::fs_core::UndoReport),
    DeskItems(Vec<crate::fs_core::DeskItem>),
    SuggestPlan(crate::fs_core::SuggestPlan),
    Yaml(String),
    SettingsSaved(crate::settings::AppSettings),
    WallpaperSaved(crate::app::WallpaperSettings),
    Batches(Vec<crate::fs_core::BatchInfo>),
    Duplicates(Vec<crate::fs_core::DupSet>),
    DiskScanned(crate::disk::DiskScan),
    RadarRefreshed(usize),
    RadarStore(crate::radar::RadarStore),
    ControlCenter(crate::app::ControlCenterState),
    AiClassified(Vec<crate::ai::AiSuggestion>),
    WeeklyReport(crate::fs_core::WeeklyReport),
    WatchStatus(WatchStatus),
    NoteSaved,
    TodosSaved(Vec<crate::app::TodoItem>),
    IntegrationStatus { autostart: bool, context_menu: bool },
    BundleExported(std::path::PathBuf),
    BundleImported(ImportReport),
    Unit,
}

impl std::fmt::Debug for WorkerResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Several frozen core payloads intentionally do not implement Debug.
        // Keep the public WorkerResult: Debug contract without changing those modules.
        let variant = match self {
            WorkerResult::Snapshot(_) => "Snapshot",
            WorkerResult::Ingested(_) => "Ingested",
            WorkerResult::IngestPreview(_) => "IngestPreview",
            WorkerResult::Undone(_) => "Undone",
            WorkerResult::DeskItems(_) => "DeskItems",
            WorkerResult::SuggestPlan(_) => "SuggestPlan",
            WorkerResult::Yaml(_) => "Yaml",
            WorkerResult::SettingsSaved(_) => "SettingsSaved",
            WorkerResult::WallpaperSaved(_) => "WallpaperSaved",
            WorkerResult::Batches(_) => "Batches",
            WorkerResult::Duplicates(_) => "Duplicates",
            WorkerResult::DiskScanned(_) => "DiskScanned",
            WorkerResult::RadarRefreshed(_) => "RadarRefreshed",
            WorkerResult::RadarStore(_) => "RadarStore",
            WorkerResult::ControlCenter(_) => "ControlCenter",
            WorkerResult::AiClassified(_) => "AiClassified",
            WorkerResult::WeeklyReport(_) => "WeeklyReport",
            WorkerResult::WatchStatus(_) => "WatchStatus",
            WorkerResult::NoteSaved => "NoteSaved",
            WorkerResult::TodosSaved(_) => "TodosSaved",
            WorkerResult::IntegrationStatus { .. } => "IntegrationStatus",
            WorkerResult::BundleExported(_) => "BundleExported",
            WorkerResult::BundleImported(_) => "BundleImported",
            WorkerResult::Unit => "Unit",
        };
        f.debug_tuple("WorkerResult").field(&variant).finish()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkerEvent {
    pub request_id: RequestId,
    pub result: Result<WorkerResult, String>,
}

#[derive(Clone, Debug, Serialize)]
pub enum Effect {
    Submit(Command),
    PersistSettings(crate::settings::AppSettings),
    PersistNativeSettings(crate::app::NativeSettings),
    PersistNativeLayout(crate::app::NativeLayout),
    PersistTheme(crate::app::ThemeId),
    PickWallpaper,
    ReloadWallpaper,
    SaveNote(String),
    SaveTodos(Vec<crate::app::TodoItem>),
    OpenPath(String),
    RevealPath(String),
    LaunchApp(String),
    WriteTextFile {
        path: std::path::PathBuf,
        text: String,
    },
    SetVolume(f32),
    SetBrightness(u8),
    SetPowerMode(usize),
    MediaCommand(crate::shell::system_controls::MediaCommand),
    FocusOverlay,
    CloseOverlay,
    LaunchLegacy,
    Quit,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ReduceResult {
    pub effects: Vec<Effect>,
    pub redraw: bool,
}
