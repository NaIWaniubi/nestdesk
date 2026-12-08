//! Test-only mirrors of the frozen app/render contracts.
//!
//! The real `app.rs` and `render/primitives.rs` are owned by other builders.
//! These mirrors let the UI slice run red/green tests without modifying their
//! files or depending on the host window.

pub mod messages {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct WindowPlacement {
        pub x: i32,
        pub y: i32,
        pub width: u32,
        pub height: u32,
    }
}

pub mod settings {
    #[derive(Clone, Debug)]
    pub struct GroupRule {
        pub name: String,
        pub exts: Vec<String>,
    }

    #[derive(Clone, Debug)]
    pub struct RadarCfg {
        pub enabled: bool,
        pub interval_min: u32,
        pub feeds: Vec<String>,
        pub keywords: Vec<String>,
    }

    impl Default for RadarCfg {
        fn default() -> Self {
            Self {
                enabled: false,
                interval_min: 60,
                feeds: Vec::new(),
                keywords: Vec::new(),
            }
        }
    }

    #[derive(Clone, Debug, Default)]
    pub struct AiCfg {
        pub base_url: String,
        pub api_key: String,
        pub model: String,
    }

    #[derive(Clone, Debug, Default)]
    pub struct AppSettings {
        pub groups: Vec<GroupRule>,
        pub alpha: std::collections::HashMap<String, u32>,
        pub auto_watch: bool,
        pub radar: RadarCfg,
        pub ai: AiCfg,
    }
}

pub mod overlay_ui {
    use crate::app::SettingsTab;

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
}

pub mod fs_core {
    #[derive(Clone, Debug, Default)]
    pub struct DesktopFile {
        pub name: String,
        pub size: u64,
        pub is_dir: bool,
    }

    #[derive(Clone, Debug, Default)]
    pub struct GroupStat {
        pub group: String,
        pub count: usize,
        pub bytes: u64,
        pub files: Vec<String>,
    }

    #[derive(Clone, Debug, Default)]
    pub struct Snapshot {
        pub desktop_files: usize,
        pub desktop: Vec<DesktopFile>,
        pub inbox: Vec<GroupStat>,
        pub inbox_total: usize,
        pub journal_len: usize,
        pub journal_bytes: u64,
    }

    #[derive(Clone, Debug, Default)]
    pub struct DeskItem {
        pub path: String,
        pub name: String,
        pub size: u64,
        pub is_dir: bool,
        pub group: String,
    }

    #[derive(Clone, Debug, Default)]
    pub struct WeeklyReport {
        pub archived_files: usize,
        pub archived_bytes: u64,
        pub undo_files: usize,
        pub groups: Vec<(String, usize, u64)>,
    }

    #[derive(Clone, Debug, Default)]
    pub struct SuggestPlan;

    #[derive(Clone, Debug, Default)]
    pub struct BatchInfo {
        pub batch: String,
        pub count: usize,
        pub bytes: u64,
        pub groups: Vec<(String, usize)>,
    }

    #[derive(Clone, Debug, Default)]
    pub struct UndoReport {
        pub restored: usize,
        pub renamed: usize,
        pub restored_bytes: u64,
        pub missing: Vec<String>,
        pub batches_left: usize,
    }

    #[derive(Clone, Debug, Default)]
    pub struct DupSet {
        pub sha: String,
        pub count: usize,
        pub wasted: u64,
    }
}

pub mod disk {
    #[derive(Clone, Debug, Default)]
    pub struct DriveSpace {
        pub drive: String,
        pub total: u64,
        pub free: u64,
        pub used: u64,
        pub pct: f64,
    }

    #[derive(Clone, Debug, Default)]
    pub struct DiskNode {
        pub name: String,
        pub path: String,
        pub size: u64,
        pub pct: f64,
    }

    #[derive(Clone, Debug, Default)]
    pub struct DiskScan {
        pub root: String,
        pub total: u64,
        pub total_files: u64,
        pub children: Vec<DiskNode>,
        pub truncated: bool,
    }
}

pub mod radar {
    #[derive(Clone, Debug, Default)]
    pub struct FeedItem {
        pub title: String,
        pub link: String,
        pub summary: String,
        pub source: String,
        pub ts: u64,
    }

    #[derive(Clone, Debug, Default)]
    pub struct RadarStore {
        pub items: Vec<FeedItem>,
        pub last_fetch: u64,
        pub last_error: String,
        pub fetch_count: u64,
    }
}

pub mod ai {
    #[derive(Clone, Debug, Default)]
    pub struct AiSuggestion {
        pub path: String,
        pub name: String,
        pub group: String,
        pub reason: String,
    }
}

pub mod app {
    use std::collections::{BTreeMap, HashSet};

    use crate::disk::DriveSpace;
    use crate::fs_core::{DeskItem, Snapshot, WeeklyReport};
    use crate::messages::WindowPlacement;
    use crate::radar::RadarStore;
    use crate::settings::AppSettings;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum ThemeId {
        Glass,
        GlassDark,
        Night,
        Aurora,
        Cyber,
        Sunset,
        Contrast,
        Mist,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct CardRect {
        pub x: f32,
        pub y: f32,
        pub width: f32,
        pub height: f32,
    }

    #[derive(Clone, Debug)]
    pub struct CardLayout {
        pub rect: CardRect,
        pub z: u32,
    }

    #[derive(Clone, Debug)]
    pub struct NativeLayout {
        pub schema_version: u32,
        pub desktop: WindowPlacement,
        pub dock: WindowPlacement,
        pub cards: BTreeMap<SurfaceId, CardLayout>,
        pub monitor_by_surface: BTreeMap<SurfaceId, String>,
    }

    #[derive(Clone, Debug)]
    pub struct GlassSettings {
        pub enabled: bool,
        pub max_fps: u32,
        pub blur_radius: f32,
        pub tint_alpha: u8,
        pub refraction: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DockPosition {
        BottomCenter,
        BottomLeft,
        BottomRight,
    }

    #[derive(Clone, Debug)]
    pub struct DockSettings {
        pub pinned: Vec<String>,
        pub icon_size: f32,
        pub magnify: f32,
        pub position: DockPosition,
        pub visible: bool,
    }

    #[derive(Clone, Debug)]
    pub struct SearchSettings {
        pub max_results: usize,
        pub web_search: bool,
    }

    #[derive(Clone, Debug)]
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

    #[derive(Clone, Debug)]
    pub struct NativeSettings {
        pub schema_version: u32,
        pub glass: GlassSettings,
        pub dock: DockSettings,
        pub search: SearchSettings,
        pub reduced_motion: bool,
        pub wallpaper: WallpaperSettings,
        pub accent: Option<(u8, u8, u8)>,
        pub focus_mode: bool,
        pub onboarding_done: bool,
    }

    impl Default for NativeSettings {
        fn default() -> Self {
            Self {
                schema_version: 2,
                glass: GlassSettings {
                    enabled: true,
                    max_fps: 5,
                    blur_radius: 18.0,
                    tint_alpha: 160,
                    refraction: true,
                },
                dock: DockSettings {
                    pinned: Vec::new(),
                    icon_size: 44.0,
                    magnify: 1.35,
                    position: DockPosition::BottomCenter,
                    visible: true,
                },
                search: SearchSettings {
                    max_results: 20,
                    web_search: true,
                },
                reduced_motion: false,
                wallpaper: WallpaperSettings::default(),
                accent: None,
                focus_mode: false,
                onboarding_done: true,
            }
        }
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
        pub disk: Option<DriveSpace>,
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
                cores: Vec::new(),
                net_down: 0,
                net_up: 0,
                cpu_history: Vec::new(),
                mem_history: Vec::new(),
                net_down_history: Vec::new(),
                net_up_history: Vec::new(),
            }
        }
    }

    #[derive(Clone, Debug)]
    pub struct TodoItem {
        pub text: String,
        pub done: bool,
        pub created: u64,
    }

    #[derive(Clone, Debug)]
    pub struct Toast {
        pub text: String,
        pub until_ms: u64,
    }

    #[derive(Clone, Debug)]
    pub struct UiState {
        pub shelf_expanded: HashSet<String>,
        pub toast: Option<Toast>,
        pub settings_tab: SettingsTab,
        pub focus_alpha: f32,
        pub todo_scroll: usize,
    }

    impl Default for UiState {
        fn default() -> Self {
            Self {
                shelf_expanded: HashSet::new(),
                toast: None,
                settings_tab: SettingsTab::Desktop,
                focus_alpha: 1.0,
                todo_scroll: 0,
            }
        }
    }

    #[derive(Clone, Debug, Default)]
    pub struct WorkerState;

    #[derive(Clone, Debug, Default)]
    pub struct AppMetrics;

    #[derive(Clone, Debug)]
    pub struct AppState {
        pub settings: AppSettings,
        pub native: NativeSettings,
        pub layout: NativeLayout,
        pub theme: ThemeId,
        pub snapshot: Snapshot,
        pub desk_items: Vec<DeskItem>,
        pub sysmon: SysmonState,
        pub note: String,
        pub todos: Vec<TodoItem>,
        pub radar: RadarStore,
        pub weekly: WeeklyReport,
        pub ai_suggestions: Vec<crate::ai::AiSuggestion>,
        pub suggest_plan: Option<crate::fs_core::SuggestPlan>,
        pub batches: Vec<crate::fs_core::BatchInfo>,
        pub duplicates: Vec<crate::fs_core::DupSet>,
        pub disk_scan: Option<crate::disk::DiskScan>,
        pub last_undo_report: Option<crate::fs_core::UndoReport>,
        pub desktop_pointer: Option<(f32, f32)>,
        pub overlay_pointer: Option<(f32, f32)>,
        pub selected_batches: std::collections::HashSet<String>,
        pub selected_duplicates: std::collections::HashSet<String>,
        pub yaml_text: String,
        pub weekly_markdown: String,
        pub autostart: bool,
        pub context_menu: bool,
        pub keep_newest: bool,
        pub ui: UiState,
        pub workers: WorkerState,
        pub metrics: AppMetrics,
    }

    impl AppState {
        pub fn empty() -> Self {
            Self {
                settings: AppSettings::default(),
                native: NativeSettings::default(),
                layout: NativeLayout {
                    schema_version: 2,
                    desktop: WindowPlacement {
                        x: 0,
                        y: 0,
                        width: 1280,
                        height: 800,
                    },
                    dock: WindowPlacement {
                        x: 0,
                        y: 800,
                        width: 1280,
                        height: 40,
                    },
                    cards: BTreeMap::new(),
                    monitor_by_surface: BTreeMap::new(),
                },
                theme: ThemeId::Night,
                snapshot: Snapshot::default(),
                desk_items: Vec::new(),
                sysmon: SysmonState::default(),
                note: String::new(),
                todos: Vec::new(),
                radar: RadarStore::default(),
                weekly: WeeklyReport::default(),
                ai_suggestions: Vec::new(),
                suggest_plan: None,
                batches: Vec::new(),
                duplicates: Vec::new(),
                disk_scan: None,
                last_undo_report: None,
                desktop_pointer: None,
                overlay_pointer: None,
                selected_batches: std::collections::HashSet::new(),
                selected_duplicates: std::collections::HashSet::new(),
                yaml_text: String::new(),
                weekly_markdown: String::new(),
                autostart: false,
                context_menu: false,
                keep_newest: true,
                ui: UiState::default(),
                workers: WorkerState,
                metrics: AppMetrics,
            }
        }
    }
}

pub mod render {
    use std::marker::PhantomData;

    use tiny_skia::PixmapMut;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Font {
        pub px: i32,
        pub weight: i32,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Palette {
        pub bg: (u8, u8, u8, u8),
        pub card: (u8, u8, u8, u8),
        pub text: (u8, u8, u8, u8),
        pub muted: (u8, u8, u8, u8),
        pub accent: (u8, u8, u8, u8),
        pub border: (u8, u8, u8, u8),
        pub shelf: (u8, u8, u8, u8),
        pub glow: (u8, u8, u8, u8),
        pub rim_top: (u8, u8, u8, u8),
        pub liquid: bool,
        pub noise: f32,
    }

    impl Palette {
        pub fn test_palette() -> Self {
            Self {
                bg: (0, 0, 0, 0),
                card: (20, 24, 32, 220),
                text: (240, 244, 255, 255),
                muted: (150, 160, 180, 255),
                accent: (80, 160, 255, 255),
                border: (255, 255, 255, 70),
                shelf: (255, 255, 255, 20),
                glow: (120, 200, 255, 180),
                rim_top: (255, 255, 255, 120),
                liquid: true,
                noise: 0.2,
            }
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum DrawOp {
        Text {
            text: String,
            x: f32,
            y: f32,
            font: Font,
            color: (u8, u8, u8),
        },
        RRect {
            x: f32,
            y: f32,
            w: f32,
            h: f32,
            r: f32,
            color: (u8, u8, u8, u8),
        },
        StrokeRRect {
            x: f32,
            y: f32,
            w: f32,
            h: f32,
            r: f32,
            width: f32,
            color: (u8, u8, u8, u8),
        },
        Circle {
            cx: f32,
            cy: f32,
            r: f32,
            color: (u8, u8, u8, u8),
        },
        Line {
            x1: f32,
            y1: f32,
            x2: f32,
            y2: f32,
            width: f32,
            color: (u8, u8, u8, u8),
        },
    }

    pub struct TextRenderer;

    impl Default for TextRenderer {
        fn default() -> Self {
            Self::new()
        }
    }

    impl TextRenderer {
        pub fn new() -> Self {
            Self
        }
    }

    pub struct Ui<'a, 'b> {
        pub ops: Vec<DrawOp>,
        pub pm: &'a mut PixmapMut<'b>,
        pub text: &'a mut TextRenderer,
        pub scale: f32,
        pub palette: &'a Palette,
        pub _lifetime: PhantomData<&'a ()>,
    }

    impl<'a, 'b> Ui<'a, 'b> {
        pub fn text(&mut self, s: &str, x: f32, y: f32, font: Font, color: (u8, u8, u8)) {
            if !s.is_empty() {
                self.ops.push(DrawOp::Text {
                    text: s.to_string(),
                    x,
                    y,
                    font,
                    color,
                });
            }
        }

        pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: (u8, u8, u8, u8)) {
            self.ops.push(DrawOp::RRect {
                x,
                y,
                w,
                h,
                r,
                color,
            });
        }

        pub fn stroke_rrect(
            &mut self,
            x: f32,
            y: f32,
            w: f32,
            h: f32,
            r: f32,
            width: f32,
            color: (u8, u8, u8, u8),
        ) {
            self.ops.push(DrawOp::StrokeRRect {
                x,
                y,
                w,
                h,
                r,
                width,
                color,
            });
        }

        pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: (u8, u8, u8, u8)) {
            self.ops.push(DrawOp::Circle { cx, cy, r, color });
        }

        pub fn line(
            &mut self,
            x1: f32,
            y1: f32,
            x2: f32,
            y2: f32,
            width: f32,
            color: (u8, u8, u8, u8),
        ) {
            self.ops.push(DrawOp::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                color,
            });
        }
    }

    pub mod primitives {
        pub use super::{Font, Ui};
    }

    pub mod theme {
        pub use super::Palette;

        pub fn accent_text(palette: &Palette) -> (u8, u8, u8) {
            readable_text_on((palette.accent.0, palette.accent.1, palette.accent.2))
        }

        pub fn readable_text_on(color: (u8, u8, u8)) -> (u8, u8, u8) {
            let luminance = |channel: u8| {
                let value = channel as f64 / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            let light = 0.2126 * luminance(color.0)
                + 0.7152 * luminance(color.1)
                + 0.0722 * luminance(color.2);
            if 1.05 / (light + 0.05) >= (light + 0.05) / 0.05 {
                (255, 255, 255)
            } else {
                (0, 0, 0)
            }
        }
    }
}
