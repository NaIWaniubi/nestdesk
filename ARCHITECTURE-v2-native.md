# NestDesk v2 原生架构规划（基于 WIN MAC 范式）

日期：2026-11-27 · 基线 v0.9（c7f7ff7）· 更新 2026-12-07

## 1. 目标
- 视觉：继承 WIN MAC 的 Liquid Glass、Dock、widgets、Spotlight、Control Center 交互。
- 性能：从 6–7 个 WebView2 renderer（估算 350–500MB）迁移到**单进程原生 Win32 + tiny-skia**（WIN MAC 实测约 80MB）。
- 功能：完整保留 NestDesk 的 journal 事务复原、自动监听、查重、treemap、雷达、AI 分类、周报、ACL 安全模型。
- 边界：不隐藏/替换 Windows 任务栏，不修改桌面图标/Explorer 视图键；所有文件操作仍可事务复原。

## 2. 许可证与来源
- WIN MAC：MIT，仓库 `Maxodus126/WinMac`，允许修改/分发/商用，需保留 MIT 许可与署名。
- NestDesk 当前代码：尚未声明 LICENSE；v2 立项时需确定（建议 MIT 或 Apache-2.0）。
- 第三方：tiny-skia（BSD-3-Clause）、windows（MIT/Apache-2.0）、serde/serde_json（MIT/Apache-2.0）、sha2（MIT/Apache-2.0）、winreg（MIT）。

## 3. 目标架构

```text
NestDesk Native (single exe)
├── shell/          原生窗口、Dock、menu bar、widgets、Spotlight、Control Center
├── render/         tiny-skia 软件渲染、glass、squircle、字体、动画
├── capture/        WGC 背景捕获、壁纸/桌面层捕获、边缘折射
├── core/           配置、路径、分组、journal、history、文件移动/校验
├── features/       自动监听、查重、treemap、雷达、AI 分类、周报
├── platform/       Win32 FFI、每核 CPU、网络、磁盘、电池、自启、右键菜单
└── ipc/            单进程内消息总线（事件队列 + Mutex/Arc）
```

### 3.1 渲染策略
- 所有桌面面板合并为**一个原生 layered 窗口**（或极少数窗口），内部用 tiny-skia 分区绘制。
- 每个分区是逻辑 widget：shelf / clock / sysmon / note / todo / radar / weekly / AI usage。
- 只有一个窗口时，Z 序、DPI、透明、沉底、恢复都更简单，内存大幅下降。
- Dock 可作为同一窗口的底部区域，也可按需独立；默认不隐藏任务栏。
- DPI 模型：进程入口启用 Per-Monitor V2，窗口/布局使用物理像素，tiny-skia 以 1:1 像素渲染；DPI 变化通过 `Resized` 更新对应 renderer，避免固定 Overlay/Dock 在高 DPI 下被裁切。鼠标 `lparam` 已是客户区坐标，不再二次转换。

### 3.2 玻璃策略
- 默认使用 wallpaper frost：WIC 解码当前壁纸并缩放到 <=1280x720，1/4 分辨率模糊缓存后按卡片尺寸局部合成。
- 复用 WIN MAC `backdrop.rs` 的 WGC 思路，live capture 放在独立 worker；UI 只投递 poll 并取最新 Arc 帧。
- WGC 为 opt-in（`NESTDESK_ENABLE_WGC=1`）：本机实测单会话会额外创建约 30 个系统线程并超过 120MB，违反 v2 资源预算；启动后监控进程线程数，>12 自动降级 wallpaper frost。
- 低频刷新（1–5fps），仅在壁纸/窗口/卡片位置变化时更新；tiny-skia 做 blur/tint/rim/色散/bevel，SVG feDisplacementMap 不再需要。
- 壁纸源由 `WallpaperSettings` 管理：系统壁纸、四套程序化预设或内容寻址自定义图片；`BackdropCapture::set_wallpaper` 重建 fallback 并通知 WGC worker，UI/worker 不直接修改系统壁纸。

### 3.3 数据与事务
- 直接移植现有 `fs_core.rs`：Config / Entry / ingest / undo / copy-verify / watch / history / weekly_report。
- journal 仍为 JSONL（后续可升级 SQLite WAL，但 v2 先保持兼容）。
- 所有 UI 操作通过 command 总线进入 core，禁止 UI 直接改文件。

### 3.4 UI 状态
- 原生 UI 不再有 React 状态树；使用 `AppState { settings, layout, snapshot, radar, weekly, ai_suggestions, ... }`。
- 事件循环：Win32 message → Event enum → reducer → render。
- 系统指标每 10s 采样一次，tick 只做轻量检查；渲染层按可见值 dirty key 局部出帧，避免空闲时高频整桌重绘。
- 长任务（扫描、AI、雷达抓取）放 worker thread，UI 线程只接结果事件。
- CoreService 的 `Snapshot` 只读桌面/收件箱顶层，因此使用顶层条目预算而不是递归树预算；避免启动时被桌面深层目录或网络路径占住唯一 worker，导致撤销、事务等后续命令无限排队。`auto_watch=false` 时不为监听播种桌面基线，进一步减少验收/只读场景的启动开销。

## 4. 迁移切片

### S0：原生 spike（已完成 2026-11-27，见 `SPIKE-native.md`）
- ✅ 克隆 WIN MAC（MIT, `6cdee93`）到 `E:\myzcode\vendor\winmac`，release 构建通过（4m48s，exe **1.6MB**）。
- ✅ 实测稳定内存 **Private ≈189MB / WS ≈117MB**（含其全部 Shell 功能）；空闲 CPU ≈4.7% 单核（WGC backdrop 30fps 所致，高于 README 声称的 0.4%）。
- ✅ Dock/Menu Bar/Widgets 三窗口在 22631 真实渲染；`HideTaskbar` 默认 true 并实测隐藏/恢复任务栏。
- 产出：`SPIKE-native.md` + `nestdesk/tools/*` 探针脚本。
- 架构修正：v2 删除 hide_taskbar 开关（而非默认关）；玻璃捕获 ≤5fps 且变化才刷新。

### S1：内核移植（已完成 2026-11-27）
- ✅ 新建 `nestdesk-native/` crate（edition 2021，仅 serde/serde_json/sha2 三个依赖）。
- ✅ `fs_core.rs`(1119行) / `disk.rs` / `radar.rs` / `ai.rs` / `layer.rs` 逐字移植；自带单测 11/11 通过。
- ✅ `settings.rs` 数据兼容层：与 v0.9 完全共用 `%APPDATA%\NestDesk\settings.json + journal.jsonl + history.jsonl`；字段名/默认值/自愈（.bak 回退）对齐；修复首次运行目录不存在导致落盘静默失败的隐患（v2 自建目录）。
- ✅ CLI 自测：`--selftest` 15/15（归档/复原/周报/查重/监听两轮稳定/基线不动/AI 解析/设置兼容）；`--compat` 真机只读校验通过（9 组、radar.enabled=true、路径全对齐）。
- ✅ 产物：`nestdesk-native.exe` **480KB**（release, lto, strip）——离 <10MB 目标还有 20 倍余量给 UI。
- 说明：desktop 定位走 SHGetFolderPathW(CSIDL_DESKTOPDIRECTORY)（含 OneDrive 重定向），替代 v0.9 的注册表+环境变量推断。

### S2：原生桌面面板（3–5 天）
- 用 tiny-skia 重绘 shelf / clock / sysmon / note / todo / radar。
- 统一布局、拖拽、透明度、皮肤、位置持久化。
- 真玻璃背景接入。

### S3：Dock + Search + Control Center（3–5 天）
- Dock Lite：常用应用、收纳格入口、cosine 放大、running dots。
- Search：应用/文件/Nest/雷达/待办统一搜索。
- Control Center：音量/亮度/电源/媒体/监听/雷达开关。

### S4：AI/周报/设置原生化（2–3 天）
- AI 分类、AI 用量、周报、规则、查重、treemap 原生 UI。
- 右键菜单、自启、托盘、快捷键沿用 v0.9 实现。

### S5：切换与兼容（2 天）
- v0.9 Tauri 版本保留为 `legacy/` 或 tag。
- 新原生版本读取同一数据目录，journal 无损。
- 一键导出/导入配置，回滚到 legacy。
- 发布 v1.0-native。

## 5. 性能验收
| 指标 | v0.9 WebView2 | v2 预算 | v2 实测（2026-12-07） |
|---|---|---|---|
| 空闲内存 | 350–500MB | **< 120MB Private** | **55.9MiB Private / 73.8MiB WS** |
| exe 体积 | exe + dist | **< 10MB** | **1.86MB** |
| 空闲 CPU | 多 renderer + 2s 轮询 | **< 1% 单核** | **0.311% 单核** |
| 启动时间 | WebView2 初始化 | **< 800ms** | **628ms 首帧（5 次启动中位数）** |
| 面板重绘 | DOM/CSS | 仅变化区域 | 10s 可见值 dirty key + 局部 damage |
| 玻璃 | SVG 模拟 | WGC 真背景 | 默认 wallpaper frost（1280×720 解码上限）；WGC opt-in + 超预算 fallback |
| 线程 | 多 renderer | **<=12** | **稳定峰值 8** |
| 句柄 | — | 60min 无单调增长 | 120s 测量无单调增长 |

## 6. 风险与对策
| 风险 | 对策 |
|---|---|
| WinMac 源码质量/维护度 | 先 spike，只借模块，不整包绑定 |
| 原生 UI 开发量大 | 先做 shelf/sysmon/glass 三条纵切，再铺开 |
| 旧 journal 兼容 | 保持 fs_core 数据格式，新增版本字段而非改格式 |
| WGC 自捕获反馈 | 捕获桌面窗口/壁纸，或 monitor 捕获后挖自身 |
| 任务栏侵入 | 禁用 WinMac 的 HideTaskbar/AppBar 替换，只保留 Dock 视觉 |
| 许可证混乱 | vendor 保留 MIT；NestDesk 选定许可证；第三方清单入库 |

## 7. 明确不做
- 不替换/隐藏任务栏。
- 不修改 Explorer 桌面图标视图。
- 不做 genie minimize（v2 后续可选）。
- 不迁移 macOS/Linux。
