use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::messages::{
    Command, CommandPayload, Effect, Event, Hotkey, MouseButton, ReduceResult, RequestId,
    TrayCommand, WindowEvent, WindowPlacement, WindowTarget, WorkerResult,
};
use crate::settings::AppSettings;
use crate::ui::UiAction;

pub const AUDIO_BAND_COUNT: usize = 24;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
pub enum ThemeId {
    #[default]
    Glass,
    GlassDark,
    Night,
    Aurora,
    Cyber,
    Sunset,
    Contrast,
    Mist,
}

impl ThemeId {
    pub const ALL: [ThemeId; 8] = [
        ThemeId::Glass,
        ThemeId::GlassDark,
        ThemeId::Night,
        ThemeId::Aurora,
        ThemeId::Cyber,
        ThemeId::Sunset,
        ThemeId::Contrast,
        ThemeId::Mist,
    ];

    pub fn from_config(value: &str) -> Self {
        match value {
            "glass" => ThemeId::Glass,
            "glassdark" => ThemeId::GlassDark,
            "aurora" => ThemeId::Aurora,
            "cyber" => ThemeId::Cyber,
            "sunset" => ThemeId::Sunset,
            "contrast" => ThemeId::Contrast,
            "mist" => ThemeId::Mist,
            _ => ThemeId::Glass,
        }
    }

    pub fn as_config(self) -> &'static str {
        match self {
            ThemeId::Glass => "glass",
            ThemeId::GlassDark => "glassdark",
            ThemeId::Night => "night",
            ThemeId::Aurora => "aurora",
            ThemeId::Cyber => "cyber",
            ThemeId::Sunset => "sunset",
            ThemeId::Contrast => "contrast",
            ThemeId::Mist => "mist",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SurfaceId {
    Shelf,
    Clock,
    Sysmon,
    Note,
    Todo,
    Radar,
}

impl SurfaceId {
    pub const ALL: [SurfaceId; 6] = [
        SurfaceId::Shelf,
        SurfaceId::Clock,
        SurfaceId::Sysmon,
        SurfaceId::Note,
        SurfaceId::Todo,
        SurfaceId::Radar,
    ];

    pub fn as_config(self) -> &'static str {
        match self {
            SurfaceId::Shelf => "shelf",
            SurfaceId::Clock => "clock",
            SurfaceId::Sysmon => "sysmon",
            SurfaceId::Note => "note",
            SurfaceId::Todo => "todo",
            SurfaceId::Radar => "radar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CardRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CardLayout {
    pub rect: CardRect,
    pub z: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeLayout {
    pub schema_version: u32,
    pub desktop: WindowPlacement,
    pub dock: WindowPlacement,
    pub cards: BTreeMap<SurfaceId, CardLayout>,
    pub monitor_by_surface: BTreeMap<SurfaceId, String>,
}

impl Default for NativeLayout {
    fn default() -> Self {
        let mut cards = BTreeMap::new();
        for (surface, x, y, width, height, z) in [
            (SurfaceId::Shelf, 920.0, 40.0, 460.0, 640.0, 0),
            (SurfaceId::Clock, 1420.0, 40.0, 240.0, 150.0, 1),
            (SurfaceId::Sysmon, 1420.0, 210.0, 240.0, 200.0, 2),
            (SurfaceId::Note, 1420.0, 430.0, 240.0, 260.0, 3),
            (SurfaceId::Todo, 620.0, 40.0, 280.0, 300.0, 4),
            (SurfaceId::Radar, 620.0, 360.0, 280.0, 260.0, 5),
        ] {
            cards.insert(
                surface,
                CardLayout {
                    rect: CardRect {
                        x,
                        y,
                        width,
                        height,
                    },
                    z,
                },
            );
        }
        Self {
            schema_version: 2,
            desktop: WindowPlacement {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            dock: WindowPlacement {
                x: 600,
                y: 988,
                width: 720,
                height: 72,
            },
            cards,
            monitor_by_surface: BTreeMap::new(),
        }
    }
}

impl NativeLayout {
    pub fn clamped(&self) -> Self {
        let mut layout = self.clone();
        layout.desktop = clamp_placement(layout.desktop);
        layout.dock = clamp_placement(layout.dock);
        let desktop_width = layout.desktop.width as f32;
        let desktop_height = layout.desktop.height as f32;
        for card in layout.cards.values_mut() {
            card.rect.width = finite_clamp(card.rect.width, 1.0, desktop_width.max(1.0));
            card.rect.height = finite_clamp(card.rect.height, 1.0, desktop_height.max(1.0));
            card.rect.x =
                finite_clamp(card.rect.x, 0.0, (desktop_width - card.rect.width).max(0.0));
            card.rect.y = finite_clamp(
                card.rect.y,
                0.0,
                (desktop_height - card.rect.height).max(0.0),
            );
        }
        layout
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassSettings {
    pub enabled: bool,
    pub max_fps: u32,
    pub blur_radius: f32,
    pub tint_alpha: u8,
    pub refraction: bool,
}

impl Default for GlassSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_fps: 2,
            blur_radius: 18.0,
            tint_alpha: 38,
            refraction: true,
        }
    }
}

impl GlassSettings {
    pub fn clamped(&self) -> Self {
        let mut value = self.clone();
        value.max_fps = value.max_fps.clamp(1, 5);
        value.blur_radius = finite_clamp(value.blur_radius, 0.0, 64.0);
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DockPosition {
    #[default]
    BottomCenter,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DockSettings {
    pub pinned: Vec<String>,
    pub icon_size: f32,
    pub magnify: f32,
    pub position: DockPosition,
    pub visible: bool,
}

impl Default for DockSettings {
    fn default() -> Self {
        Self {
            pinned: vec![],
            icon_size: 40.0,
            magnify: 1.2,
            position: DockPosition::BottomCenter,
            visible: true,
        }
    }
}

impl DockSettings {
    pub fn clamped(&self) -> Self {
        let mut value = self.clone();
        value.icon_size = finite_clamp(value.icon_size, 16.0, 96.0);
        value.magnify = finite_clamp(value.magnify, 1.0, 2.0);
        value
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    pub max_results: usize,
    pub web_search: bool,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            max_results: 20,
            web_search: true,
        }
    }
}

impl SearchSettings {
    pub fn clamped(&self) -> Self {
        let mut value = self.clone();
        value.max_results = value.max_results.clamp(1, 200);
        value
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperSettings {
    pub preset: String,
    pub custom_path: Option<String>,
}

impl Default for WallpaperSettings {
    fn default() -> Self {
        Self {
            preset: "system".into(),
            custom_path: None,
        }
    }
}

impl WallpaperSettings {
    pub const PRESETS: [&str; 4] = ["aurora", "dusk", "mesh", "grid"];

    pub fn clamped(&self) -> Self {
        let mut value = self.clone();
        let valid = matches!(value.preset.as_str(), "system" | "custom")
            || Self::PRESETS.contains(&value.preset.as_str());
        if !valid || (value.preset == "custom" && value.custom_path.is_none()) {
            value.preset = "system".into();
            value.custom_path = None;
        }
        if value.preset != "custom" {
            value.custom_path = None;
        }
        value
    }

    pub fn next_preset(&self) -> Self {
        let order = ["system", "aurora", "dusk", "mesh", "grid"];
        let current = order
            .iter()
            .position(|name| *name == self.preset)
            .unwrap_or(0);
        Self {
            preset: order[(current + 1) % order.len()].into(),
            custom_path: None,
        }
    }

    pub fn display_name(&self) -> &str {
        match self.preset.as_str() {
            "system" => "系统壁纸",
            "custom" => "自定义壁纸",
            "aurora" => "极光",
            "dusk" => "暮色",
            "mesh" => "流彩",
            "grid" => "网格",
            _ => "未知",
        }
    }
}

pub const ACCENT_PRESETS: [(u8, u8, u8); 6] = [
    (10, 132, 255),
    (24, 210, 176),
    (124, 92, 255),
    (255, 74, 160),
    (255, 157, 92),
    (255, 212, 0),
];

pub fn next_accent(current: Option<(u8, u8, u8)>) -> Option<(u8, u8, u8)> {
    let index = current
        .and_then(|color| ACCENT_PRESETS.iter().position(|preset| *preset == color))
        .map(|index| index + 1)
        .unwrap_or(0);
    Some(ACCENT_PRESETS[index % ACCENT_PRESETS.len()])
}

pub fn accent_hex(color: Option<(u8, u8, u8)>) -> String {
    color
        .map(|(r, g, b)| format!("#{r:02X}{g:02X}{b:02X}"))
        .unwrap_or_else(|| "默认".into())
}

fn default_onboarding_done() -> bool {
    true
}

fn deserialize_accent<'de, D>(deserializer: D) -> Result<Option<(u8, u8, u8)>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::Null => None,
        serde_json::Value::Array(values) if values.len() == 3 => {
            let mut channels = [0u8; 3];
            let mut valid = true;
            for (index, value) in values.iter().enumerate() {
                if let Some(channel) = value.as_u64().filter(|channel| *channel <= u8::MAX as u64) {
                    channels[index] = channel as u8;
                } else {
                    valid = false;
                    break;
                }
            }
            valid.then_some((channels[0], channels[1], channels[2]))
        }
        _ => None,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeSettings {
    pub schema_version: u32,
    pub glass: GlassSettings,
    pub dock: DockSettings,
    pub search: SearchSettings,
    pub reduced_motion: bool,
    pub wallpaper: WallpaperSettings,
    #[serde(default, deserialize_with = "deserialize_accent")]
    pub accent: Option<(u8, u8, u8)>,
    pub focus_mode: bool,
    #[serde(default = "default_onboarding_done")]
    pub onboarding_done: bool,
}

impl Default for NativeSettings {
    fn default() -> Self {
        Self {
            schema_version: 2,
            glass: GlassSettings::default(),
            dock: DockSettings::default(),
            search: SearchSettings::default(),
            reduced_motion: false,
            wallpaper: WallpaperSettings::default(),
            accent: None,
            focus_mode: false,
            onboarding_done: false,
        }
    }
}

impl NativeSettings {
    pub fn clamped(&self) -> Self {
        Self {
            schema_version: self.schema_version,
            glass: self.glass.clamped(),
            dock: self.dock.clamped(),
            search: self.search.clamped(),
            reduced_motion: self.reduced_motion,
            wallpaper: self.wallpaper.clamped(),
            accent: self.accent,
            focus_mode: self.focus_mode,
            onboarding_done: self.onboarding_done,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TodoItem {
    pub text: String,
    pub done: bool,
    pub created: u64,
}

fn finite_clamp(value: f32, min: f32, max: f32) -> f32 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

fn clamp_placement(mut placement: WindowPlacement) -> WindowPlacement {
    placement.width = placement.width.max(1);
    placement.height = placement.height.max(1);
    if placement.x <= -32_000 || placement.y <= -32_000 {
        placement.x = 0;
        placement.y = 0;
    }
    placement
}

#[derive(Clone, Debug)]
pub struct BatteryState {
    pub percent: u8,
    pub ac: bool,
    pub charging: bool,
}

#[derive(Clone, Debug)]
pub struct SysmonState {
    pub cpu: f64,
    pub mem_total: u64,
    pub mem_used: u64,
    pub battery: Option<BatteryState>,
    pub disk: Option<crate::disk::DriveSpace>,
    pub cores: Vec<f32>,
    pub net_down: u64,
    pub net_up: u64,
    pub cpu_history: Vec<f32>,
    pub mem_history: Vec<f32>,
    pub net_down_history: Vec<u64>,
    pub net_up_history: Vec<u64>,
}

impl Default for SysmonState {
    fn default() -> Self {
        Self {
            cpu: 0.0,
            mem_total: 0,
            mem_used: 0,
            battery: None,
            disk: None,
            cores: vec![],
            net_down: 0,
            net_up: 0,
            cpu_history: vec![],
            mem_history: vec![],
            net_down_history: vec![],
            net_up_history: vec![],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Desktop,
    Search,
    ControlCenter,
    Settings,
    TextInput,
    IngestPreview,
    Welcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTarget {
    Note,
    Todo,
    Yaml,
    RuleGroup,
    RadarFeed,
    AiBaseUrl,
    AiModel,
    AccentHex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Desktop,
    Rules,
    Transactions,
    Duplicates,
    Radar,
    Space,
    Ai,
    Weekly,
    More,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchAction {
    OpenSettings,
    OpenControlCenter,
    CollectDesktop,
    UndoLast,
    ToggleFocus,
    CycleTheme,
    CycleWallpaper,
    PickWallpaper,
    ResetWallpaper,
    TogglePause,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchResultKind {
    Action,
    App,
    File,
    NestFile,
    Todo,
    Radar,
}

#[derive(Clone, Debug)]
pub enum SearchTarget {
    Launch(String),
    OpenPath(String),
    RevealPath(String),
    ShowTodo(usize),
    OpenRadar(String),
    Action(SearchAction),
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub title: String,
    pub subtitle: String,
    pub kind: SearchResultKind,
    pub target: SearchTarget,
}

#[derive(Clone, Debug, Serialize)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ControlCenterState {
    pub volume: Option<f32>,
    pub brightness: Option<u8>,
    pub power_mode: usize,
    pub media: Option<MediaState>,
    pub audio_bands: Option<[u8; AUDIO_BAND_COUNT]>,
    pub audio_available: Option<bool>,
    pub watch_enabled: bool,
    pub radar_enabled: bool,
    pub busy: bool,
}

fn push_capped<T: Clone>(values: &mut Vec<T>, value: T, cap: usize) {
    values.push(value);
    if values.len() > cap {
        values.drain(0..values.len() - cap);
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub until_ms: u64,
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub surface: SurfaceId,
    pub offset: (f32, f32),
    pub start: (f32, f32),
    pub button: MouseButton,
    pub moved: bool,
}

#[derive(Clone, Debug)]
pub struct OverlayPress {
    pub point: (f32, f32),
    pub button: MouseButton,
}

#[derive(Clone, Debug)]
pub struct UiState {
    pub route: Route,
    pub search_query: String,
    pub search_results: Vec<SearchResult>,
    pub selected_search: usize,
    pub settings_tab: SettingsTab,
    pub text_target: TextTarget,
    pub text_buffer: String,
    pub control_center: ControlCenterState,
    pub toast: Option<Toast>,
    pub drag: Option<DragState>,
    pub overlay_press: Option<OverlayPress>,
    pub undo_all_armed_until: u64,
    pub paused: bool,
    pub auto_paused: bool,
    pub shelf_expanded: HashSet<String>,
    pub focus_alpha: f32,
    pub todo_scroll: usize,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            route: Route::Desktop,
            search_query: String::new(),
            search_results: vec![],
            selected_search: 0,
            settings_tab: SettingsTab::Desktop,
            text_target: TextTarget::Note,
            text_buffer: String::new(),
            control_center: ControlCenterState::default(),
            toast: None,
            drag: None,
            overlay_press: None,
            undo_all_armed_until: 0,
            paused: false,
            auto_paused: false,
            shelf_expanded: HashSet::new(),
            focus_alpha: 1.0,
            todo_scroll: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DockItem {
    pub name: String,
    pub launch: String,
    pub running: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WorkerState {
    pub next_request_id: RequestId,
    pub pending: HashMap<RequestId, &'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct AppMetrics {
    pub first_frame_ms: u64,
    pub render_frames: u64,
    pub render_cpu_ms_total: f32,
    pub capture_frames: u64,
    pub capture_presents: u64,
    pub capture_unchanged_skipped: u64,
    pub max_capture_fps: f32,
}

#[derive(Clone)]
pub struct AppState {
    pub settings: AppSettings,
    pub native: NativeSettings,
    pub layout: NativeLayout,
    pub theme: ThemeId,
    pub snapshot: crate::fs_core::Snapshot,
    pub desk_items: Vec<crate::fs_core::DeskItem>,
    pub sysmon: SysmonState,
    pub note: String,
    pub todos: Vec<TodoItem>,
    pub radar: crate::radar::RadarStore,
    pub weekly: crate::fs_core::WeeklyReport,
    pub ai_suggestions: Vec<crate::ai::AiSuggestion>,
    pub suggest_plan: Option<crate::fs_core::SuggestPlan>,
    pub batches: Vec<crate::fs_core::BatchInfo>,
    pub duplicates: Vec<crate::fs_core::DupSet>,
    pub disk_scan: Option<crate::disk::DiskScan>,
    pub ingest_preview: Option<crate::fs_core::IngestPreview>,
    pub last_undo_report: Option<crate::fs_core::UndoReport>,
    pub selected_batches: HashSet<String>,
    pub selected_duplicates: HashSet<String>,
    pub yaml_text: String,
    pub weekly_markdown: String,
    pub autostart: bool,
    pub context_menu: bool,
    pub keep_newest: bool,
    pub note_dirty_since: Option<u64>,
    pub last_note_save_ms: u64,
    pub ui: UiState,
    pub workers: WorkerState,
    pub metrics: AppMetrics,
    pub dock_items: Vec<DockItem>,
    pub dock_hovered: Option<usize>,
    pub desktop_pointer: Option<(f32, f32)>,
    pub dock_pointer: Option<(f32, f32)>,
    pub overlay_pointer: Option<(f32, f32)>,
    pub hovered_card: Option<SurfaceId>,
    pub last_sysmon_sample_ms: u64,
    pub last_watch_tick_ms: u64,
    pub last_radar_tick_ms: u64,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("theme", &self.theme)
            .field("note_len", &self.note.len())
            .field("todos", &self.todos.len())
            .field("route", &self.ui.route)
            .field("pending_workers", &self.workers.pending.len())
            .finish_non_exhaustive()
    }
}

impl AppState {
    pub fn load(
        store: &crate::store::Store,
        core_cfg: crate::fs_core::Config,
    ) -> Result<Self, String> {
        let settings = store.load_settings();
        let groups: Vec<(String, Vec<String>)> = settings
            .groups
            .iter()
            .map(|group| (group.name.clone(), group.exts.clone()))
            .collect();
        let snapshot = crate::fs_core::snapshot(&core_cfg);
        let desk_items = crate::fs_core::desk_items(&core_cfg, &groups);
        let weekly = crate::fs_core::weekly_report(&core_cfg);
        let config = store.load_config_json();
        let theme = config
            .get("theme")
            .and_then(serde_json::Value::as_str)
            .map(ThemeId::from_config)
            .unwrap_or_default();
        let native = store.load_native_settings();
        let mut ui = UiState::default();
        ui.control_center.watch_enabled = settings.auto_watch;
        ui.control_center.radar_enabled = settings.radar.enabled;
        if !native.onboarding_done {
            ui.route = Route::Welcome;
        }
        ui.focus_alpha = if native.focus_mode { 0.0 } else { 1.0 };
        Ok(Self {
            settings,
            native,
            layout: store.load_native_layout(),
            theme,
            snapshot,
            desk_items,
            sysmon: SysmonState::default(),
            note: store.load_note(),
            todos: store.load_todos(),
            radar: store.load_radar(),
            weekly,
            ai_suggestions: vec![],
            suggest_plan: None,
            batches: vec![],
            duplicates: vec![],
            disk_scan: None,
            ingest_preview: None,
            last_undo_report: None,
            selected_batches: HashSet::new(),
            selected_duplicates: HashSet::new(),
            yaml_text: String::new(),
            weekly_markdown: String::new(),
            autostart: false,
            context_menu: false,
            keep_newest: true,
            note_dirty_since: None,
            last_note_save_ms: 0,
            ui,
            workers: WorkerState::default(),
            metrics: AppMetrics::default(),
            dock_items: vec![],
            dock_hovered: None,
            desktop_pointer: None,
            dock_pointer: None,
            overlay_pointer: None,
            hovered_card: None,
            last_sysmon_sample_ms: 0,
            last_watch_tick_ms: 0,
            last_radar_tick_ms: 0,
        })
    }

    pub fn reduce(&mut self, event: Event, now_ms: u64) -> ReduceResult {
        let mut result = ReduceResult::default();
        match event {
            Event::Window(WindowEvent::Ready) => {
                result
                    .effects
                    .push(self.submit(CommandPayload::Snapshot, "snapshot"));
                result
                    .effects
                    .push(self.submit(CommandPayload::DeskItems, "desk-items"));
                result.redraw = true;
            }
            Event::Window(WindowEvent::Resized {
                target,
                width,
                height,
            }) => {
                match target {
                    WindowTarget::Desktop => {
                        self.layout.desktop.width = width.max(1);
                        self.layout.desktop.height = height.max(1);
                        result
                            .effects
                            .push(Effect::PersistNativeLayout(self.layout.clamped()));
                    }
                    WindowTarget::Dock => {
                        self.layout.dock.width = width.max(1);
                        self.layout.dock.height = height.max(1);
                        result
                            .effects
                            .push(Effect::PersistNativeLayout(self.layout.clamped()));
                    }
                    WindowTarget::Overlay => {}
                }
                result.redraw = true;
            }
            Event::Window(WindowEvent::Moved { target, placement }) => {
                match target {
                    WindowTarget::Desktop => self.layout.desktop = placement,
                    WindowTarget::Dock => self.layout.dock = placement,
                    WindowTarget::Overlay => {}
                }
                self.layout = self.layout.clamped();
                result
                    .effects
                    .push(Effect::PersistNativeLayout(self.layout.clone()));
                result.redraw = true;
            }
            Event::Window(WindowEvent::PointerDown {
                target,
                x,
                y,
                button,
                ..
            }) => {
                if target == WindowTarget::Overlay {
                    self.ui.overlay_press = Some(OverlayPress {
                        point: (x, y),
                        button,
                    });
                } else if target == WindowTarget::Desktop {
                    if let Some(surface) = self.hit_card(x, y) {
                        let max_z = self
                            .layout
                            .cards
                            .values()
                            .map(|card| card.z)
                            .max()
                            .unwrap_or(0);
                        if let Some(card) = self.layout.cards.get_mut(&surface) {
                            card.z = max_z.saturating_add(1);
                            self.ui.drag = Some(DragState {
                                surface,
                                offset: (x - card.rect.x, y - card.rect.y),
                                start: (x, y),
                                button,
                                moved: false,
                            });
                        }
                    }
                }
                result.redraw = true;
            }
            Event::Window(WindowEvent::PointerMove { target, x, y, .. }) => match target {
                WindowTarget::Desktop => {
                    let pointer = ((x / 4.0).round() * 4.0, (y / 4.0).round() * 4.0);
                    let hovered = self.hit_card(pointer.0, pointer.1);
                    if self.desktop_pointer != Some(pointer) || self.hovered_card != hovered {
                        self.desktop_pointer = Some(pointer);
                        self.hovered_card = hovered;
                        result.redraw = true;
                    }
                    if let Some(drag) = self.ui.drag.as_mut() {
                        if (x - drag.start.0).abs() + (y - drag.start.1).abs() > 4.0 {
                            drag.moved = true;
                        }
                        if drag.moved {
                            if let Some(card) = self.layout.cards.get_mut(&drag.surface) {
                                card.rect.x = (x - drag.offset.0).max(0.0);
                                card.rect.y = (y - drag.offset.1).max(0.0);
                                self.layout = self.layout.clamped();
                            }
                        }
                        result.redraw = true;
                    }
                }
                WindowTarget::Dock => {
                    let pointer = ((x / 4.0).round() * 4.0, (y / 4.0).round() * 4.0);
                    let hovered = self.dock_index_at(x, y);
                    if self.dock_pointer != Some(pointer) || hovered != self.dock_hovered {
                        self.dock_pointer = Some(pointer);
                        self.dock_hovered = hovered;
                        result.redraw = true;
                    }
                }
                WindowTarget::Overlay => {
                    let pointer = ((x / 4.0).round() * 4.0, (y / 4.0).round() * 4.0);
                    if self.overlay_pointer != Some(pointer) {
                        self.overlay_pointer = Some(pointer);
                        result.redraw = true;
                    }
                }
            },
            Event::Window(WindowEvent::PointerLeave { target }) => match target {
                WindowTarget::Desktop => {
                    self.desktop_pointer = None;
                    self.hovered_card = None;
                    result.redraw = true;
                }
                WindowTarget::Dock => {
                    self.dock_pointer = None;
                    self.dock_hovered = None;
                    result.redraw = true;
                }
                WindowTarget::Overlay => {
                    self.overlay_pointer = None;
                    result.redraw = true;
                }
            },
            Event::Window(WindowEvent::PointerUp {
                target,
                x,
                y,
                button,
                ..
            }) => {
                if target == WindowTarget::Overlay {
                    if let Some(press) = self.ui.overlay_press.take() {
                        if let Some(action) = crate::overlay_ui::action_at(self, press.point) {
                            self.apply_overlay_action(action, now_ms, &mut result);
                        }
                    }
                } else if target == WindowTarget::Dock {
                    if let Some(index) = self.dock_index_at(x, y) {
                        if let Some(item) = self.dock_items.get(index) {
                            result.effects.push(Effect::LaunchApp(item.launch.clone()));
                        }
                    }
                    self.dock_hovered = None;
                    result.redraw = true;
                } else if let Some(drag) = self.ui.drag.take() {
                    if drag.moved {
                        result
                            .effects
                            .push(Effect::PersistNativeLayout(self.layout.clamped()));
                    } else if let Some(rect) = self.layout.cards.get(&drag.surface).map(|c| c.rect)
                    {
                        let secondary = matches!(button, MouseButton::Right);
                        let action = if drag.surface == SurfaceId::Shelf {
                            crate::ui::shelf::action_at_with_button(self, rect, (x, y), secondary)
                                .map(UiAction::from)
                        } else {
                            crate::ui::widgets::action_at(
                                drag.surface,
                                rect,
                                self,
                                (x, y),
                                secondary,
                            )
                        };
                        if let Some(action) = action {
                            self.apply_ui_action(action, now_ms, &mut result);
                        }
                    }
                    result.redraw = true;
                }
            }
            Event::Window(WindowEvent::Wheel { delta, target }) => {
                if self.ui.route == Route::Search && !self.ui.search_results.is_empty() {
                    if delta < 0 {
                        self.ui.selected_search =
                            (self.ui.selected_search + 1) % self.ui.search_results.len();
                    } else if delta > 0 {
                        self.ui.selected_search = self
                            .ui
                            .selected_search
                            .checked_sub(1)
                            .unwrap_or(self.ui.search_results.len() - 1);
                    }
                    result.redraw = true;
                } else if target == WindowTarget::Desktop && !self.todos.is_empty() {
                    let over_todo = self.desktop_pointer.is_some_and(|point| {
                        self.hit_card(point.0, point.1) == Some(SurfaceId::Todo)
                    });
                    if over_todo {
                        let max_scroll = self.todos.len() - 1;
                        if delta < 0 {
                            self.ui.todo_scroll = (self.ui.todo_scroll + 1).min(max_scroll);
                        } else if delta > 0 {
                            self.ui.todo_scroll = self.ui.todo_scroll.saturating_sub(1);
                        }
                        result.redraw = true;
                    }
                }
            }
            Event::Window(WindowEvent::Char { ch, .. }) => {
                match self.ui.route {
                    Route::Search => {
                        if !ch.is_control() {
                            self.ui.search_query.push(ch);
                            self.refresh_search_results();
                        }
                    }
                    Route::TextInput
                        if !ch.is_control() && self.ui.text_buffer.chars().count() < 4096 =>
                    {
                        self.ui.text_buffer.push(ch);
                        if self.ui.text_target == TextTarget::Note {
                            self.note_dirty_since = Some(now_ms);
                        }
                    }
                    _ => {}
                }
                result.redraw = true;
            }
            Event::Window(WindowEvent::Key { vk, .. }) => {
                match vk {
                    0x1B => {
                        if self.ui.route == Route::IngestPreview {
                            self.ingest_preview = None;
                            self.ui.route = Route::Desktop;
                            result.effects.push(Effect::CloseOverlay);
                        } else if self.ui.route == Route::TextInput {
                            self.ui.text_buffer.clear();
                            self.note_dirty_since = None;
                            self.ui.route = if matches!(
                                self.ui.text_target,
                                TextTarget::Note | TextTarget::Todo
                            ) {
                                Route::Desktop
                            } else {
                                Route::Settings
                            };
                            if self.ui.route == Route::Desktop {
                                result.effects.push(Effect::CloseOverlay);
                            }
                        } else if self.ui.route == Route::Welcome {
                            self.native.onboarding_done = true;
                            result
                                .effects
                                .push(Effect::PersistNativeSettings(self.native.clone()));
                            self.ui.route = Route::Desktop;
                            result.effects.push(Effect::CloseOverlay);
                        } else {
                            self.ui.route = Route::Desktop;
                            result.effects.push(Effect::CloseOverlay);
                        }
                    }
                    0x0D => match self.ui.route {
                        Route::TextInput => self.commit_text_input(&mut result),
                        Route::Search => {
                            if let Some(selected) =
                                self.ui.search_results.get(self.ui.selected_search).cloned()
                            {
                                self.activate_search_result(selected, &mut result);
                            }
                        }
                        Route::IngestPreview => self.apply_overlay_action(
                            crate::overlay_ui::OverlayAction::ConfirmIngestPreview,
                            now_ms,
                            &mut result,
                        ),
                        _ => {}
                    },
                    0x08 => match self.ui.route {
                        Route::TextInput => {
                            self.ui.text_buffer.pop();
                            if self.ui.text_target == TextTarget::Note {
                                self.note_dirty_since = Some(now_ms);
                            }
                        }
                        Route::Search => {
                            self.ui.search_query.pop();
                            self.refresh_search_results();
                        }
                        _ => {}
                    },
                    0x26 => {
                        if self.ui.route == Route::Search && !self.ui.search_results.is_empty() {
                            self.ui.selected_search = self
                                .ui
                                .selected_search
                                .checked_sub(1)
                                .unwrap_or(self.ui.search_results.len() - 1);
                        }
                    }
                    0x28 if self.ui.route == Route::Search
                        && !self.ui.search_results.is_empty() =>
                    {
                        self.ui.selected_search =
                            (self.ui.selected_search + 1) % self.ui.search_results.len();
                    }
                    _ => {}
                }
                result.redraw = true;
            }
            Event::Window(WindowEvent::FocusChanged { .. }) => {}
            Event::Window(WindowEvent::DropFiles { paths, .. }) => {
                if !paths.is_empty() {
                    self.begin_ingest_preview(
                        CommandPayload::PreviewIngest { paths },
                        "ingest-preview",
                        &mut result,
                    );
                }
            }
            Event::Window(WindowEvent::DropUriList { uris, .. }) => {
                if !uris.is_empty() {
                    let paths = uris.into_iter().map(|uri| format!("@url|{uri}")).collect();
                    self.begin_ingest_preview(
                        CommandPayload::PreviewIngest { paths },
                        "ingest-preview",
                        &mut result,
                    );
                }
            }
            Event::Window(WindowEvent::DisplayChanged | WindowEvent::WallpaperChanged) => {
                result.redraw = true;
            }
            Event::Window(WindowEvent::DpiChanged { .. }) => {
                result.redraw = true;
            }
            Event::Window(WindowEvent::CloseRequested { target }) => {
                if target == WindowTarget::Overlay {
                    self.ingest_preview = None;
                    self.ui.route = Route::Desktop;
                    result.effects.push(Effect::CloseOverlay);
                }
            }
            Event::Tick { now_ms: tick_ms } => return self.tick(tick_ms),
            Event::AnimationTick { .. } => {
                if self.native.reduced_motion {
                    self.ui.focus_alpha = self.focus_target();
                } else {
                    self.update_focus_animation();
                }
                result.redraw = true;
            }
            Event::Hotkey(hotkey) => match hotkey {
                Hotkey::CollectDesktop => self.begin_ingest_preview(
                    CommandPayload::PreviewDesktop,
                    "ingest-preview",
                    &mut result,
                ),
                Hotkey::ToggleSurfaces => {
                    self.ui.paused = !self.ui.paused;
                    result.redraw = true;
                }
                Hotkey::UndoLast => {
                    result
                        .effects
                        .push(self.submit(CommandPayload::UndoLast, "undo"));
                }
                Hotkey::OpenSearch => {
                    self.ui.route = Route::Search;
                    self.ui.search_query.clear();
                    self.ui.selected_search = 0;
                    self.refresh_search_results();
                    result.effects.push(Effect::FocusOverlay);
                    result.redraw = true;
                }
                Hotkey::ToggleFocus => {
                    self.apply_overlay_action(
                        crate::overlay_ui::OverlayAction::ToggleFocus,
                        now_ms,
                        &mut result,
                    );
                }
            },
            Event::Tray(command) => match command {
                TrayCommand::CollectDesktop => self.begin_ingest_preview(
                    CommandPayload::PreviewDesktop,
                    "ingest-preview",
                    &mut result,
                ),
                TrayCommand::UndoLast => {
                    result
                        .effects
                        .push(self.submit(CommandPayload::UndoLast, "undo"));
                }
                TrayCommand::TogglePause => {
                    self.ui.paused = !self.ui.paused;
                    result.redraw = true;
                }
                TrayCommand::OpenSearch => {
                    self.ui.route = Route::Search;
                    self.ui.search_query.clear();
                    self.ui.selected_search = 0;
                    self.refresh_search_results();
                    result.effects.push(Effect::FocusOverlay);
                    result.redraw = true;
                }
                TrayCommand::OpenControlCenter => {
                    self.ui.route = Route::ControlCenter;
                    result.effects.push(Effect::FocusOverlay);
                    result
                        .effects
                        .push(self.submit(CommandPayload::RefreshControlCenter, "control-center"));
                    result.redraw = true;
                }
                TrayCommand::OpenSettings => {
                    self.ui.route = Route::Settings;
                    result.effects.push(Effect::FocusOverlay);
                    result.redraw = true;
                }
                TrayCommand::Quit => result.effects.push(Effect::Quit),
            },
            Event::Worker(worker) => self.reduce_worker(worker, now_ms, &mut result),
            Event::Backdrop(notice) => result.redraw = notice.layout_changed,
            Event::FirstFrame => self.metrics.first_frame_ms = now_ms,
            Event::Quit => result.effects.push(Effect::Quit),
        }
        result
    }

    pub fn tick(&mut self, now_ms: u64) -> ReduceResult {
        let expired = self
            .ui
            .toast
            .as_ref()
            .map(|toast| toast.until_ms <= now_ms)
            .unwrap_or(false);
        if expired {
            self.ui.toast = None;
        }

        let mut effects = vec![];
        let mut redraw = expired;
        if self.ui.route == Route::TextInput
            && self.ui.text_target == TextTarget::Note
            && self
                .note_dirty_since
                .is_some_and(|since| now_ms.saturating_sub(since) >= 500)
            && self.note != self.ui.text_buffer
            && !self.has_pending("save-note")
        {
            self.note = self.ui.text_buffer.clone();
            self.note_dirty_since = None;
            self.last_note_save_ms = now_ms;
            redraw = true;
            effects.push(self.submit(
                CommandPayload::SaveNote {
                    text: self.note.clone(),
                },
                "save-note",
            ));
        }

        if self.settings.auto_watch
            && (self.last_watch_tick_ms == 0
                || now_ms.saturating_sub(self.last_watch_tick_ms) >= 5_000)
            && !self.has_pending("watch")
        {
            self.last_watch_tick_ms = now_ms;
            effects.push(self.submit(CommandPayload::WatchTick, "watch"));
        }

        if self.settings.radar.enabled
            && (self.last_radar_tick_ms == 0
                || now_ms.saturating_sub(self.last_radar_tick_ms)
                    >= self.settings.radar.interval_min.max(5) as u64 * 60_000)
            && !self.has_pending("radar")
        {
            self.last_radar_tick_ms = now_ms;
            effects.push(self.submit(CommandPayload::FetchRadar, "radar"));
        }

        // Tick 只做轻量检查；系统指标每 10s 采样一次，避免空闲时
        // 高频触发整桌重绘。渲染层仍按可见值 dirty key 决定是否出帧。
        if self.last_sysmon_sample_ms == 0
            || now_ms.saturating_sub(self.last_sysmon_sample_ms) >= 10_000
        {
            self.last_sysmon_sample_ms = now_ms;
            redraw = true;
            self.sysmon.cpu = crate::layer::cpu_usage();
            self.sysmon.cores = crate::layer::cpu_cores();
            if let Some((total, avail)) = crate::layer::memory() {
                self.sysmon.mem_total = total;
                self.sysmon.mem_used = total.saturating_sub(avail);
            }
            self.sysmon.battery =
                crate::layer::battery().map(|(percent, ac, charging)| BatteryState {
                    percent,
                    ac,
                    charging,
                });
            self.sysmon.disk = crate::disk::drive_space_of(std::path::Path::new("C:\\"));
            let (down, up) = crate::layer::net_rates();
            self.sysmon.net_down = down;
            self.sysmon.net_up = up;
            push_capped(&mut self.sysmon.cpu_history, self.sysmon.cpu as f32, 60);
            push_capped(
                &mut self.sysmon.mem_history,
                if self.sysmon.mem_total == 0 {
                    0.0
                } else {
                    self.sysmon.mem_used as f32 / self.sysmon.mem_total as f32
                },
                60,
            );
            push_capped(&mut self.sysmon.net_down_history, down, 60);
            push_capped(&mut self.sysmon.net_up_history, up, 60);
        }

        ReduceResult { effects, redraw }
    }

    pub fn allocate_request_id(&mut self) -> RequestId {
        let current = self.workers.next_request_id.max(1);
        self.workers.next_request_id = current.saturating_add(1);
        current
    }

    pub fn is_animating(&self) -> bool {
        self.ui.drag.is_some() || (self.ui.focus_alpha - self.focus_target()).abs() > 0.01
    }

    fn focus_target(&self) -> f32 {
        if self.native.focus_mode {
            0.0
        } else {
            1.0
        }
    }

    fn update_focus_animation(&mut self) {
        let target = self.focus_target();
        let delta = target - self.ui.focus_alpha;
        if delta.abs() <= 0.01 {
            self.ui.focus_alpha = target;
        } else {
            self.ui.focus_alpha += delta * 0.24;
        }
    }

    pub fn refresh_search_results(&mut self) {
        let apps = crate::shell::app_catalog::cached();
        let sources = crate::shell::search::SearchSources {
            apps: &apps,
            files: &self.desk_items,
            nest: &self.snapshot.inbox,
            todos: &self.todos,
            radar: &self.radar.items,
        };
        self.ui.search_results = crate::shell::search::search(
            &self.ui.search_query,
            sources,
            self.native.search.max_results,
        );
        if self.ui.selected_search >= self.ui.search_results.len() {
            self.ui.selected_search = 0;
        }
    }

    fn activate_search_result(
        &mut self,
        selected: crate::app::SearchResult,
        result: &mut ReduceResult,
    ) {
        match selected.target {
            crate::app::SearchTarget::Launch(spec) => result.effects.push(Effect::LaunchApp(spec)),
            crate::app::SearchTarget::OpenPath(path) => result.effects.push(Effect::OpenPath(path)),
            crate::app::SearchTarget::RevealPath(path) => {
                result.effects.push(Effect::RevealPath(path))
            }
            crate::app::SearchTarget::ShowTodo(index) => {
                let Some(text) = self.todos.get(index).map(|todo| todo.text.clone()) else {
                    return;
                };
                self.ui.todo_scroll = index;
                if self.native.focus_mode {
                    self.native.focus_mode = false;
                    self.ui.focus_alpha = 1.0;
                    result
                        .effects
                        .push(Effect::PersistNativeSettings(self.native.clone()));
                }
                if self.layout.cards.values().any(|card| card.z == u32::MAX) {
                    let mut surfaces: Vec<_> = self.layout.cards.keys().copied().collect();
                    surfaces.sort_by_key(|surface| self.layout.cards[surface].z);
                    for (rank, surface) in surfaces.into_iter().enumerate() {
                        if let Some(card) = self.layout.cards.get_mut(&surface) {
                            card.z = rank as u32;
                        }
                    }
                }
                let next_z = self
                    .layout
                    .cards
                    .values()
                    .map(|card| card.z)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1);
                if let Some(card) = self.layout.cards.get_mut(&SurfaceId::Todo) {
                    card.z = next_z;
                    result
                        .effects
                        .push(Effect::PersistNativeLayout(self.layout.clamped()));
                }
                self.ui.route = Route::Desktop;
                result.effects.push(Effect::CloseOverlay);
                self.toast(format!("已定位待办：{text}"), crate::fs_core::now_ms());
            }
            crate::app::SearchTarget::OpenRadar(link) => {
                result.effects.push(Effect::OpenPath(link))
            }
            crate::app::SearchTarget::Action(action) => {
                match action {
                    crate::app::SearchAction::OpenSettings => {
                        self.ui.route = Route::Settings;
                        result.effects.push(Effect::FocusOverlay);
                        result.redraw = true;
                        return;
                    }
                    crate::app::SearchAction::OpenControlCenter => {
                        self.ui.route = Route::ControlCenter;
                        result.effects.push(Effect::FocusOverlay);
                        result.effects.push(
                            self.submit(CommandPayload::RefreshControlCenter, "control-center"),
                        );
                        result.redraw = true;
                        return;
                    }
                    crate::app::SearchAction::CollectDesktop => {
                        self.begin_ingest_preview(
                            CommandPayload::PreviewDesktop,
                            "ingest-preview",
                            result,
                        );
                        return;
                    }
                    crate::app::SearchAction::UndoLast => {
                        result
                            .effects
                            .push(self.submit(CommandPayload::UndoLast, "undo"));
                    }
                    crate::app::SearchAction::ToggleFocus => {
                        self.apply_overlay_action(
                            crate::overlay_ui::OverlayAction::ToggleFocus,
                            crate::fs_core::now_ms(),
                            result,
                        );
                    }
                    crate::app::SearchAction::CycleTheme => {
                        self.apply_overlay_action(
                            crate::overlay_ui::OverlayAction::CycleTheme,
                            crate::fs_core::now_ms(),
                            result,
                        );
                    }
                    crate::app::SearchAction::CycleWallpaper => {
                        self.apply_overlay_action(
                            crate::overlay_ui::OverlayAction::CycleWallpaper,
                            crate::fs_core::now_ms(),
                            result,
                        );
                    }
                    crate::app::SearchAction::PickWallpaper => {
                        self.apply_overlay_action(
                            crate::overlay_ui::OverlayAction::PickWallpaper,
                            crate::fs_core::now_ms(),
                            result,
                        );
                    }
                    crate::app::SearchAction::ResetWallpaper => {
                        self.apply_overlay_action(
                            crate::overlay_ui::OverlayAction::ResetWallpaper,
                            crate::fs_core::now_ms(),
                            result,
                        );
                    }
                    crate::app::SearchAction::TogglePause => {
                        self.ui.paused = !self.ui.paused;
                    }
                }
                self.ui.route = Route::Desktop;
                result.effects.push(Effect::CloseOverlay);
                result.redraw = true;
                return;
            }
        }
        self.ui.route = Route::Desktop;
        result.effects.push(Effect::CloseOverlay);
        result.redraw = true;
    }

    fn apply_overlay_action(
        &mut self,
        action: crate::overlay_ui::OverlayAction,
        _now_ms: u64,
        result: &mut ReduceResult,
    ) {
        use crate::overlay_ui::OverlayAction;
        match action {
            OverlayAction::SelectSearch(index) => {
                if let Some(selected) = self.ui.search_results.get(index).cloned() {
                    self.activate_search_result(selected, result);
                }
            }
            OverlayAction::SettingsTab(tab) => {
                self.ui.settings_tab = tab;
                match tab {
                    crate::app::SettingsTab::Transactions => {
                        result
                            .effects
                            .push(self.submit(CommandPayload::ListBatches, "batches"));
                    }
                    crate::app::SettingsTab::Duplicates => {
                        result
                            .effects
                            .push(self.submit(CommandPayload::FindDuplicates, "duplicates"));
                    }
                    crate::app::SettingsTab::Weekly => {
                        result
                            .effects
                            .push(self.submit(CommandPayload::WeeklyReport, "weekly"));
                    }
                    crate::app::SettingsTab::More => {
                        result
                            .effects
                            .push(self.submit(CommandPayload::QueryIntegrations, "integrations"));
                    }
                    _ => {}
                }
            }
            OverlayAction::ToggleWatch => {
                self.ui.control_center.watch_enabled = !self.ui.control_center.watch_enabled;
                self.settings.auto_watch = self.ui.control_center.watch_enabled;
                result
                    .effects
                    .push(Effect::PersistSettings(self.settings.clone()));
            }
            OverlayAction::ToggleRadar => {
                self.ui.control_center.radar_enabled = !self.ui.control_center.radar_enabled;
                self.settings.radar.enabled = self.ui.control_center.radar_enabled;
                result
                    .effects
                    .push(Effect::PersistSettings(self.settings.clone()));
                if self.settings.radar.enabled {
                    result
                        .effects
                        .push(self.submit(CommandPayload::FetchRadar, "radar"));
                }
            }
            OverlayAction::VolumeDown => {
                let value = (self.ui.control_center.volume.unwrap_or(0.5) - 0.1).clamp(0.0, 1.0);
                self.ui.control_center.volume = Some(value);
                result.effects.push(Effect::SetVolume(value));
            }
            OverlayAction::SetVolume(value) => {
                let value = value.clamp(0.0, 1.0);
                self.ui.control_center.volume = Some(value);
                result.effects.push(Effect::SetVolume(value));
            }
            OverlayAction::VolumeUp => {
                let value = (self.ui.control_center.volume.unwrap_or(0.5) + 0.1).clamp(0.0, 1.0);
                self.ui.control_center.volume = Some(value);
                result.effects.push(Effect::SetVolume(value));
            }
            OverlayAction::BrightnessDown => {
                let value = self
                    .ui
                    .control_center
                    .brightness
                    .unwrap_or(50)
                    .saturating_sub(10);
                self.ui.control_center.brightness = Some(value);
                result.effects.push(Effect::SetBrightness(value));
            }
            OverlayAction::SetBrightness(value) => {
                let value = value.min(100);
                self.ui.control_center.brightness = Some(value);
                result.effects.push(Effect::SetBrightness(value));
            }
            OverlayAction::BrightnessUp => {
                let value = self
                    .ui
                    .control_center
                    .brightness
                    .unwrap_or(50)
                    .saturating_add(10)
                    .min(100);
                self.ui.control_center.brightness = Some(value);
                result.effects.push(Effect::SetBrightness(value));
            }
            OverlayAction::CyclePower => {
                let next = (self.ui.control_center.power_mode + 1) % 3;
                self.ui.control_center.power_mode = next;
                result.effects.push(Effect::SetPowerMode(next));
            }
            OverlayAction::MediaPrevious => {
                result.effects.push(Effect::MediaCommand(
                    crate::shell::system_controls::MediaCommand::Previous,
                ));
                result
                    .effects
                    .push(self.submit(CommandPayload::RefreshControlCenter, "media-refresh"));
            }
            OverlayAction::MediaPlayPause => {
                result.effects.push(Effect::MediaCommand(
                    crate::shell::system_controls::MediaCommand::PlayPause,
                ));
                result
                    .effects
                    .push(self.submit(CommandPayload::RefreshControlCenter, "media-refresh"));
            }
            OverlayAction::MediaNext => {
                result.effects.push(Effect::MediaCommand(
                    crate::shell::system_controls::MediaCommand::Next,
                ));
                result
                    .effects
                    .push(self.submit(CommandPayload::RefreshControlCenter, "media-refresh"));
            }
            OverlayAction::SaveText => self.commit_text_input(result),
            OverlayAction::CancelText | OverlayAction::Close => {
                self.ui.text_buffer.clear();
                self.ui.route =
                    if matches!(self.ui.text_target, TextTarget::Note | TextTarget::Todo) {
                        Route::Desktop
                    } else {
                        Route::Settings
                    };
                if self.ui.route == Route::Desktop {
                    result.effects.push(Effect::CloseOverlay);
                }
            }
            OverlayAction::CollectDesktop => {
                result
                    .effects
                    .push(self.submit(CommandPayload::CollectDesktop, "collect"));
            }
            OverlayAction::ConfirmIngestPreview => {
                if let Some(preview) = self.ingest_preview.take() {
                    let paths: Vec<String> = preview
                        .items
                        .into_iter()
                        .filter(|item| item.status == crate::fs_core::PreviewStatus::Ready)
                        .map(|item| item.source)
                        .collect();
                    if !paths.is_empty() {
                        result
                            .effects
                            .push(self.submit(CommandPayload::Ingest { paths }, "ingest"));
                    }
                }
                self.ui.route = Route::Desktop;
                result.effects.push(Effect::CloseOverlay);
            }
            OverlayAction::CancelIngestPreview => {
                self.ingest_preview = None;
                self.ui.route = Route::Desktop;
                result.effects.push(Effect::CloseOverlay);
            }
            OverlayAction::UndoLast => {
                result
                    .effects
                    .push(self.submit(CommandPayload::UndoLast, "undo"));
            }
            OverlayAction::UndoAll => {
                if self.ui.undo_all_armed_until > _now_ms {
                    self.ui.undo_all_armed_until = 0;
                    result
                        .effects
                        .push(self.submit(CommandPayload::UndoAll, "undo-all"));
                } else {
                    self.ui.undo_all_armed_until = _now_ms.saturating_add(3000);
                    self.toast("再次点击「全部复原」以确认", _now_ms);
                }
            }
            OverlayAction::CycleTheme => {
                let current = ThemeId::ALL
                    .iter()
                    .position(|theme| *theme == self.theme)
                    .unwrap_or(0);
                self.theme = ThemeId::ALL[(current + 1) % ThemeId::ALL.len()];
                result.effects.push(Effect::PersistTheme(self.theme));
            }
            OverlayAction::CycleWallpaper => {
                self.native.wallpaper = self.native.wallpaper.next_preset();
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                result.effects.push(Effect::ReloadWallpaper);
                result.redraw = true;
            }
            OverlayAction::PickWallpaper => {
                result.effects.push(Effect::PickWallpaper);
            }
            OverlayAction::ResetWallpaper => {
                self.native.wallpaper = crate::app::WallpaperSettings::default();
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                result.effects.push(Effect::ReloadWallpaper);
                result.redraw = true;
            }
            OverlayAction::ToggleFocus => {
                self.native.focus_mode = !self.native.focus_mode;
                self.ui.drag = None;
                if self.native.reduced_motion {
                    self.ui.focus_alpha = self.focus_target();
                }
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                self.toast(
                    if self.native.focus_mode {
                        "专注模式已开启"
                    } else {
                        "专注模式已关闭"
                    },
                    _now_ms,
                );
                result.redraw = true;
            }
            OverlayAction::CycleAccent => {
                self.native.accent = crate::app::next_accent(self.native.accent);
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                result.redraw = true;
            }
            OverlayAction::EditAccent => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::AccentHex;
                self.ui.text_buffer = self
                    .native
                    .accent
                    .map(|(r, g, b)| format!("{r:02X}{g:02X}{b:02X}"))
                    .unwrap_or_default();
                result.effects.push(Effect::FocusOverlay);
            }
            OverlayAction::ResetAccent => {
                self.native.accent = None;
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                result.redraw = true;
            }
            OverlayAction::DismissOnboarding => {
                self.native.onboarding_done = true;
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                self.ui.route = Route::Desktop;
                result.effects.push(Effect::CloseOverlay);
                result.redraw = true;
            }
            OverlayAction::StartOnboarding => {
                self.native.onboarding_done = true;
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                self.ui.route = Route::Search;
                self.ui.search_query.clear();
                self.ui.selected_search = 0;
                self.refresh_search_results();
                result.effects.push(Effect::FocusOverlay);
                result.redraw = true;
            }
            OverlayAction::SuggestPlan => {
                self.suggest_plan = None;
                result
                    .effects
                    .push(self.submit(CommandPayload::SuggestPlan { threshold: 3 }, "suggest"));
            }
            OverlayAction::ApplyPlan => {
                if let Some(plan) = self.suggest_plan.clone() {
                    for group in plan.suggested {
                        if !self
                            .settings
                            .groups
                            .iter()
                            .any(|existing| existing.name == group.name)
                        {
                            self.settings.groups.push(crate::settings::GroupRule {
                                name: group.name,
                                exts: group.exts,
                            });
                        }
                    }
                    result
                        .effects
                        .push(Effect::PersistSettings(self.settings.clone()));
                    self.toast("已应用推荐分组", _now_ms);
                }
            }
            OverlayAction::ExportYaml => {
                result
                    .effects
                    .push(self.submit(CommandPayload::ExportYaml, "export-yaml"));
            }
            OverlayAction::ImportYaml => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::Yaml;
                self.ui.text_buffer = self.yaml_text.clone();
                result.effects.push(Effect::FocusOverlay);
            }
            OverlayAction::AddRuleGroup => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::RuleGroup;
                self.ui.text_buffer.clear();
                result.effects.push(Effect::FocusOverlay);
            }
            OverlayAction::RefreshBatches => {
                result
                    .effects
                    .push(self.submit(CommandPayload::ListBatches, "batches"));
            }
            OverlayAction::ToggleBatch(batch) => {
                if !self.selected_batches.remove(&batch) {
                    self.selected_batches.insert(batch);
                }
            }
            OverlayAction::UndoSelectedBatches => {
                if self.selected_batches.is_empty() {
                    self.toast("请先勾选要复原的事务批次", _now_ms);
                } else {
                    let batches = self.selected_batches.iter().cloned().collect();
                    result
                        .effects
                        .push(self.submit(CommandPayload::UndoBatches { batches }, "undo-batches"));
                }
            }
            OverlayAction::RefreshDuplicates => {
                result
                    .effects
                    .push(self.submit(CommandPayload::FindDuplicates, "duplicates"));
            }
            OverlayAction::ToggleDuplicate(sha) => {
                if !self.selected_duplicates.remove(&sha) {
                    self.selected_duplicates.insert(sha);
                }
            }
            OverlayAction::ArchiveSelectedDuplicates => {
                if self.selected_duplicates.is_empty() {
                    self.toast("请先勾选重复文件组", _now_ms);
                } else {
                    let shas = self.selected_duplicates.iter().cloned().collect();
                    result.effects.push(self.submit(
                        CommandPayload::ArchiveDuplicates {
                            shas,
                            keep_newest: self.keep_newest,
                        },
                        "archive-duplicates",
                    ));
                }
            }
            OverlayAction::ToggleKeepNewest => self.keep_newest = !self.keep_newest,
            OverlayAction::ScanDisk => {
                result.effects.push(self.submit(
                    CommandPayload::ScanDisk {
                        root: std::path::PathBuf::from("C:\\"),
                        max_nodes: 200_000,
                        max_ms: 15_000,
                    },
                    "disk-scan",
                ));
            }
            OverlayAction::DrillDisk(path) => {
                result.effects.push(self.submit(
                    CommandPayload::ScanDisk {
                        root: std::path::PathBuf::from(path),
                        max_nodes: 200_000,
                        max_ms: 15_000,
                    },
                    "disk-scan",
                ));
            }
            OverlayAction::RefreshRadar => {
                result
                    .effects
                    .push(self.submit(CommandPayload::FetchRadar, "radar"));
            }
            OverlayAction::AddRadarFeed => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::RadarFeed;
                self.ui.text_buffer.clear();
                result.effects.push(Effect::FocusOverlay);
            }
            OverlayAction::RadarIntervalDown => {
                self.settings.radar.interval_min =
                    self.settings.radar.interval_min.saturating_sub(5).max(5);
                result
                    .effects
                    .push(Effect::PersistSettings(self.settings.clone()));
            }
            OverlayAction::RadarIntervalUp => {
                self.settings.radar.interval_min = (self.settings.radar.interval_min + 5).min(1440);
                result
                    .effects
                    .push(Effect::PersistSettings(self.settings.clone()));
            }
            OverlayAction::ClassifyAi => {
                let files = self
                    .desk_items
                    .iter()
                    .take(1000)
                    .map(|item| (item.path.clone(), item.name.clone()))
                    .collect();
                result
                    .effects
                    .push(self.submit(CommandPayload::ClassifyAi { files }, "ai-classify"));
            }
            OverlayAction::EditAiBaseUrl => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::AiBaseUrl;
                self.ui.text_buffer = self.settings.ai.base_url.clone();
                result.effects.push(Effect::FocusOverlay);
            }
            OverlayAction::EditAiModel => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::AiModel;
                self.ui.text_buffer = self.settings.ai.model.clone();
                result.effects.push(Effect::FocusOverlay);
            }
            OverlayAction::ApplyAi => {
                if self.ai_suggestions.is_empty() {
                    self.toast("暂无可应用的 AI 建议", _now_ms);
                } else {
                    let suggestions = self.ai_suggestions.clone();
                    result
                        .effects
                        .push(self.submit(CommandPayload::ApplyAi { suggestions }, "ai-apply"));
                }
            }
            OverlayAction::RefreshWeekly => {
                result
                    .effects
                    .push(self.submit(CommandPayload::WeeklyReport, "weekly"));
            }
            OverlayAction::ExportWeekly => {
                let markdown = self.weekly_markdown();
                let path = export_path("weekly-report.md");
                self.weekly_markdown = markdown.clone();
                result.effects.push(Effect::WriteTextFile {
                    path,
                    text: markdown,
                });
                self.toast("周报已导出", _now_ms);
            }
            OverlayAction::ToggleAutostart => {
                result.effects.push(self.submit(
                    CommandPayload::SetAutostart {
                        enabled: !self.autostart,
                    },
                    "autostart",
                ));
            }
            OverlayAction::ToggleContextMenu => {
                result.effects.push(self.submit(
                    CommandPayload::SetContextMenu {
                        enabled: !self.context_menu,
                    },
                    "context-menu",
                ));
            }
            OverlayAction::LaunchLegacy => result.effects.push(Effect::LaunchLegacy),
        }
        result.redraw = true;
    }

    fn commit_text_input(&mut self, result: &mut ReduceResult) {
        match self.ui.text_target {
            TextTarget::Note => {
                self.note = self.ui.text_buffer.clone();
                result.effects.push(Effect::SaveNote(self.note.clone()));
            }
            TextTarget::Todo => {
                let text = self.ui.text_buffer.trim().to_string();
                if !text.is_empty() && self.todos.len() < 100 {
                    self.todos.push(TodoItem {
                        text,
                        done: false,
                        created: crate::fs_core::now_ms(),
                    });
                    self.ui.todo_scroll = self.todos.len() - 1;
                    result.effects.push(Effect::SaveTodos(self.todos.clone()));
                }
            }
            TextTarget::Yaml => {
                let text = self.ui.text_buffer.clone();
                result
                    .effects
                    .push(self.submit(CommandPayload::ImportYaml { text }, "import-yaml"));
            }
            TextTarget::RuleGroup => {
                let raw = self.ui.text_buffer.clone();
                let normalized = raw.replace('：', ":");
                if let Some((name, exts)) = normalized.split_once(':') {
                    let name = name.trim();
                    let exts = exts
                        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '，')
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(|value| value.trim_start_matches('.').to_ascii_lowercase())
                        .collect::<Vec<_>>();
                    if !name.is_empty()
                        && !self.settings.groups.iter().any(|group| group.name == name)
                    {
                        self.settings.groups.push(crate::settings::GroupRule {
                            name: name.into(),
                            exts,
                        });
                        result
                            .effects
                            .push(Effect::PersistSettings(self.settings.clone()));
                    }
                }
            }
            TextTarget::RadarFeed => {
                let feed = self.ui.text_buffer.trim().to_string();
                if (feed.starts_with("http://") || feed.starts_with("https://"))
                    && !self.settings.radar.feeds.contains(&feed)
                    && self.settings.radar.feeds.len() < 20
                {
                    self.settings.radar.feeds.push(feed);
                    result
                        .effects
                        .push(Effect::PersistSettings(self.settings.clone()));
                }
            }
            TextTarget::AiBaseUrl => {
                let value = self.ui.text_buffer.trim().to_string();
                if value.starts_with("http://") || value.starts_with("https://") {
                    self.settings.ai.base_url = value;
                    result
                        .effects
                        .push(Effect::PersistSettings(self.settings.clone()));
                }
            }
            TextTarget::AiModel => {
                let value = self.ui.text_buffer.trim().to_string();
                if !value.is_empty() {
                    self.settings.ai.model = value;
                    result
                        .effects
                        .push(Effect::PersistSettings(self.settings.clone()));
                }
            }
            TextTarget::AccentHex => {
                let raw = self.ui.text_buffer.trim().trim_start_matches('#');
                let parsed = if raw.len() == 6 && raw.is_ascii() {
                    u8::from_str_radix(&raw[0..2], 16)
                        .ok()
                        .zip(u8::from_str_radix(&raw[2..4], 16).ok())
                        .zip(u8::from_str_radix(&raw[4..6], 16).ok())
                } else {
                    None
                };
                if let Some(((r, g), b)) = parsed {
                    self.native.accent = Some((r, g, b));
                    result
                        .effects
                        .push(Effect::PersistNativeSettings(self.native.clone()));
                } else {
                    self.toast("请输入 6 位 HEX，例如 0A84FF", crate::fs_core::now_ms());
                }
            }
        }
        let returns_to_settings =
            !matches!(self.ui.text_target, TextTarget::Note | TextTarget::Todo);
        self.ui.text_buffer.clear();
        self.note_dirty_since = None;
        self.ui.route = if returns_to_settings {
            Route::Settings
        } else {
            Route::Desktop
        };
        if self.ui.route == Route::Desktop {
            result.effects.push(Effect::CloseOverlay);
        }
    }

    fn weekly_markdown(&self) -> String {
        let mut text = String::new();
        text.push_str("# 归巢归档周报\n\n");
        text.push_str(&format!(
            "- 归档文件：{} 项 / {} 字节\n- 复原文件：{} 项 / {} 字节\n- 重复清理节省：{} 字节\n",
            self.weekly.archived_files,
            self.weekly.archived_bytes,
            self.weekly.undo_files,
            self.weekly.undo_bytes,
            self.weekly.dup_saved_bytes
        ));
        if !self.weekly.groups.is_empty() {
            text.push_str("\n## Top 分组\n\n");
            for (group, count, bytes) in self.weekly.groups.iter().take(10) {
                text.push_str(&format!("- {group}：{count} 项 / {bytes} 字节\n"));
            }
        }
        if !self.weekly.daily.is_empty() {
            text.push_str("\n## 每日趋势\n\n");
            for (day, count, bytes) in &self.weekly.daily {
                text.push_str(&format!("- {day}：{count} 项 / {bytes} 字节\n"));
            }
        }
        text
    }

    fn begin_ingest_preview(
        &mut self,
        payload: CommandPayload,
        label: &'static str,
        result: &mut ReduceResult,
    ) {
        self.ingest_preview = None;
        self.ui.route = Route::IngestPreview;
        result.effects.push(Effect::FocusOverlay);
        result.effects.push(self.submit(payload, label));
        result.redraw = true;
    }

    fn apply_ui_action(&mut self, action: UiAction, now_ms: u64, result: &mut ReduceResult) {
        match action {
            UiAction::DragSurface(_) => {}
            UiAction::CollectDesktop | UiAction::PreviewDesktop => {
                self.begin_ingest_preview(CommandPayload::PreviewDesktop, "ingest-preview", result)
            }
            UiAction::PreviewDownloads => self.begin_ingest_preview(
                CommandPayload::PreviewDownloads,
                "ingest-preview",
                result,
            ),
            UiAction::UndoLast => {
                result
                    .effects
                    .push(self.submit(CommandPayload::UndoLast, "undo"));
            }
            UiAction::UndoAll => {
                if self.ui.undo_all_armed_until > now_ms {
                    self.ui.undo_all_armed_until = 0;
                    result
                        .effects
                        .push(self.submit(CommandPayload::UndoAll, "undo-all"));
                } else {
                    self.ui.undo_all_armed_until = now_ms.saturating_add(3000);
                    self.ui.toast = Some(Toast {
                        text: "再次点击「全部复原」以确认".into(),
                        until_ms: self.ui.undo_all_armed_until,
                    });
                }
            }
            UiAction::ToggleGroup(group) => {
                if !self.ui.shelf_expanded.remove(&group) {
                    self.ui.shelf_expanded.insert(group);
                }
            }
            UiAction::OpenPath(path) => result.effects.push(Effect::OpenPath(path)),
            UiAction::RevealPath(path) => result.effects.push(Effect::RevealPath(path)),
            UiAction::IngestPaths(paths) => {
                if !paths.is_empty() {
                    self.begin_ingest_preview(
                        CommandPayload::PreviewIngest { paths },
                        "ingest-preview",
                        result,
                    );
                }
            }
            UiAction::SaveUrl(url) => self.begin_ingest_preview(
                CommandPayload::PreviewIngest {
                    paths: vec![format!("@url|{url}")],
                },
                "ingest-preview",
                result,
            ),
            UiAction::AddTodo(text) => {
                let text = text.trim().to_string();
                if !text.is_empty() && self.todos.len() < 100 {
                    self.todos.push(TodoItem {
                        text,
                        done: false,
                        created: crate::fs_core::now_ms(),
                    });
                    self.ui.todo_scroll = self.todos.len() - 1;
                    result.effects.push(Effect::SaveTodos(self.todos.clone()));
                }
            }
            UiAction::RequestAddTodo => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::Todo;
                self.ui.text_buffer.clear();
                result.effects.push(Effect::FocusOverlay);
            }
            UiAction::ToggleTodo(index) => {
                if let Some(todo) = self.todos.get_mut(index) {
                    todo.done = !todo.done;
                    result.effects.push(Effect::SaveTodos(self.todos.clone()));
                }
            }
            UiAction::DeleteTodo(index) => {
                if index < self.todos.len() {
                    self.todos.remove(index);
                    self.ui.todo_scroll =
                        self.ui.todo_scroll.min(self.todos.len().saturating_sub(1));
                    result.effects.push(Effect::SaveTodos(self.todos.clone()));
                }
            }
            UiAction::SaveNote(text) => {
                self.note = text;
                result.effects.push(Effect::SaveNote(self.note.clone()));
            }
            UiAction::FocusNote => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::Note;
                self.ui.text_buffer = self.note.clone();
                self.note_dirty_since = None;
                result.effects.push(Effect::FocusOverlay);
            }
            UiAction::FocusTodoInput => {
                self.ui.route = Route::TextInput;
                self.ui.text_target = TextTarget::Todo;
                self.ui.text_buffer.clear();
                result.effects.push(Effect::FocusOverlay);
            }
            UiAction::OpenRadar(link) => result.effects.push(Effect::OpenPath(link)),
            UiAction::RadarToTodo(index) => {
                if let Some(item) = self.radar.items.get(index) {
                    result.effects.push(self.submit(
                        CommandPayload::RadarToTodo {
                            title: item.title.clone(),
                            link: item.link.clone(),
                        },
                        "radar-todo",
                    ));
                }
            }
            UiAction::CycleTheme => {
                let current = ThemeId::ALL
                    .iter()
                    .position(|t| *t == self.theme)
                    .unwrap_or(0);
                self.theme = ThemeId::ALL[(current + 1) % ThemeId::ALL.len()];
                result.effects.push(Effect::PersistTheme(self.theme));
            }
        }
        result.redraw = true;
    }

    fn has_pending(&self, label: &str) -> bool {
        self.workers.pending.values().any(|value| *value == label)
    }

    fn submit(&mut self, payload: CommandPayload, label: &'static str) -> Effect {
        let request_id = self.allocate_request_id();
        self.workers.pending.insert(request_id, label);
        Effect::Submit(Command {
            request_id,
            payload,
        })
    }

    fn dock_index_at(&self, x: f32, y: f32) -> Option<usize> {
        let rect = self.layout.dock;
        if x < rect.x as f32
            || y < rect.y as f32
            || x > (rect.x + rect.width as i32) as f32
            || y > (rect.y + rect.height as i32) as f32
            || self.dock_items.is_empty()
        {
            return None;
        }
        let slot = rect.width as f32 / self.dock_items.len() as f32;
        let index = ((x - rect.x as f32) / slot).floor() as usize;
        (index < self.dock_items.len()).then_some(index)
    }

    fn hit_card(&self, x: f32, y: f32) -> Option<SurfaceId> {
        self.layout
            .cards
            .iter()
            .filter(|(surface, card)| {
                ((!self.native.focus_mode && self.ui.focus_alpha >= 0.99)
                    || matches!(surface, SurfaceId::Shelf | SurfaceId::Clock))
                    && x >= card.rect.x
                    && y >= card.rect.y
                    && x <= card.rect.x + card.rect.width
                    && y <= card.rect.y + card.rect.height
            })
            .max_by_key(|(_, card)| card.z)
            .map(|(surface, _)| *surface)
    }

    fn toast(&mut self, text: impl Into<String>, now_ms: u64) {
        self.ui.toast = Some(Toast {
            text: text.into(),
            until_ms: now_ms.saturating_add(3_000),
        });
    }

    fn reduce_worker(
        &mut self,
        worker: crate::messages::WorkerEvent,
        now_ms: u64,
        result: &mut ReduceResult,
    ) {
        let label = self.workers.pending.remove(&worker.request_id);
        match worker.result {
            Err(error) => {
                self.toast(error, now_ms);
                if label == Some("ingest-preview") {
                    self.ingest_preview = None;
                    self.ui.route = Route::Desktop;
                    result.effects.push(Effect::CloseOverlay);
                }
                result.redraw = true;
            }
            Ok(WorkerResult::Snapshot(snapshot)) => {
                self.snapshot = snapshot;
                result.redraw = true;
            }
            Ok(WorkerResult::IngestPreview(preview)) => {
                if self.ui.route == Route::IngestPreview {
                    self.ingest_preview = Some(preview);
                }
                result.redraw = true;
            }
            Ok(WorkerResult::Ingested(report)) => {
                self.toast(
                    format!(
                        "已归档 {} 项，失败 {} 项",
                        report.moved.len(),
                        report.failed.len()
                    ),
                    now_ms,
                );
                result
                    .effects
                    .push(self.submit(CommandPayload::Snapshot, "snapshot"));
                result
                    .effects
                    .push(self.submit(CommandPayload::DeskItems, "desk-items"));
                result.redraw = true;
            }
            Ok(WorkerResult::Undone(report)) => {
                self.last_undo_report = Some(report.clone());
                self.toast(
                    format!(
                        "已复原 {} 项，缺失 {} 项",
                        report.restored,
                        report.missing.len()
                    ),
                    now_ms,
                );
                result
                    .effects
                    .push(self.submit(CommandPayload::Snapshot, "snapshot"));
                result
                    .effects
                    .push(self.submit(CommandPayload::DeskItems, "desk-items"));
                result.redraw = true;
            }
            Ok(WorkerResult::DeskItems(items)) => {
                self.desk_items = items;
                result.redraw = true;
            }
            Ok(WorkerResult::SuggestPlan(plan)) => {
                let count = plan.suggested.len();
                self.suggest_plan = Some(plan);
                self.toast(format!("推荐 {count} 个分组，可在规则页应用"), now_ms);
                result.redraw = true;
            }
            Ok(WorkerResult::Yaml(text)) => {
                let path = export_path("rules-export.yml");
                self.yaml_text = text.clone();
                result.effects.push(Effect::WriteTextFile { path, text });
                self.toast("规则 YAML 已导出", now_ms);
                result.redraw = true;
            }
            Ok(WorkerResult::SettingsSaved(settings)) => {
                self.settings = settings;
                result.redraw = true;
            }
            Ok(WorkerResult::WallpaperSaved(wallpaper)) => {
                self.native.wallpaper = wallpaper;
                result
                    .effects
                    .push(Effect::PersistNativeSettings(self.native.clone()));
                result.effects.push(Effect::ReloadWallpaper);
                result.redraw = true;
            }
            Ok(WorkerResult::Batches(batches)) => {
                self.selected_batches
                    .retain(|selected| batches.iter().any(|batch| &batch.batch == selected));
                self.batches = batches;
                result.redraw = true;
            }
            Ok(WorkerResult::Duplicates(duplicates)) => {
                self.selected_duplicates
                    .retain(|selected| duplicates.iter().any(|set| &set.sha == selected));
                self.duplicates = duplicates;
                result.redraw = true;
            }
            Ok(WorkerResult::DiskScanned(scan)) => {
                self.disk_scan = Some(scan);
                result.redraw = true;
            }
            Ok(WorkerResult::RadarRefreshed(count)) => {
                self.toast(format!("雷达新增 {count} 条"), now_ms);
                result
                    .effects
                    .push(self.submit(CommandPayload::LoadRadar, "load-radar"));
                result.redraw = true;
            }
            Ok(WorkerResult::RadarStore(radar)) => {
                self.radar = radar;
                result.redraw = true;
            }
            Ok(WorkerResult::ControlCenter(control_center)) => {
                self.ui.control_center.volume = control_center.volume;
                self.ui.control_center.brightness = control_center.brightness;
                self.ui.control_center.power_mode = control_center.power_mode;
                self.ui.control_center.media = control_center.media;
                result.redraw = true;
            }
            Ok(WorkerResult::AiClassified(suggestions)) => {
                self.ai_suggestions = suggestions;
                result.redraw = true;
            }
            Ok(WorkerResult::WeeklyReport(weekly)) => {
                self.weekly = weekly;
                result.redraw = true;
            }
            Ok(WorkerResult::WatchStatus(status)) => {
                self.ui.control_center.watch_enabled = status.enabled;
                result.redraw = true;
            }
            Ok(WorkerResult::NoteSaved) => {
                self.toast("便利贴已保存", now_ms);
                result.redraw = true;
            }
            Ok(WorkerResult::TodosSaved(todos)) => {
                self.todos = todos;
                self.ui.todo_scroll = self.ui.todo_scroll.min(self.todos.len().saturating_sub(1));
                self.toast("待办已保存", now_ms);
                result.redraw = true;
            }
            Ok(WorkerResult::IntegrationStatus {
                autostart,
                context_menu,
            }) => {
                self.autostart = autostart;
                self.context_menu = context_menu;
                self.toast(format!("自启={autostart}，右键菜单={context_menu}"), now_ms);
                result.redraw = true;
            }
            Ok(WorkerResult::BundleExported(path)) => {
                self.toast(format!("配置已导出到 {}", path.display()), now_ms);
                result.redraw = true;
            }
            Ok(WorkerResult::BundleImported(report)) => {
                self.toast(format!("配置已导入 {} 项", report.imported.len()), now_ms);
                result
                    .effects
                    .push(self.submit(CommandPayload::Snapshot, "snapshot"));
                result.redraw = true;
            }
            Ok(WorkerResult::Unit) => {}
        }
    }
}

fn export_path(file_name: &str) -> std::path::PathBuf {
    let base = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("NestDesk");
    base.join(file_name)
}
