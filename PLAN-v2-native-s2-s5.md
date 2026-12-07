# NestDesk v2 Native S2–S5 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use subagent-driven-development (recommended) or executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在现有 S1 事务内核上交付单进程 Win32 + tiny-skia 原生壳，包含桌面面板、Dock Lite、统一搜索、Control Center、AI/周报/查重/treemap、系统集成与 v0.9 无损回滚。

**Architecture:** 一个进程内最多三个顶层窗口：桌面 Bottom 窗口、任务栏上方但不保留空间的 Dock Bottom 窗口、可聚焦的 Search/Control Center/Settings Overlay 窗口。Win32 消息只进入 `WindowHost` 并转成 `Event`；`AppState` 是唯一 UI 状态机；所有扫描、归档、AI、雷达、磁盘、导入导出都在 `CoreService` worker 执行；tiny-skia 以预乘 BGRA 软件渲染，WGC 只负责采集真实背景且最多 5fps、仅变化时提交新 generation。

**Tech Stack:** Rust 1.98、windows 0.58、tiny-skia 0.12、serde/serde_json/sha2；不引入 tokio、reqwest、rusqlite、wry、WebView2、winreg、image 或 GUI 框架。

**Spec:** `E:\myzcode\.zcode\workspace\draft-25440958-6335-442d-aea5-4f4a4f0cfe02\nestdesk\SPEC.md`、`ARCHITECTURE-v2-native.md`、`SPIKE-native.md`；本计划细化 S2.0–S5.3。

> **Status (2026-11-28):** S2.0–S5.3 implementation, release gates and the 60-minute soak are complete, including reparse-point hardening for inbox roots/group paths/destination parents. Final evidence and the WGC default-off budget decision are recorded in `RELEASE-v1.0-native.md` and `nestdesk-native/.team/board.md`.

## Global Constraints

- 目标机：Windows 11 22631 x64；Rust 1.98.0；windows 0.58.0；本机离线缓存必须可解析全部依赖。
- 单进程；禁止 WebView2、sidecar、常驻 PowerShell 进程。临时 PowerShell 仅可复用 S1 已有的 HTTP 下载姿势，且必须硬超时。
- 不隐藏、替换、自动隐藏或重排 Windows 任务栏；禁止 `SHAppBarMessage`、`ABM_*`、`Shell_TrayWnd` 可见性操作。
- 不修改桌面图标、Explorer 视图键、桌面图标位置；禁止写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` 等桌面视图键。
- 所有用户文件移动/删除必须经 `CoreService` 并写入 `journal.jsonl`；UI、Renderer、WindowHost 不得直接调用 `fs_core::ingest/undo/archive_dups/save_url`。
- 桌面面板使用 `WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`，沉底但不抢焦点；Overlay 仅在打开时显示并获取焦点。
- WGC `max_fps <= 5`；帧内容未变不得增加 generation、不得重绘玻璃。
- 共享数据目录固定为 `%APPDATA%\NestDesk`；journal/history 格式不得升级为 SQLite。
- 目标：release exe <10MB、稳定 Private Bytes <120MB、空闲 CPU <1% 单核、进程创建到首帧 <800ms。
- 保留 v0.9 的八套皮肤、面板透明度、拖入归档、URL 下载、双击打开、右键定位、便利贴、待办、雷达、监听、查重、treemap、AI、周报、自启、右键菜单、托盘与快捷键契约。
- 本轮架构师只写计划与黑板，不修改源码。S2.0 负责创建/整理源码脚手架并跑静态检查。

## 0. 规划时环境证据与红基线

### 0.1 工具链实测

```text
$ python -V
Python 3.12.9
$ node -v
v24.22.1
$ cargo -V
cargo 1.98.0 (797e8a9bc 2026-08-05)
$ rustc -V
rustc 1.98.0 (88d9e12ae 2026-08-18)
$ dotnet --version
10.0.400-preview.0.26322.102
```

### 0.2 依赖缓存实测

```text
$ cargo metadata --offline --format-version 1 --manifest-path nestdesk-native/Cargo.toml
packages: 55
nestdesk-native 2.0.0-s0
serde 1.0.229
serde_json 1.0.154
sha2 0.10.9
tiny-skia 0.12.0
windows 0.58.0
windows-core 0.58.0
```

结论：本机缓存已具备 S2–S5 所需 Rust 依赖；WGC 通过 windows 0.58 现有 feature 启用，不需要新增 crate。

### 0.3 当前并行 builder 状态

规划时工作区已出现 `nestdesk-native/src/native_window.rs`，且 `main.rs` 已接入 `--ui`。该文件使用 tiny-skia 0.11 风格 API，但 crate 固定 0.12，因此当前基线为红：

```text
$ cargo test --offline --manifest-path nestdesk-native/Cargo.toml
error[E0433]: cannot find `PaintStyle` in `tiny_skia`
error[E0308]: `IntSize::from_wh` returns `Option<IntSize>`
error[E0061]: `CreateFontW` takes 15 arguments but 14 were supplied
error[E0599]: no method named `fill_circle` / `draw_circle` / `set_shader`
error[E0499]: cannot borrow `px[_]` as mutable more than once
error: could not compile `nestdesk-native`
```

`RULING: native_window.rs 是实验文件，不是冻结接口；S2.0 用 window_host.rs + render/ 替换，禁止其他 builder 同时编辑这三个文件。`

`RULING: --compat 文档声称只读，但当前 compat_check() 调用 init_settings() 会写 settings.json；S2.0 起 --compat 和 --compat-readonly 都必须真只读。`

`RULING: 用户文件事务指归档、下载、查重移动、撤销；settings/config/layout/note/todo 的配置写入不走 journal，但必须原子写并保留 .bak。`

## 1. 模块与文件划分

```text
nestdesk-native/
├── Cargo.toml
├── build.rs                         # 仅 S2.0 需要时生成 Per-Monitor V2 manifest；优先运行时 API，可省略
├── src/
│   ├── main.rs                      # CLI、composition root、CoreService/WindowHost 装配
│   ├── messages.rs                  # Event/Command/Effect/WorkerResult，所有跨模块消息唯一定义处
│   ├── app.rs                       # AppState、reducer、UiState、NativeSettings、NativeLayout
│   ├── store.rs                     # settings/config/note/todo/radar/layout/native 文件读写与迁移
│   ├── core_service.rs              # worker 线程、Command 执行、WorkerEvent 回传
│   ├── window_host.rs               # 3 个 HWND、消息泵、拖放、热键、托盘回调、present
│   ├── fs_core.rs                   # S1 事务内核；S2.0 增补 journal 失败回滚与测试
│   ├── settings.rs                  # v0.9 settings 兼容；S2.0 拆纯 load/save，移除 UI 路径全局单例
│   ├── disk.rs                      # S1 只读 treemap 扫描
│   ├── radar.rs                     # S1 RSS/Atom/JSON 抓取与 radar.json
│   ├── ai.rs                        # S1 OpenAI 兼容分类
│   ├── layer.rs                     # Win32 桌面层、CPU/内存/网络/电池/磁盘原语
│   ├── render/
│   │   ├── mod.rs                   # Renderer、RenderInput、RenderOutput、RenderStats
│   │   ├── theme.rs                 # ThemeId、Palette、八套皮肤
│   │   ├── primitives.rs            # BGRA Ui、rrect、text cache、shadow、blur、image
│   │   └── glass.rs                 # tint/rim/bevel/refraction/noise/pointer highlight
│   ├── capture/
│   │   └── backdrop.rs             # WGC 真背景采集、5fps 节流、变化检测、wallpaper fallback
│   ├── ui/
│   │   ├── mod.rs                   # UiAction、卡片绘制分派
│   │   ├── layout.rs                # 卡片布局、legacy layout 迁移、hit-test、DPI/monitor clamp
│   │   ├── shelf.rs                 # 收纳框、分组、文件列表、拖入热点
│   │   ├── widgets.rs               # clock/sysmon/note/todo/radar 卡片
│   │   └── settings.rs              # 九标签控制台
│   └── shell/
│       ├── mod.rs                   # ShellError、窗口枚举分派
│       ├── app_catalog.rs           # 应用目录、图标、AUMID、running windows
│       ├── dock.rs                  # Dock Lite 模型、cosine 放大、running dots
│       ├── search.rs                # app/file/Nest/todo/radar 统一搜索
│       ├── control_center.rs        # 音量/亮度/电源/媒体/监听/雷达
│       ├── system_controls.rs       # Core Audio、WMI/IOCTL、power overlay、media transport
│       └── tray.rs                  # Shell_NotifyIcon、菜单、热键冲突处理
├── tests/
│   ├── messages_contract.rs
│   ├── data_compat.rs
│   ├── journal_safety.rs
│   ├── ui_reducer.rs
│   └── perf_budget.rs
└── tools/
    ├── measure-native.ps1
    ├── assert-taskbar-visible.ps1
    ├── check-forbidden-apis.ps1
    └── check-licenses.ps1
```

现有 `native_window.rs` 在 S2.0 删除并由 `window_host.rs` 取代；不得长期保留两套窗口 API。

## 2. Cargo 依赖（最小化）

```toml
[package]
name = "nestdesk-native"
version = "2.0.0"
edition = "2021"
license = "MIT"

[profile.release]
codegen-units = 1
lto = true
opt-level = 3
panic = "abort"
strip = true

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sha2 = "0.10"
tiny-skia = { version = "0.12", default-features = false, features = ["std", "simd"] }

[target.'cfg(windows)'.dependencies]
windows = { version = "0.58", features = [
  "Foundation",
  "Foundation_Collections",
  "Graphics_Capture",
  "Graphics_DirectX",
  "Graphics_DirectX_Direct3D11",
  "Media_Audio",
  "Media_Audio_Endpoints",
  "Media_Control",
  "Storage_Streams",
  "Win32_Foundation",
  "Win32_Graphics_Direct3D",
  "Win32_Graphics_Direct3D11",
  "Win32_Graphics_Dwm",
  "Win32_Graphics_Dxgi",
  "Win32_Graphics_Dxgi_Common",
  "Win32_Graphics_Gdi",
  "Win32_Graphics_Imaging",
  "Win32_Storage_EnhancedStorage",
  "Win32_Storage_FileSystem",
  "Win32_Storage_Packaging_Appx",
  "Win32_System_Com",
  "Win32_System_DataExchange",
  "Win32_System_IO",
  "Win32_System_LibraryLoader",
  "Win32_System_Ole",
  "Win32_System_Power",
  "Win32_System_Registry",
  "Win32_System_SystemInformation",
  "Win32_System_Threading",
  "Win32_System_WinRT",
  "Win32_System_WinRT_Direct3D11",
  "Win32_System_WinRT_Graphics_Capture",
  "Win32_System_Wmi",
  "Win32_UI_Accessibility",
  "Win32_UI_HiDpi",
  "Win32_UI_Input_KeyboardAndMouse",
  "Win32_UI_Shell",
  "Win32_UI_Shell_Common",
  "Win32_UI_Shell_PropertiesSystem",
  "Win32_UI_WindowsAndMessaging"
] }
```

选择理由：

- `tiny-skia` 关闭默认 `png-format`：所有 PNG/JPEG 解码走 Windows WIC，避免传递依赖 `png/flate2/miniz_oxide`。
- 不引入 `winreg`：S1 已用裸 FFI 完成注册表读写，新增 feature 足够。
- 不引入 `reqwest/ureq`：复用 S1 的 PowerShell stdin 下载与 120s 硬超时。
- 不引入 `tokio`：一个 worker 线程 + `std::sync::mpsc` 足够，WGC 回调只投递 dirty 通知。
- 不引入 `image`：WIC 已覆盖应用图标、壁纸、媒体封面。
- 不引入 `embed-manifest`：运行时 `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`；若 S2.0 真机发现 DPI 消息不完整，再在 S2.0 内加 `embed-manifest = "1.4"`，不得提前增加。

## 3. 接口冻结

以下签名是 builder 之间的契约。参数名、字段顺序、枚举变体不得静默修改；需要变更时先更新本计划与 `.team/board.md` 的 `## ARCH`。

### 3.1 `messages.rs`

```rust
pub type RequestId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowTarget { Desktop, Dock, Overlay }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton { Left, Right, Middle }

#[derive(Clone, Debug)]
pub enum WindowEvent {
    Ready,
    Resized { target: WindowTarget, width: u32, height: u32 },
    Moved { target: WindowTarget, placement: WindowPlacement },
    PointerMove { target: WindowTarget, x: f32, y: f32 },
    PointerDown { target: WindowTarget, x: f32, y: f32, button: MouseButton },
    PointerUp { target: WindowTarget, x: f32, y: f32, button: MouseButton },
    Wheel { target: WindowTarget, delta: i32 },
    Char { target: WindowTarget, ch: char },
    Key { target: WindowTarget, vk: u32 },
    FocusChanged { target: WindowTarget, focused: bool },
    DropFiles { target: WindowTarget, paths: Vec<String> },
    DropUriList { target: WindowTarget, uris: Vec<String> },
    DisplayChanged,
    WallpaperChanged,
    CloseRequested { target: WindowTarget },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey { CollectDesktop, ToggleSurfaces, UndoLast, OpenSearch }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand { CollectDesktop, UndoLast, TogglePause, OpenSettings, Quit }

#[derive(Clone, Copy, Debug)]
pub struct BackdropNotice {
    pub generation: u64,
    pub layout_changed: bool,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub struct WatchStatus {
    pub enabled: bool,
    pub last_tick_ms: u64,
    pub last_moved: usize,
}

#[derive(Clone, Debug)]
pub struct ImportReport {
    pub imported: Vec<String>,
    pub skipped: Vec<String>,
    pub backup_dir: std::path::PathBuf,
}

#[derive(Clone, Debug)]
pub enum CommandPayload {
    Snapshot,
    Ingest { paths: Vec<String> },
    CollectDesktop,
    UndoLast,
    UndoAll,
    UndoBatches { batches: Vec<String> },
    DeskItems,
    SuggestPlan { threshold: usize },
    ExportYaml,
    ImportYaml { text: String },
    SaveSettings { settings: crate::settings::AppSettings },
    ListBatches,
    FindDuplicates,
    ArchiveDuplicates { shas: Vec<String>, keep_newest: bool },
    ScanDisk { root: std::path::PathBuf, max_nodes: u64, max_ms: u64 },
    FetchRadar,
    ClearRadar,
    RadarToTodo { title: String, link: String },
    ClassifyAi { files: Vec<(String, String)> },
    ApplyAi { suggestions: Vec<crate::ai::AiSuggestion> },
    WeeklyReport,
    WatchTick,
    SaveNote { text: String },
    SaveTodos { todos: Vec<crate::app::TodoItem> },
    SetAutostart { enabled: bool },
    SetContextMenu { enabled: bool },
    ExportBundle { destination: std::path::PathBuf },
    ImportBundle { source: std::path::PathBuf },
    Shutdown,
}

#[derive(Clone, Debug)]
pub struct Command {
    pub request_id: RequestId,
    pub payload: CommandPayload,
}

#[derive(Clone, Debug)]
pub enum WorkerResult {
    Snapshot(crate::fs_core::Snapshot),
    Ingested(crate::fs_core::IngestResult),
    Undone(crate::fs_core::UndoReport),
    DeskItems(Vec<crate::fs_core::DeskItem>),
    SuggestPlan(crate::fs_core::SuggestPlan),
    Yaml(String),
    SettingsSaved(crate::settings::AppSettings),
    Batches(Vec<crate::fs_core::BatchInfo>),
    Duplicates(Vec<crate::fs_core::DupSet>),
    DiskScanned(crate::disk::DiskScan),
    RadarRefreshed(usize),
    RadarStore(crate::radar::RadarStore),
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

#[derive(Clone, Debug)]
pub struct WorkerEvent {
    pub request_id: RequestId,
    pub result: Result<WorkerResult, String>,
}

#[derive(Clone, Debug)]
pub enum Effect {
    Submit(Command),
    PersistSettings(crate::settings::AppSettings),
    PersistNativeSettings(crate::app::NativeSettings),
    PersistNativeLayout(crate::app::NativeLayout),
    SaveNote(String),
    SaveTodos(Vec<crate::app::TodoItem>),
    OpenPath(String),
    RevealPath(String),
    FocusOverlay,
    CloseOverlay,
    LaunchLegacy,
    Quit,
}

#[derive(Clone, Debug, Default)]
pub struct ReduceResult {
    pub effects: Vec<Effect>,
    pub redraw: bool,
}
```

### 3.2 `app.rs`

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThemeId { Glass, GlassDark, Night, Aurora, Cyber, Sunset, Contrast, Mist }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SurfaceId { Shelf, Clock, Sysmon, Note, Todo, Radar }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    pub cards: std::collections::BTreeMap<SurfaceId, CardLayout>,
    pub monitor_by_surface: std::collections::BTreeMap<SurfaceId, String>,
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
pub enum DockPosition { BottomCenter, BottomLeft, BottomRight }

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
pub struct NativeSettings {
    pub schema_version: u32,
    pub glass: GlassSettings,
    pub dock: DockSettings,
    pub search: SearchSettings,
    pub reduced_motion: bool,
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

#[derive(Clone, Debug)]
pub struct TodoItem {
    pub text: String,
    pub done: bool,
    pub created: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route { Desktop, Search, ControlCenter, Settings }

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

#[derive(Clone, Debug)]
pub enum SearchResultKind { App, File, NestFile, Todo, Radar }

#[derive(Clone, Debug)]
pub enum SearchTarget {
    Launch(String),
    OpenPath(String),
    RevealPath(String),
    ShowTodo(usize),
    OpenRadar(String),
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub title: String,
    pub subtitle: String,
    pub kind: SearchResultKind,
    pub target: SearchTarget,
}

#[derive(Clone, Debug)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Clone, Debug)]
pub struct ControlCenterState {
    pub volume: Option<f32>,
    pub brightness: Option<u8>,
    pub power_mode: usize,
    pub media: Option<MediaState>,
    pub watch_enabled: bool,
    pub radar_enabled: bool,
    pub busy: bool,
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
}

#[derive(Clone, Debug)]
pub struct UiState {
    pub route: Route,
    pub search_query: String,
    pub search_results: Vec<SearchResult>,
    pub selected_search: usize,
    pub settings_tab: SettingsTab,
    pub control_center: ControlCenterState,
    pub toast: Option<Toast>,
    pub drag: Option<DragState>,
    pub paused: bool,
    pub shelf_expanded: std::collections::HashSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct WorkerState {
    pub next_request_id: RequestId,
    pub pending: std::collections::HashMap<RequestId, &'static str>,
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

#[derive(Clone, Debug)]
pub struct AppState {
    pub settings: crate::settings::AppSettings,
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
    pub ui: UiState,
    pub workers: WorkerState,
    pub metrics: AppMetrics,
}

impl AppState {
    pub fn load(store: &crate::store::Store, core_cfg: crate::fs_core::Config) -> Result<Self, String>;
    pub fn reduce(&mut self, event: Event, now_ms: u64) -> ReduceResult;
    pub fn tick(&mut self, now_ms: u64) -> ReduceResult;
    pub fn allocate_request_id(&mut self) -> RequestId;
    pub fn is_animating(&self) -> bool;
}
```

约束：

- `AppState` 是 UI 唯一状态源；Renderer 只读，不得反向修改状态。
- `reduce` 只返回 `Effect`，不得直接移动文件、写注册表或启动进程。
- `NativeSettings.glass.max_fps` 加载和保存时都 `clamp(1, 5)`；`schema_version != 2` 时拒绝覆盖并保留备份。
- `NativeLayout` 使用物理像素窗口坐标 + DIP 卡片坐标；卡片坐标相对桌面 client 区。

### 3.3 `window_host.rs`

```rust
pub struct WindowHostConfig {
    pub desktop: WindowPlacement,
    pub dock: WindowPlacement,
    pub overlay: WindowPlacement,
    pub desktop_alpha: u8,
    pub dock_alpha: u8,
}

pub struct PresentedFrame<'a> {
    pub pixels: &'a [u8], // premultiplied BGRA
    pub width: u32,
    pub height: u32,
    pub damage: DamageRect,
    pub x: i32,
    pub y: i32,
    pub alpha: u8,
}

pub struct WindowHost {
    desktop: windows::Win32::Foundation::HWND,
    dock: windows::Win32::Foundation::HWND,
    overlay: windows::Win32::Foundation::HWND,
    event_tx: std::sync::mpsc::Sender<Event>,
    animating: bool,
}

impl WindowHost {
    pub fn new(config: WindowHostConfig, event_tx: std::sync::mpsc::Sender<Event>) -> Result<Self, String>;
    pub fn run<F>(mut self, mut on_event: F) -> Result<(), String>
    where
        F: FnMut(&mut WindowHost, Event) -> bool;
    pub fn present(&mut self, target: WindowTarget, frame: PresentedFrame<'_>) -> Result<(), String>;
    pub fn set_visible(&mut self, target: WindowTarget, visible: bool) -> Result<(), String>;
    pub fn set_placement(&mut self, target: WindowTarget, placement: WindowPlacement) -> Result<(), String>;
    pub fn placement(&self, target: WindowTarget) -> WindowPlacement;
    pub fn focus_overlay(&mut self) -> Result<(), String>;
    pub fn close_overlay(&mut self) -> Result<(), String>;
    pub fn set_animating(&mut self, on: bool);
    pub fn request_close(&self) -> Result<(), String>;
}
```

窗口样式冻结：

- Desktop/Dock：`WS_POPUP | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`，`SW_SHOWNOACTIVATE`，`HWND_BOTTOM`。
- Overlay：`WS_POPUP | WS_EX_LAYERED | WS_EX_TOOLWINDOW`，隐藏时不占 Z 序；打开时 `HWND_TOPMOST` 并 `SetForegroundWindow`。
- 禁止 `WS_EX_TOPMOST` 用于 Desktop/Dock；禁止 AppBar callback、任务栏 reserve、任务栏可见性 API。
- 空像素区域必须 `WM_NCHITTEST = HTTRANSPARENT`，避免桌面大窗口挡住桌面图标。
- 所有窗口创建后只定型一次扩展样式；后续透明度通过 `UpdateLayeredWindow` 的 `SourceConstantAlpha` 或逐卡 alpha 完成。

### 3.4 `render/mod.rs`

```rust
pub struct Renderer {
    pixmap: tiny_skia::Pixmap,
    scale: f32,
    last_damage: Option<DamageRect>,
    stats: RenderStats,
}

pub struct RenderInput<'a> {
    pub state: &'a AppState,
    pub target: WindowTarget,
    pub backdrop: Option<&'a crate::capture::backdrop::BackdropFrame>,
    pub pointer: Option<(f32, f32)>,
    pub now_ms: u64,
}

pub struct RenderOutput {
    pub damage: DamageRect,
    pub full: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RenderStats {
    pub frames: u64,
    pub full_frames: u64,
    pub partial_frames: u64,
    pub last_cpu_ms: f32,
    pub damage_pixels: u64,
}

impl Renderer {
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Self, String>;
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<(), String>;
    pub fn render(&mut self, input: RenderInput<'_>) -> Result<RenderOutput, String>;
    pub fn pixels(&self) -> &[u8];
    pub fn invalidate_all(&mut self);
    pub fn stats(&self) -> RenderStats;
}
```

渲染冻结：

- 端到端 premultiplied BGRA，与 WGC、WIC、Shell icon、DIB 一致；禁止每帧 RGBA/BGRA 双交换。
- 首帧、resize、DPI、主题、布局、backdrop generation 变化为 full damage；指针高光、动画、内容变化为局部 damage。
- 文本、图标、shadow、glass backing 必须缓存；缓存上限：文本 3000 条/测量、400 条/位图、图标 300 个，超限整组清空。
- `Renderer::render` 不得调用文件系统、网络、注册表或 journal。

### 3.5 `capture/backdrop.rs`

```rust
pub struct BackdropFrame {
    pub screen_rect: ScreenRect,
    pub pixels: std::sync::Arc<tiny_skia::Pixmap>,
    pub generation: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CaptureStats {
    pub frame_arrivals: u64,
    pub polls: u64,
    pub presents: u64,
    pub unchanged_skipped: u64,
    pub max_fps: f32,
    pub fallback_used: bool,
}

pub struct BackdropCapture {
    region: ScreenRect,
    max_fps: u32,
    generation: u64,
    last_present_ms: u64,
    dirty: bool,
    stats: CaptureStats,
}

impl BackdropCapture {
    pub fn new(notify_hwnd: windows::Win32::Foundation::HWND, region: ScreenRect, max_fps: u32) -> Result<Self, String>;
    pub fn set_region(&mut self, region: ScreenRect) -> bool;
    pub fn invalidate(&mut self);
    pub fn poll(&mut self, now_ms: u64) -> Option<BackdropFrame>;
    pub fn stats(&self) -> CaptureStats;
    pub fn shutdown(&mut self);
}
```

WGC 冻结：

- `max_fps` 只接受 1..=5；内部最迟 200ms 才允许一次新 generation。
- `FrameArrived` 回调只设置 `dirty=true` 并投递 `BackdropNotice`，不在回调线程读回像素。
- `poll` 读取最新纹理后做像素比较；相同则不增加 generation、不返回帧、`unchanged_skipped += 1`。
- 捕获枚举排除当前 PID、`Progman/WorkerW/Shell_TrayWnd/Shell_SecondaryTrayWnd`、透明点击穿透窗口和 cloaked 窗口。
- WGC 不支持、Windows 10 无 borderless capture、D3D 创建失败、device removed 均返回可降级状态；Renderer 使用 `gfx::wallpaper` + blur 作为 fallback。
- 单设备复用 D3D11；若 `SetMultithreadProtected` 不可用则禁用 WGC，绝不跨线程共享未保护上下文。

### 3.6 `core_service.rs`

```rust
pub struct CoreService {
    command_tx: std::sync::mpsc::Sender<Command>,
}

impl CoreService {
    pub fn start(
        config: crate::fs_core::Config,
        settings: crate::settings::AppSettings,
        event_tx: std::sync::mpsc::Sender<Event>,
    ) -> Result<Self, String>;
    pub fn submit(&self, command: Command) -> Result<(), String>;
}
```

- worker 内串行执行所有 `CommandPayload`；扫描/AI/雷达不得占用 UI 线程。
- 每个命令必须回传同 `request_id` 的 `WorkerEvent`；失败转为 `Err(String)`，不得 panic worker。
- `Shutdown` 退出前等待当前命令完成；UI 退出时先停 worker，再销毁窗口。

### 3.7 `store.rs`

```rust
pub struct Store {
    pub data_dir: std::path::PathBuf,
}

impl Store {
    pub fn new(data_dir: std::path::PathBuf) -> Self;
    pub fn load_settings(&self) -> crate::settings::AppSettings;
    pub fn save_settings(&self, settings: &crate::settings::AppSettings) -> Result<(), String>;
    pub fn load_native_settings(&self) -> crate::app::NativeSettings;
    pub fn save_native_settings(&self, settings: &crate::app::NativeSettings) -> Result<(), String>;
    pub fn load_native_layout(&self) -> crate::app::NativeLayout;
    pub fn save_native_layout(&self, layout: &crate::app::NativeLayout) -> Result<(), String>;
    pub fn load_legacy_layout(&self) -> std::collections::HashMap<String, WindowPlacement>;
    pub fn load_note(&self) -> String;
    pub fn save_note(&self, text: &str) -> Result<(), String>;
    pub fn load_todos(&self) -> Vec<crate::app::TodoItem>;
    pub fn save_todos(&self, todos: &[crate::app::TodoItem]) -> Result<(), String>;
    pub fn load_config_json(&self) -> serde_json::Value;
    pub fn update_config_json(&self, key: &str, value: serde_json::Value) -> Result<(), String>;
    pub fn export_bundle(&self, destination: &std::path::Path) -> Result<(), String>;
    pub fn import_bundle(&self, source: &std::path::Path) -> Result<crate::messages::ImportReport, String>;
}
```

原子写顺序：写 `.tmp` → `FlushFileBuffers` → 旧文件复制为 `.bak` → `ReplaceFileW`/rename 替换 → 失败回滚。禁止直接截断主文件。

### 3.8 功能模块公开接口

| 模块 | 冻结的公开接口 |
|---|---|
| `render/theme.rs` | `pub fn palette(theme: ThemeId) -> Palette;`、`pub const THEMES: [ThemeId; 8];` |
| `render/primitives.rs` | `pub struct Ui<'a>`；`pub fn rrect(x:f32,y:f32,w:f32,h:f32,r:f32)->Option<Path>;`、`pub fn measure(text:&str,font:Font)->(i32,i32);`、`pub fn text_ex(text:&str,font:Font,rgb:(u8,u8,u8))->Option<Pixmap>;`、`pub fn blur(pm:&mut Pixmap,radius:f32);`、`pub fn image_bytes(bytes:&[u8],max_px:u32)->Option<Pixmap>;` |
| `render/glass.rs` | `pub fn glass_layer(src:&Pixmap,rect:CardRect,radius:f32,settings:&GlassSettings,palette:&Palette,pointer:Option<(f32,f32)>)->Pixmap;` |
| `ui/layout.rs` | `pub fn migrate_legacy_layout(legacy:&HashMap<String,WindowPlacement>,native:&NativeSettings)->NativeLayout;`、`pub fn hit_test(layout:&NativeLayout,point:(f32,f32))->Option<SurfaceId>;`、`pub fn clamp_to_monitors(layout:&mut NativeLayout);` |
| `ui/shelf.rs` | `pub fn draw_shelf(ui:&mut Ui,rect:CardRect,state:&AppState,palette:&Palette);`、`pub fn action_at(state:&AppState,rect:CardRect,point:(f32,f32))->Option<ShelfAction>;` |
| `ui/widgets.rs` | `pub fn draw_widget(ui:&mut Ui,surface:SurfaceId,rect:CardRect,state:&AppState,palette:&Palette);`、`pub fn widget_dirty_key(surface:SurfaceId,state:&AppState,now_ms:u64)->String;` |
| `shell/app_catalog.rs` | `pub struct AppEntry { pub name:String, pub spec:String, pub icon:Option<std::rc::Rc<Pixmap>> }`；`pub fn refresh() -> Result<Vec<AppEntry>,String>;`、`pub fn app_windows() -> Vec<AppWindow>;` |
| `shell/dock.rs` | `pub struct DockItem { pub key:String,pub name:String,pub launch:String,pub icon:Option<std::rc::Rc<Pixmap>>,pub running:bool }`；`pub struct DockModel { pub items:Vec<DockItem>,pub hovered:Option<usize>,pub scales:Vec<f32> }`；`pub fn update(model:&mut DockModel,windows:&[AppWindow],now_ms:u64);`、`pub fn hit_test(model:&DockModel,rect:CardRect,point:(f32,f32))->Option<usize>;` |
| `shell/search.rs` | `pub struct SearchSources<'a> { pub apps:&'a [AppEntry],pub files:&'a [crate::fs_core::DeskItem],pub nest:&'a [crate::fs_core::GroupStat],pub todos:&'a [TodoItem],pub radar:&'a [crate::radar::FeedItem] }`；`pub fn search(query:&str,sources:SearchSources<'_>,limit:usize)->Vec<SearchResult>;` |
| `shell/system_controls.rs` | `pub fn volume()->Option<f32>;`、`pub fn set_volume(value:f32);`、`pub fn brightness()->Option<u8>;`、`pub fn set_brightness(value:u8);`、`pub fn power_mode()->usize;`、`pub fn set_power_mode(mode:usize);`、`pub fn media_state()->Option<MediaState>;`、`pub fn media_command(command:MediaCommand);` |
| `shell/tray.rs` | `pub struct Tray;`、`pub fn create(event_tx:Sender<Event>)->Result<Tray,String>;`、`pub fn set_paused(&self,paused:bool);` |

## 4. 纵切切片 S2.0–S5.3

每个切片都必须独立构建、独立运行、产出可观测结果。禁止先完成所有后端再做 UI。

### S2.0 — 可构建原生宿主 + 只读 Shelf 纵切

**交付可观测结果：** `--ui` 打开一个不抢焦点、不碰任务栏的原生窗口，tiny-skia 绘制真实 `shelf_snapshot` 分组；`--compat` 真只读；`--smoke-exit-after-ms` 自动退出并写 metrics；当前 27 个编译错误清零。

**Files:**
- Create: `src/window_host.rs`、`src/render/mod.rs`、`src/render/theme.rs`、`src/render/primitives.rs`、`src/ui/layout.rs`、`src/ui/shelf.rs`、`src/messages.rs`、`src/app.rs`、`src/store.rs`、`src/core_service.rs`
- Modify: `src/main.rs`、`Cargo.toml`、`src/settings.rs`、`src/fs_core.rs`
- Delete: `src/native_window.rs`
- Test: `tests/journal_safety.rs`、`tests/messages_contract.rs`、`tools/check-forbidden-apis.ps1`、`tools/assert-taskbar-visible.ps1`

- [ ] **Step 1: 建立最小模块并静态检查**

创建上述文件，先写冻结类型与 `unimplemented!` 以外的空实现；`main.rs` 仅保留 `--selftest/--compat/--ui` 分派。

```bash
cd /e/myzcode/.zcode/workspace/draft-25440958-6335-442d-aea5-4f4a4f0cfe02/nestdesk/nestdesk-native
cargo check --offline --all-targets
```

Expected: 0 errors。

- [ ] **Step 2: 修复 tiny-skia 0.12 API**

使用 `Paint.style = tiny_skia::PaintStyle::Stroke` 的替代写法：tiny-skia 0.12 通过 `Stroke` + `stroke_path`；`Rect::from_xywh`、`IntSize::from_wh` 返回 `Option`；圆用 `PathBuilder::from_circle` 后 `fill_path`；渐变用 `LinearGradient/RadialGradient` 构造 `Shader`；`CreateFontW` 必须传 `family` 参数；`swap_rb` 使用 `px.swap(0, 2)`。

- [ ] **Step 3: 实现单桌面窗口与首帧**

`WindowHost::new` 创建 Desktop HWND；`Renderer::new/render` 输出 BGRA；`WindowHost::present` 调 `UpdateLayeredWindow`；`--ui --smoke-exit-after-ms 1500 --metrics target/s2-0-metrics.json` 自动退出。

- [ ] **Step 4: Shelf 读取真实 snapshot**

`AppState::load` 从 `Store` 读 settings/native/layout/note/todo/radar，`CoreService` 启动后提交 `Snapshot`；`WorkerResult::Snapshot` 回填并触发局部重绘。

- [ ] **Step 5: 修复只读 compat**

`settings::load_settings_read_only(path)` 不创建目录、不写 `.bak`、不保存默认值；`--compat` 与 `--compat-readonly` 共用。

- [ ] **Step 6: journal 安全底线**

`fs_core::ingest/archive_dups` 在移动前打开 journal；每个 move 成功立即写+flush Entry；append 失败按逆序回滚本次移动。`save_url` journal 失败删除刚下载的落点。任何失败不得返回“已归档但不可撤销”的成功项。

- [ ] **Step 7: 验证**

```bash
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo run --offline --release -- --compat-readonly
cargo run --offline --release -- --ui --smoke-exit-after-ms 1500 --metrics target/s2-0-metrics.json --screenshot target/s2-0.png
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/check-forbidden-apis.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/assert-taskbar-visible.ps1
```

**验收断言：**
- `cargo test/clippy` 全绿；`--compat-readonly` 前后 settings.json mtime/hash 不变。
- metrics 中 `window_count == 1`、`first_frame_ms < 800`、`taskbar_mutated == false`。
- 源码扫描零 `SHAppBarMessage/ABM_/Shell_TrayWnd` 写入或隐藏调用。
- Shelf 显示真实分组，不是硬编码 mock。

### S2.1 — 桌面组件与八套皮肤纵切

**交付可观测结果：** 同一桌面窗口内显示 shelf/clock/sysmon/note/todo/radar 六张卡；时钟每秒、系统监视每 2 秒、其他卡每 5 秒采样；值不变不重绘；八套皮肤与 v0.9 alpha 生效。

**Files:** Create `src/render/glass.rs`、`src/ui/widgets.rs`；Modify `render/*`、`app.rs`、`store.rs`；Test `tests/ui_reducer.rs`。

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn widget_dirty_key_changes_only_when_visible_value_changes() {
    let mut state = test_state();
    let first = widget_dirty_key(SurfaceId::Clock, &state, 1_000);
    assert_eq!(first, widget_dirty_key(SurfaceId::Clock, &state, 1_001));
    state.sysmon.cpu = 0.5;
    assert_ne!(first, widget_dirty_key(SurfaceId::Clock, &state, 1_002));
}
```

- [ ] **Step 2: 实现 ThemeId/Palette 与卡片布局**

八套皮肤颜色逐项对齐 `styles.css`；`settings.alpha` 按卡片合成，不用整窗 LWA_ALPHA。

- [ ] **Step 3: 实现 widget dirty key 与采样节流**

clock 1s、sysmon 2s、radar 60s、其余 5s；历史队列最多 60 点。

- [ ] **Step 4: 实现六卡绘制与 hit-test**

空区域 HTTRANSPARENT；卡片标题栏可拖拽，内容区不拖拽。

- [ ] **Step 5: 验证**

```bash
cargo test --offline widget_dirty
cargo run --offline --release -- --ui --smoke-exit-after-ms 3000 --screenshot target/s2-1-clock.png
cargo run --offline --release -- --ui --theme cyber --smoke-exit-after-ms 3000 --screenshot target/s2-1-cyber.png
```

**验收断言：** 截图六卡齐全；clock 秒数变化只产生局部 damage；sysmon 空闲时 `render_frames` 不持续增长；八套皮肤可切换且几何不变。

### S2.2 — 桌面交互、持久化与 journal 操作纵切

**交付可观测结果：** 卡片可拖动并保存到 `native-layout.json`；便利贴 500ms 防抖保存；待办增删改可持久化；文件/URI 拖入 Shelf 经 worker 归档并写 journal；双击打开、右键定位；全部复原二次点击 no-op。

**Files:** Modify `app.rs`、`window_host.rs`、`ui/layout.rs`、`ui/shelf.rs`、`ui/widgets.rs`、`core_service.rs`；Test `tests/ui_reducer.rs`、`tests/journal_safety.rs`。

- [ ] **Step 1: 合成事件测试**

构造 `PointerDown/Move/Up`、`DropFiles`、`DropUriList`、`Char`，断言只产生 `Effect::Submit/PersistNativeLayout/SaveNote/SaveTodos`。

- [ ] **Step 2: 实现拖拽与布局落盘**

拖动超过 4px 阈值才移动；停止 500ms 后原子写 `native-layout.json`；屏外/最小化 `-32000` 坐标必须钳制。

- [ ] **Step 3: 实现 note/todo**

note 500ms 防抖；todo 最多 100 条，新增插头，字段与 v0.9 完全一致。

- [ ] **Step 4: 实现拖入与文件操作**

`IDropTarget` 同时支持 `CF_HDROP` 与 `text/uri-list`；UI 只发 `CommandPayload::Ingest/SaveUrl`；结果显示 toast 并刷新 snapshot。

- [ ] **Step 5: 验证**

```bash
cargo test --offline ui_reducer
cargo test --offline journal_safety
cargo run --offline --release -- --ui --selftest-ui --metrics target/s2-2-metrics.json
```

真机清单：拖一张桌面文件进 Shelf → journal +1；复原 → 文件回原路径且 SHA256 不变；拖 URL → 下载归档并可撤销；重启后卡片位置/note/todo 保持。

**验收断言：** UI 模块零直接 `std::fs::rename/remove_file`；所有归档结果都能在 journal 找到对应 batch；native-layout 不覆盖 legacy layout.json。

### S2.3 — WGC 真玻璃与低功耗刷新纵切

**交付可观测结果：** Shelf/Dock/Overlay 玻璃显示真实桌面/应用背景；静止 10 秒 `capture_presents` 不再增长；动态背景不超过 5fps；WGC 不可用时自动降级 wallpaper frost。

**Files:** Create `capture/backdrop.rs`；Modify `render/glass.rs`、`window_host.rs`、`app.rs`、`Cargo.toml`；Test `tests/perf_budget.rs`。

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn backdrop_never_exceeds_five_fps_and_skips_identical_frames() {
    let mut capture = test_capture(5);
    assert!(capture.poll(0).is_none());
    capture.push_test_frame(vec![1, 2, 3, 4]);
    assert!(capture.poll(100).is_some());
    assert!(capture.poll(150).is_none());
    capture.push_test_frame(vec![1, 2, 3, 4]);
    assert!(capture.poll(300).is_none());
    assert_eq!(capture.stats().unchanged_skipped, 1);
}
```

- [ ] **Step 2: 提取并适配 WinMac WGC**

复制 `windows_under/Cap/FrameArrived/read/update/draw` 思路；排除自身 PID；30fps 常量改为 5fps；回调只标 dirty。

- [ ] **Step 3: 接入 Renderer**

backdrop generation 变化只重绘 glass 层；文字/图标 over 层缓存复用。

- [ ] **Step 4: 降级与设备恢复**

WGC 不支持/device removed → fallback；连续两次 device removed 后本轮禁用 live capture 并记录 metrics。

- [ ] **Step 5: 验证**

```bash
cargo test --offline backdrop_
cargo run --offline --release -- --ui --glass on --smoke-exit-after-ms 12000 --metrics target/s2-3-glass.json --screenshot target/s2-3-glass.png
cargo run --offline --release -- --ui --glass off --smoke-exit-after-ms 3000 --metrics target/s2-3-fallback.json
```

**验收断言：** `max_capture_fps <= 5.0`；静止窗口 `capture_presents` 后 5 秒与 10 秒相等；截图玻璃区域与背景相关而非纯色；fallback 模式不崩溃且 UI 可用。

### S3.0 — Dock Lite 纵切

**交付可观测结果：** 任务栏上方显示不保留空间的 Dock；常用应用、收纳格入口、cosine 放大、hover 标签、running dots；点击启动/激活应用；任务栏位置与可见性不变。

**Files:** Create `shell/app_catalog.rs`、`shell/dock.rs`；Modify `window_host.rs`、`render/mod.rs`、`app.rs`、`store.rs`；Test `tests/ui_reducer.rs`。

- [ ] **Step 1: 应用目录与图标**

枚举 `shell:AppsFolder`、开始菜单、固定项；缓存名称/AUMID/exe/icon；running windows 按 AUMID/exe 匹配。

- [ ] **Step 2: Dock 模型与命中**

实现 `DockModel::update/hit_test`；cosine 放大只改变图标 scale，不改变窗口尺寸。

- [ ] **Step 3: Dock 窗口与布局**

从 `SPI_GETWORKAREA` 获取任务栏上方工作区；Dock 底边 = workarea.bottom - 8px；不调用 AppBar、不 reserve。

- [ ] **Step 4: 交互**

hover scale、click launch/activate、running dot、右键“打开/取消固定/打开设置”。

- [ ] **Step 5: 验证**

```bash
cargo test --offline dock_
cargo run --offline --release -- --ui --smoke-exit-after-ms 4000 --screenshot target/s3-0-dock.png
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/assert-taskbar-visible.ps1
```

**验收断言：** Dock 矩形底边不覆盖任务栏；任务栏前后 `IsWindowVisible` 与 work area 不变；running app 显示 dot；cosine 中心 scale 最大。

### S3.1 — 统一搜索纵切

**交付可观测结果：** `Ctrl+Alt+F` 或 Dock 搜索入口打开 Overlay；输入同时匹配应用、桌面文件、Nest 文件、待办、雷达；Enter 打开/定位，Esc 清空或关闭；无结果时可选网页搜索。

**Files:** Create `shell/search.rs`；Modify `app.rs`、`window_host.rs`、`render/mod.rs`、`ui/mod.rs`；Test `tests/ui_reducer.rs`。

- [ ] **Step 1: 搜索排序测试**

应用名前缀 > 包含 > 缩写；文件/ Nest 路径匹配；todo/radar 标题匹配；限制 `native.search.max_results`。

- [ ] **Step 2: Overlay 与键盘**

Overlay 可聚焦；支持中文 IME、Backspace、Enter、Up/Down、Esc；失焦关闭。

- [ ] **Step 3: 打开语义**

`Launch/OpenPath/RevealPath/ShowTodo/OpenRadar` 由 `Effect` 执行；路径不存在时 toast，不崩溃。

- [ ] **Step 4: 验证**

```bash
cargo test --offline search_
cargo run --offline --release -- --ui --open search --query clock --smoke-exit-after-ms 2500 --screenshot target/s3-1-search.png
```

**验收断言：** 五类来源均可命中；键盘选择与鼠标命中一致；搜索不修改文件；关闭后焦点回原应用。

### S3.2 — Control Center 纵切

**交付可观测结果：** Overlay 显示音量、亮度、电源模式、媒体播放、自动监听、雷达开关；滑块 latest-value-wins；慢操作在 worker，不冻结 UI。

**Files:** Create `shell/system_controls.rs`、`shell/control_center.rs`；Modify `app.rs`、`render/mod.rs`、`core_service.rs`；Test `tests/ui_reducer.rs`。

- [ ] **Step 1: 系统控制适配**

从 WinMac `sysctl.rs` 提取 Core Audio 音量、WMI/IOCTL 亮度、power overlay、`MediaControl`；不提取 Wi-Fi/Bluetooth，避免扩大 feature 面。

- [ ] **Step 2: 状态与命令**

`ControlCenterState` 只保存展示值；`MediaCommand` 与系统设置通过 worker/平台线程执行。

- [ ] **Step 3: UI 与滑块**

tile/slider 命中区域与绘制一致；拖动时本地值优先，worker 返回值不得覆盖拖动值。

- [ ] **Step 4: 验证**

```bash
cargo test --offline control_center
cargo run --offline --release -- --ui --open control-center --smoke-exit-after-ms 3000 --screenshot target/s3-2-cc.png
```

**验收断言：** 无设备时亮度/媒体卡隐藏或显示 Unavailable；音量调节不改系统静音以外的状态；监听/雷达开关写回 settings 并立即反映。

### S3.3 — 托盘、快捷键、自启、右键菜单与全屏暂停纵切

**交付可观测结果：** 托盘五项菜单可用；`Ctrl+Alt+N/H/Z/F` 生效；HKCU Run 与 Explorer 右键可开关；全屏应用出现时桌面面板与 Dock 自动隐藏，退出后恢复；不修改任务栏。

**Files:** Create `shell/tray.rs`；Modify `window_host.rs`、`core_service.rs`、`app.rs`、`store.rs`；Test `tests/ui_reducer.rs`、`tools/assert-taskbar-visible.ps1`。

- [ ] **Step 1: 托盘与热键**

`Shell_NotifyIconW` + `RegisterHotKey`；冲突只记录，不阻止启动。

- [ ] **Step 2: 系统集成命令**

自启仅写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\NestDesk`；右键仅写 `HKCU\Software\Classes\Directory\shell\NestDesk` 与 `*\shell\NestDesk`，命令指向当前 exe `--organize %1`。

- [ ] **Step 3: 全屏暂停**

排除截图工具、Shell、自身窗口；全屏时 `ui.paused=true`，Desktop/Dock 隐藏并停 WGC；退出恢复原可见性。

- [ ] **Step 4: 验证**

```bash
cargo test --offline integration
cargo run --offline --release -- --integration-selftest
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/assert-taskbar-visible.ps1
```

**验收断言：** 注册表键可在 selftest 后恢复原值；热键冲突不致命；全屏暂停不影响任务栏；普通权限运行，不提权。

### S4.0 — 原生化设置与规则纵切

**交付可观测结果：** 九标签控制台可编辑分组、透明度、皮肤、雷达、AI、监听、自启、右键；智能推荐与 YAML 导入导出可用；保存后 v0.9 settings.json 字段不变。

**Files:** Create `ui/settings.rs`；Modify `app.rs`、`render/mod.rs`、`store.rs`、`core_service.rs`；Test `tests/data_compat.rs`。

- [ ] **Step 1: 设置表单与校验**

组名调用 `fs_core::safe_group`；扩展名清洗与 v0.9 一致；至少一组且保留“其他”。

- [ ] **Step 2: 智能推荐/YAML**

`SuggestPlan/ExportYaml/ImportYaml` 走 worker；导入失败显示原文原因，不静默回退。

- [ ] **Step 3: 透明度与皮肤**

alpha 滑块即时预览、保存统一落盘；theme 写共享 `config.json`，native 配置写 `native-settings.json`。

- [ ] **Step 4: 验证**

```bash
cargo test --offline data_compat
cargo run --offline --release -- --ui --open settings --smoke-exit-after-ms 3000 --screenshot target/s4-0-settings.png
```

**验收断言：** settings.json 反序列化后字段集合仍为 v0.9 五组；v0.9 可读取；未知 native 字段不进入 settings.json。

### S4.1 — 事务、查重与 treemap 纵切

**交付可观测结果：** 事务批次可勾选复原；查重显示 SHA/可省空间并归档非最新版；磁盘 treemap 支持下钻、面包屑、类型过滤；所有移动可撤销。

**Files:** Create `ui/transactions.rs`、`ui/duplicates.rs`、`ui/treemap.rs`；Modify `ui/settings.rs`、`core_service.rs`；Test `tests/journal_safety.rs`、`tests/data_compat.rs`。

- [ ] **Step 1: 事务列表与批量复原**

`ListBatches/UndoBatches` 走 worker；复原报告保留 renamed/missing。

- [ ] **Step 2: 查重与归档**

流式 SHA256；`ArchiveDuplicates` 只接受当前扫描结果中的 sha；归档到 `_重复待清理/<sha12>/` 并写 journal。

- [ ] **Step 3: treemap**

复用 `disk::scan_dir` 与 squarify 算法；只读，不提供删除按钮。

- [ ] **Step 4: 验证**

```bash
cargo test --offline journal_safety
cargo test --offline disk::
cargo run --offline --release -- --ui --open settings --tab transactions --smoke-exit-after-ms 2500 --screenshot target/s4-1-transactions.png
```

**验收断言：** 200 文件混合样本 undo 后 SHA256 全等；第二次 undo no-op；treemap 面积比例误差 <1%；查重归档后 journal 增加且可恢复。

### S4.2 — AI 分类与周报纵切

**交付可观测结果：** AI 只发送文件名，返回建议后用户确认才归档；失败/超时不碰文件；周报展示近 7 天归档、复原、重复节省、Top 分组、每日趋势并可导出 Markdown。

**Files:** Create `ui/ai.rs`、`ui/weekly.rs`；Modify `core_service.rs`、`app.rs`、`store.rs`；Test `tests/data_compat.rs`。

- [ ] **Step 1: AI worker 与白名单**

复用 `ai::classify/parse_openai_response`；60s 超时；组名 `safe_group`；路径必须匹配当前桌面清单。

- [ ] **Step 2: 确认后归档**

`ApplyAi` 转 `ingest_assigned`；未确认的建议不得移动文件。

- [ ] **Step 3: 周报与导出**

`weekly_report` 读共享 history.jsonl；Markdown 内容与 v0.9 一致。

- [ ] **Step 4: 验证**

```bash
cargo test --offline ai::
cargo test --offline weekly
cargo run --offline --release -- --ui --open settings --tab ai --smoke-exit-after-ms 2500 --screenshot target/s4-2-ai.png
```

**验收断言：** mock API 返回未知文件名/穿越组名时被拒绝；AI 归档后 journal 可复原；周报字段与 v0.9 完全一致。

### S4.3 — 自动监听、雷达调度与后台任务纵切

**交付可观测结果：** 开启监听后，新文件两轮指纹一致才归档，基线永不搬；雷达按 10–1440 分钟抓取、关键词过滤、200 条上限、可转待办；后台任务不冻结 UI。

**Files:** Modify `core_service.rs`、`app.rs`、`ui/widgets.rs`、`store.rs`；Test `tests/data_compat.rs`、`tests/ui_reducer.rs`。

- [ ] **Step 1: Watch scheduler**

5s tick；关闭期间持续刷新 baseline；开启时重新 seed；状态通过 `WatchStatus` 回传。

- [ ] **Step 2: Radar scheduler**

启动时读取 `last_fetch`，到点执行；手动刷新不受 enabled 限制；最多 20 源、2MB/源、200 条。

- [ ] **Step 3: 雷达卡与待办**

卡片显示最新 6 条；双击打开链接；“→待办”写 todo.json。

- [ ] **Step 4: 验证**

```bash
cargo test --offline watch
cargo test --offline radar::
cargo run --offline --release -- --ui --watch-selftest --smoke-exit-after-ms 12000 --metrics target/s4-3-watch.json
```

**验收断言：** 基线文件零移动；新文件第一轮不搬、第二轮稳定后搬；重复抓取新增 0；UI 线程无 >50ms 卡顿。

### S5.0 — 数据兼容与回滚硬化纵切

**交付可观测结果：** v2 读取 v0.9 全部共享文件；v2 写完后 v0.9 可启动并读取；legacy layout 只读迁移；native 文件互不污染；损坏主文件可从 .bak 自愈。

**Files:** Modify `store.rs`、`settings.rs`、`app.rs`；Test `tests/data_compat.rs`、`tools/check-forbidden-apis.ps1`。

- [ ] **Step 1: 建立 v0.9 fixture**

覆盖 settings 五组字段、config theme/player、journal `@url|`、history 四种 kind、radar、todo、note、legacy layout。

- [ ] **Step 2: 双向 roundtrip**

v2 load → 修改 → save → 用 v0.9 同结构反序列化；反向 legacy 写 → v2 load。

- [ ] **Step 3: 损坏恢复**

主文件损坏时读 `.bak`；恢复后重新写主文件与 `.bak`；不得静默回默认后覆盖用户数据。

- [ ] **Step 4: 验证**

```bash
cargo test --offline data_compat
cargo run --offline --release -- --compat-readonly
cargo run --offline --release -- --compat-selftest
```

**验收断言：** journal/history 行级字段与值不变；settings 无 native 字段；legacy layout.json hash 在 v2 启动/退出后不变。

### S5.1 — 配置导出、导入与 legacy 回滚纵切

**交付可观测结果：** 一键导出 `nestdesk-export-YYYYMMDD-HHMMSS` 文件夹，含 manifest/SHA256；导入前备份当前数据并校验路径；UI 可关闭 v2 并启动 legacy。

**Files:** Modify `store.rs`、`core_service.rs`、`app.rs`、`ui/settings.rs`；Test `tests/data_compat.rs`。

- [ ] **Step 1: Bundle manifest**

manifest 记录文件名、大小、SHA256、schema_version；拒绝绝对路径、`..`、符号链接、超限文件。

- [ ] **Step 2: 导出**

导出 settings/config/note/todo/radar/layout/native-settings/native-layout；journal/history 默认包含且标记 sensitive。

- [ ] **Step 3: 导入**

先复制当前数据到 `backup-<timestamp>`，再校验并替换；失败自动回滚。

- [ ] **Step 4: 回滚**

`Effect::LaunchLegacy` 只启动用户配置的 legacy exe；找不到时显示路径指引。原生文件保留，legacy 忽略。

- [ ] **Step 5: 验证**

```bash
cargo test --offline bundle
cargo run --offline --release -- --export-bundle target/test-export
cargo run --offline --release -- --import-bundle target/test-export --data-dir target/test-data
```

**验收断言：** 导出/导入后所有共享文件 hash 一致；损坏一个文件导致整包拒绝且当前数据不变；legacy 启动无需 native 文件。

### S5.2 — 性能与发布候选纵切

**交付可观测结果：** 连续 60 分钟运行达标；release exe <10MB；输出 metrics JSON 与截图；无 panic、无句柄/线程持续增长。

**Files:** Create `tools/measure-native.ps1`、`tests/perf_budget.rs`；Modify `main.rs`、`app.rs`；Test release binary。

- [ ] **Step 1: 内置 counters**

首帧、render frames/CPU、capture arrivals/presents/skips/max fps、worker queue depth、journal count。

- [ ] **Step 2: 外部采样**

PowerShell 每 5s 采 PrivateMemorySize64、WorkingSet64、TotalProcessorTimes、Threads.Count、Handles。

- [ ] **Step 3: 60 分钟 soak**

```bash
cargo build --offline --release
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/measure-native.ps1 -Exe target/release/nestdesk-native.exe -Seconds 3600 -Out target/s5-2-soak.json
```

- [ ] **Step 4: 验收门槛**

Private Bytes 稳定段 <120MB；CPU <1% 单核；首帧 <800ms；exe <10MB；线程/句柄无单调增长。

**验收断言：** `tests/perf_budget.rs` 通过；soak JSON 所有门槛通过；WGC max fps <=5；静止段 capture presents 不增长。

### S5.3 — 全量验收、许可证与发布纵切

**交付可观测结果：** C1–C12/A1–A7 全通过；NOTICE/第三方清单齐全；发布目录仅含 exe、LICENSE、NOTICE、THIRD-PARTY；回滚说明可执行。

**Files:** Create `LICENSE`、`NOTICE`、`THIRD-PARTY.md`、`licenses/WINMAC-LICENSE.txt`、`tools/check-licenses.ps1`、`RELEASE-v1.0-native.md`；Test all.

- [ ] **Step 1: 全量自动验收**

```bash
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo build --offline --release
cargo run --offline --release -- --selftest
cargo run --offline --release -- --compat-selftest
cargo run --offline --release -- --integration-selftest
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/check-forbidden-apis.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/check-licenses.ps1
```

- [ ] **Step 2: 真机验收**

Win+D、Explorer 重启、125%/150% DPI、双屏/主屏切换、占用文件、长路径/中文、OneDrive 占位符、外部改名、管理员拖放边界、全屏游戏、任务栏可见性、桌面图标零污染。

- [ ] **Step 3: 许可证检查**

确认每个 WinMac 衍生文件有 MIT header；`NOTICE` 含版权与 commit；`licenses/WINMAC-LICENSE.txt` 与 vendor LICENSE 字节一致。

- [ ] **Step 4: 发布**

复制 `nestdesk-native.exe`、LICENSE、NOTICE、THIRD-PARTY.md 到 `release/v1.0-native/`；记录 SHA256 与回滚步骤。

**验收断言：** 所有自动命令 exit 0；真机清单全勾；发布 exe <10MB；无 WebView2/sidecar；任务栏与桌面图标状态前后一致。

## 5. 从 WIN MAC 提取的代码与许可

来源固定为 `E:\myzcode\vendor\winmac`，commit `6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a`，MIT，Copyright (c) 2026 Jayson Christopher Lim。

| 源文件 | 提取内容 | 必须删除/改写 | 目标文件 |
|---|---|---|---|
| `gfx.rs` | `Surface`、`rrect`、GDI text cache、box blur、WIC image、`liquid_glass`、D3D single-device | tiny-skia 0.12 API；BGRA 约定统一；去掉 genie/GPU swapchain | `render/primitives.rs`、`render/glass.rs` |
| `backdrop.rs` | `windows_under`、`Cap`、free-threaded frame pool、staging readback、crop/compose | 30fps → 5fps；回调只标 dirty；排除自身；设备恢复策略 | `capture/backdrop.rs` |
| `widgets.rs` | 5s dirty key、卡片几何、hit-test、drag slop、shadow/glass backing cache | 不复制独立 Widgets HWND；改为 Renderer 内卡片 | `ui/widgets.rs`、`ui/layout.rs` |
| `dock.rs` | `Item`、cosine magnification、running dot、frame key、over/glass 分层 | 删除 AppBar、auto-hide、taskbar、topmost、genie、badges、recent、trash/Downloads stack | `shell/dock.rs` |
| `spotlight.rs` | query/filter/rank、键盘、结果行、网页搜索编码 | 替换应用目录源；增加文件/Nest/todo/radar；去掉 flyout 依赖 | `shell/search.rs` |
| `fly_cc.rs` | immediate-mode tile/slider、latest-value-wins worker、媒体卡 | 删除 Wi-Fi/Bluetooth；改为监听/雷达开关；系统控制抽到独立模块 | `shell/control_center.rs` |
| `sysctl.rs` | Core Audio 音量、WMI/IOCTL 亮度、power overlay、media transport | 删除 Bluetooth；所有慢调用 worker 化 | `shell/system_controls.rs` |
| `shell.rs` | `wide`、窗口枚举、AUMID/exe、图标、launch、reveal | 保留 UIPI 边界；去掉与本项目无关的图标选择器 | `shell/app_catalog.rs` |
| `config.rs` | 原子写、未知键保留、数值 clamp | 不复制 `HideTaskbar` 或 WinMac 配置结构 | `store.rs`、`app.rs` |
| `main.rs` | window proc 只投递事件、消息泵、COM RAII | 删除 taskbar/genie/menubar/switcher/update | `window_host.rs`、`main.rs` |
| `display.rs`/`menu.rs`/`tray.rs` | monitor 枚举、原生菜单、托盘图标 | 只提取 S3 需要的子集 | `ui/layout.rs`、`shell/tray.rs` |

### 5.1 许可落盘

1. `licenses/WINMAC-LICENSE.txt` 与 vendor `LICENSE` 字节一致。
2. 每个衍生文件首行之后加：

```rust
// Adapted from WIN MAC (MIT, Copyright (c) 2026 Jayson Christopher Lim).
// Source: https://github.com/Maxodus126/WinMac at 6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a.
```

3. 根目录 `NOTICE` 至少包含：

```text
NestDesk Native shell, backdrop capture, rendering primitives, Dock Lite,
Search and Control Center contain code adapted from WIN MAC.

Copyright (c) 2026 Jayson Christopher Lim
Licensed under the MIT License.
Source: https://github.com/Maxodus126/WinMac
Revision: 6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a
```

4. `THIRD-PARTY.md` 列出 tiny-skia BSD-3-Clause、windows MIT/Apache-2.0、serde/serde_json/sha2 MIT/Apache-2.0；不得把仅参考范式的 AGPL/GPL 项目列为代码来源。
5. `tools/check-licenses.ps1` 校验 MIT 文本 hash、NOTICE 关键串、衍生文件 header。

`RULING: nestdesk-native/Cargo.toml 已声明 license = "MIT"；S5.3 补同许可 LICENSE，不在 S2–S5 重新决策项目许可证。`

## 6. 数据兼容矩阵

共享目录：`%APPDATA%\NestDesk`。

| 文件 | v0.9 字段/格式 | v2 读写策略 | v0.9 回滚 |
|---|---|---|---|
| `settings.json` | `groups:[{name,exts}]`、`alpha:{shelf,clock,sysmon,note,todo,radar}`、`auto_watch:bool`、`radar:{enabled,interval_min,feeds,keywords}`、`ai:{base_url,api_key,model}` | 原样读写；不得加入 native 字段；加载时补“其他”和缺失 alpha 键；`.bak` 自愈 | 完全兼容 |
| `config.json` | `{"theme":"...","player":"..."}` | 读保留未知键；theme/player 更新用 serde_json | 完全兼容 |
| `journal.jsonl` | 每行 `{"batch":String,"old":String,"new":String,"ts":u64}`；`old` 可以 `@url|https://...` | 格式不变；只追加已提交 Entry；undo 重写保持旧格式 | 完全兼容 |
| `history.jsonl` | 每行 `{"ts":u64,"kind":String,"count":usize,"bytes":u64,"group":String}`；kind=`archive/download/dup/undo` | 格式不变；未知 kind 忽略但保留 | 完全兼容 |
| `radar.json` | `{items:[{title,link,summary,source,ts}],last_fetch,last_error,fetch_count}`，最多 200 条 | 原样读写；`.bak` 自愈 | 完全兼容 |
| `todo.json` | `[{text,done,created}]`，最多 100 条 | 原样读写；新增插头 | 完全兼容 |
| `note.txt` | 原始 UTF-8 文本 | 原样读写；原子替换 | 完全兼容 |
| `layout.json` | `{label:{x,y,w,h}}`，物理像素 | v2 只读迁移；永不写入 | 完全保留 |
| `native-settings.json` | 无 | v2 独占：`schema_version/glass/dock/search/reduced_motion` | legacy 忽略 |
| `native-layout.json` | 无 | v2 独占：桌面/Dock 几何、卡片 DIP 矩形、monitor 设备名 | legacy 忽略 |
| `metrics.json` | 无 | v2 独占，仅诊断 | legacy 忽略 |
| `journal.v2.wal` | 无 | 仅崩溃恢复；干净退出删除；legacy 忽略 | 回滚前必须跑 `--recover` |

### 6.1 settings 默认值与自愈

- groups 默认与 `fs_core::default_groups()` 一致，共 9 组，末尾保留“其他”。
- alpha 默认：`shelf=254`，`clock/sysmon/note/todo/radar=250`。
- `auto_watch=false`；radar 默认 `enabled=false,interval_min=60,feeds=[],keywords=[]`；ai 默认 `http://127.0.0.1:3065`、空 key、`gpt-4o-mini`。
- 主文件解析失败才读 `.bak`；两者都失败时保留损坏主文件为 `settings.corrupt-<ts>`，再用默认值并明确 toast，不得静默覆盖。

### 6.2 journal 安全不变量

- 每个 move 成功必须立即对应一条已 flush 的 Entry；append 失败回滚本次 move。
- `undo_last/undo_all/undo_batches` 保持原语义；重复 undo 第二次 no-op。
- `@url|` 条目 undo = 删除下载落点；普通条目 undo = 移回 old；old 被占时使用 ` ·复原` 后缀并记 renamed。
- 任何 UI 成功提示必须先收到 `WorkerResult::Ingested/Undone`，不得在提交命令时提前报成功。

### 6.3 v0.9 回滚步骤

1. 退出 v2，确认 `nestdesk-native.exe` 进程结束。
2. 若上次异常退出，运行 `nestdesk-native.exe --recover`，确认 journal WAL 已合并。
3. 启动 legacy `nestdesk-app.exe`；legacy 忽略 `native-*.json` 与 `metrics.json`。
4. 检查 settings/journal/history/radar/todo/note 均可读；legacy layout.json 未被 v2 改写。
5. 如需恢复 v2，再次启动 native；native 文件仍在，共享数据继续使用。

## 7. 性能预算与测量方法

| 指标 | 预算 | 测量方式 |
|---|---:|---|
| release exe | <10MB | `Get-Item target/release/nestdesk-native.exe \| Select Length` |
| 首帧 | <800ms | 内置 `AppMetrics.first_frame_ms`：进程启动到首次 `UpdateLayeredWindow` 成功 |
| 稳定 Private Bytes | <120MB | PowerShell `PrivateMemorySize64`，启动 60s 后取 10 个样本中位数 |
| Working Set | <140MB | `WorkingSet64`，仅诊断，硬门槛以 Private 为准 |
| 空闲 CPU | <1% 单核 | `(TotalProcessorTime 增量 / 墙钟增量) * 100`，60s 窗口 |
| 桌面重绘 p95 | <=16ms | `RenderStats.last_cpu_ms` 直方图；动画期与静止期分开 |
| WGC | <=5fps | `CaptureStats.max_fps`，200ms 最小间隔 |
| WGC 静止刷新 | 0 次/5s | 10s 静止窗口前后 `capture_presents` 相等 |
| 文本/图标缓存 | 文本 3000/400，图标 300 | 超限清空，不得无界增长 |
| 线程 | 稳定后 <=12 | PowerShell `Threads.Count`；WGC 驱动线程不计入进程 |
| 句柄 | 60min 无单调增长 | 每 5s 采样，允许启动预热后回落 |
| journal | 0 个不可撤销移动 | `journal_safety` 故障注入测试 |

### 7.1 内置 metrics

`--metrics <path>` 在退出或每 30s 写 JSON：

```json
{
  "first_frame_ms": 0,
  "render_frames": 0,
  "render_cpu_ms_total": 0.0,
  "capture_frames": 0,
  "capture_presents": 0,
  "capture_unchanged_skipped": 0,
  "max_capture_fps": 0.0,
  "window_count": 1,
  "taskbar_mutated": false
}
```

### 7.2 外部测量命令

```bash
cd /e/myzcode/.zcode/workspace/draft-25440958-6335-442d-aea5-4f4a4f0cfe02/nestdesk/nestdesk-native
cargo build --offline --release
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/measure-native.ps1 -Exe target/release/nestdesk-native.exe -Seconds 3600 -Out target/s5-2-soak.json
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/assert-taskbar-visible.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File ../tools/check-forbidden-apis.ps1
```

## 8. 风险与回退方案

| 风险 | 触发信号 | 回退方案 |
|---|---|---|
| tiny-skia 0.12 API 不兼容 | S2.0 cargo check 失败 | 严格按 0.12 `Option`/`PaintStyle`/`Shader` API 改写；禁止降级到 0.11 与 WinMac 混用 |
| 并行 builder 冲突 | `native_window.rs` 与 `window_host.rs` 同时存在 | S2.0 删除实验文件；窗口/渲染/捕获三模块单 builder 独占 |
| WGC 自捕获反馈 | 截图递归、CPU 飙高 | 排除自身 PID；区域外不采；5fps；仍异常则关闭 live capture |
| WGC/device removed | `GetDeviceRemovedReason != S_OK` | 释放 capture，wallpaper fallback；最多重建一次 |
| Private Bytes 超 120MB | soak 样本超限 | 关闭 live capture；half-resolution backdrop；清空文本/图标缓存；减少缓存上限 |
| 空闲 CPU 超 1% | 60s CPU 测量超限 | 取消 60fps 常驻循环；动画结束即停 16ms timer；widgets 5s dirty key；WGC 仅变化刷新 |
| journal append 失败 | 故障注入测试 | 逆序回滚本次移动；save_url 删除新下载；返回失败而非假成功 |
| legacy 配置被 native 字段污染 | settings 字段集合测试失败 | native 配置只写 `native-settings.json/native-layout.json` |
| DPI/多屏坐标漂移 | WM_DPICHANGED 后偏移 | 物理像素 + monitor 设备名；clamp；拒绝 `-32000`；重算卡片 DIP 布局 |
| 全屏暂停后任务栏异常 | 任务栏可见性断言失败 | 立即移除全屏隐藏逻辑；v2 永不调用任务栏 API |
| UIPI 拒绝管理员拖放 | DropFiles 无事件 | 保留“从此路径导入”与右键整理入口；不提权 |
| AI 超时/返回非法路径 | WorkerEvent Err | 不移动文件；保留当前桌面；显示明确错误 |
| 雷达/网络黑洞 | 请求超时 | 复用 20s/源、2MB/源、120s 总硬超时；失败静默降级 |
| 导入包路径穿越 | manifest 校验失败 | 整包拒绝；当前数据不变；保留 backup |
| 许可证遗漏 | check-licenses 失败 | 阻止发布；补齐 MIT header、NOTICE、LICENSE、THIRD-PARTY |

## 9. Builder 分配与依赖顺序

- Builder A（Host/Render）：S2.0 → S2.1 → S2.3；独占 `window_host.rs`、`render/*`、`capture/*`。
- Builder B（UI/Core）：S2.0 journal/settings 修复 → S2.2 → S4.0 → S4.1；独占 `app.rs`、`store.rs`、`core_service.rs`、`ui/*`。
- Builder C（Shell）：S3.0 → S3.1 → S3.2 → S3.3；独占 `shell/*`。
- Builder D（Features/Compat）：S4.2 → S4.3 → S5.0 → S5.1；依赖 A/B 冻结接口。
- Builder E（Release）：S5.2 → S5.3；只在 A–D 验收后开始。

每片完成后必须更新 `.team/board.md` 的切片状态、验证命令与实测输出；接口变更先回写本计划第 3 节。
