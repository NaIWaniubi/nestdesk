# NestDesk 同类项目对比（2026-11-27）

> 结论先行：**NestDesk 与 WIN MAC 不是同一类产品**。WIN MAC 是“替换 Windows 任务栏/menu bar 的 macOS 风格 Shell 增强”；NestDesk 是“把桌面文件真实归档进文件夹，并能事务级一键复原的桌面收纳器”。
> 两者在桌面小组件、系统监视、液态玻璃、全局快捷键上有重叠，但核心价值不重叠。

## 1. WIN MAC 深度对比（用户指定项目）

### 1.1 身份与技术栈（已核源码）
| 项 | WIN MAC | NestDesk |
|---|---|---|
| 仓库 | https://github.com/Maxodus126/WinMac | https://github.com/NaIWaniubi/nestdesk |
| 许可证 | **MIT**（仓库 `LICENSE` / `Cargo.toml`） | 当前仓库未声明 LICENSE（待决定） |
| 技术栈 | Rust 2021 + 原生 Win32 + `windows 0.58` + `tiny-skia` | Tauri 2 + Rust + React + WebView2 |
| 依赖 | `tiny-skia`、`serde_json`、`windows` | Tauri、React、sha2、winreg、autostart/global-shortcut 插件 |
| 发布形态 | 单 exe，README 声称约 1 MB | 多窗口 WebView2，Rust exe + 前端资源 |
| 产品定位 | macOS 风格 Dock / menu bar / Spotlight / Control Center / App Switcher | 桌面分区收纳 + 自动归档 + journal 一键复原 + 小组件 |

### 1.2 WIN MAC 的真实实现证据
- `src/backdrop.rs`（16,764 B）：**Windows Graphics Capture** 实时捕获 Dock 后方窗口；每窗口一个 capture session，GPU 纹理回读，最多 30fps；窗口移动时重读。不是 CSS `backdrop-filter`。
- `src/dock.rs`（94,913 B）：`tiny-skia` 软件绘制 frosted plate、cosine magnification、launch/attention bounce、AppBar、拖拽排序、未读角标、自动隐藏。
- `src/widgets.rs`（41,056 B）：2×2 frosted widgets，analog/digital clock、date、battery ring、CPU/memory/disk bars；5s 且仅在值变化时重绘。
- `src/genie.rs` / `src/genie_gpu.rs`：窗口 genie minimize 的 scanline mesh / GPU 动画。
- `src/spotlight.rs` / `src/switcher.rs` / `src/fly_cc.rs`：Spotlight、macOS 风格 Alt+Tab、Control Center。
- `Cargo.toml`：release `lto=true`、`codegen-units=1`、`panic=abort`、`strip=true`。

### 1.3 功能矩阵
| 能力 | WIN MAC | NestDesk v0.9 | 谁更强 |
|---|---|---|---|
| 替换任务栏/menu bar | ✅ 原生 AppBar + menu bar | ❌ | WIN MAC |
| macOS 风格 Dock | ✅ cosine 放大、bounce、genie、recent、downloads stack | ❌ | WIN MAC |
| Spotlight / Launchpad / Alt+Tab | ✅ | ❌ | WIN MAC |
| Control Center（Wi-Fi/蓝牙/亮度/音量/电源） | ✅ | ❌ | WIN MAC |
| 桌面组件 | ✅ 2×2 frosted widgets | ✅ 6 个独立可拖拽窗口 + 雷达卡片 | 平手（NestDesk 更模块化） |
| 系统监视 | ✅ CPU/内存/磁盘/电池/GPU power | ✅ CPU/内存/磁盘/电池 + **每核 16 路 + 网络上下行** | NestDesk 数据更细 |
| 液态玻璃 | ✅ **真实 WGC 背景捕获 + 边缘透镜弯折** | ✅ SVG feDisplacementMap + 自足玻璃层 | WIN MAC 更“真” |
| 桌面文件分区收纳 | ❌ | ✅ | NestDesk |
| 真实移动文件到分类文件夹 | ❌ | ✅ | NestDesk |
| journal 事务级撤销/复原 | ❌ | ✅ batch/逆序回放/冲突报告 | NestDesk |
| 桌面自动监听归档 | ❌ | ✅ 基线保护 + 两轮稳定 | NestDesk |
| 规则/YAML/智能推荐 | ❌ | ✅ organize 兼容 YAML + 领域推荐 | NestDesk |
| 查重/重复归档 | ❌ | ✅ SHA-256 + journal | NestDesk |
| 磁盘 treemap | ❌ | ✅ squarified treemap + 下钻 | NestDesk |
| 资讯雷达 | ❌ | ✅ RSS/Atom/JSON API + 关键词 + 定时 | NestDesk |
| AI 语义分类 | ❌（有 AI usage 统计，不是分类） | ✅ OpenAI 兼容 API | NestDesk |
| 归档周报 | ❌ | ✅ history.jsonl 聚合 | NestDesk |
| 资源管理器右键整理 | ❌ | ✅ | NestDesk |
| 开机自启 | ✅ | ✅ | 平手 |
| 全局快捷键 | ✅ Alt+Space 等 | ✅ Ctrl+Alt+N/H/Z | 平手 |
| 内存/性能 | README：idle ~0.4% 单核、~80MB private | 6–7 WebView2，估算 350–500MB | WIN MAC |
| 侵入性 | 隐藏/替换任务栏；崩溃需 `--restore` | 不动真图标/任务栏 | NestDesk 更保守 |

### 1.4 差异化结论
- **WIN MAC 赢在“像 macOS 的 Shell”**：真实背景捕获、genie、AppBar、Spotlight、Control Center，动画和原生感更强。
- **NestDesk 赢在“文件真的被安全整理”**：真实移动、规则、自动监听、journal 复原、查重、treemap、雷达、AI 分类、周报。
- WIN MAC 的 MIT 代码**可以合法借鉴**（保留许可与署名即可）。最值得借的是：
  1. `backdrop.rs` 的 WGC 背景捕获思路（如果后续要做“真液态玻璃”）；
  2. `widgets.rs` 的“值不变不重绘”；
  3. `dock.rs` 的 cosine magnification / AppBar 预留工作区。
- 但**不建议直接替换 NestDesk 的窗口引擎**：WIN MAC 的 AppBar/Dock 会改变任务栏与最大化窗口行为，和 NestDesk“不碰真图标、不动任务栏、可复原”的架构哲学冲突。

## 2. 桌面文件夹/整理类项目

| 项目 | 开源/许可 | 核心能力 | 与 NestDesk 关系 |
|---|---|---|---|
| **Stardock Fences 7** | 商业闭源 | 桌面图标分区、自动归类、卷起/隐藏 | 最直接的“桌面文件夹”对标；NestDesk 多了真实归档与事务复原 |
| **Nimi Places** | 官网未标注 OSI 开源许可，按专有免费软件对待 | 把不同位置的文件/文件夹显示为桌面容器/图标 | 偏“视图型桌面管理器”，不是文件搬运器 |
| **DesktopOK** | Freeware，非开源 | 保存/恢复桌面图标位置、多分辨率布局 | 只解决图标布局，不整理文件本体 |
| **DropIt** | 官网称 GNU GPL 开源 | 浮动投放目标 + 规则移动/复制/重命名 | 规则引擎可借鉴；NestDesk 多了 GUI、journal、监听、周报 |
| **File Juggler** | 商业闭源 | 自动文件工作流、规则移动/复制/重命名 | 自动化对标；NestDesk 强在可复原与桌面集成 |
| **organize** | **MIT** | YAML 规则驱动 CLI 文件管理 | NestDesk 已兼容其 YAML 子集，并有 GUI |
| **Czkawka** | **MIT** | 重复文件、相似图片、空文件夹、缓存清理 | NestDesk 已借鉴 SHA-256 查重与可复原归档 |
| **WinDirStat** | **GPL-3.0** | 磁盘占用 treemap、sunburst、大文件发现、重复检测 | NestDesk 已借鉴 treemap；只读可视化 |
| **btop++** | **Apache-2.0** | 终端资源监视器：CPU/内存/磁盘/网络/进程时序图 | NestDesk 已借鉴模块盒子、sparkline、渐变 |
| **bottom (btm)** | **MIT** | CPU 每核、RAM/swap、网络、磁盘、电池、进程 | NestDesk 每核 CPU + 网络速率的参照 |
| **Flow Launcher** | **MIT** | 文件搜索、应用启动、插件 | 全局搜索/启动可互补 |
| **Microsoft PowerToys** | **MIT** | PowerRename、Workspaces、Run、批量重命名 | 工具集合，不做桌面分区/journal |
| **QuickLook / Seer** | **GPL-3.0** | 空格预览文件 | 预览能力可互补 |

## 3. NestDesk 的独特组合优势
1. **唯一同时覆盖“桌面分区 + 真实移动 + 事务复原 + 自动监听 + 查重 + 磁盘可视化 + 资讯雷达 + AI 分类 + 周报”的开源项目**（至少在上述样本中）。
2. **安全优先**：跨卷 copy→SHA-256→删源；哈希失败不搬；URL 下载 undo=撤销下载；journal 原子替换；ACL 按窗口最小权限。
3. **可解释**：每次移动都有 old/new/batch/ts；复原报告 missing/renamed；周报由 history.jsonl 聚合。
4. **不侵入系统**：不隐藏任务栏、不改真图标、不写桌面视图键；右键菜单与自启均可随时关闭。

## 4. 真实短板（不回避）
- **视觉/动画原生感弱于 WIN MAC/Fences**：NestDesk 是 WebView2，玻璃是自足模拟，不是 WGC 实景折射。
- **内存更高**：6–7 个 WebView2 renderer，估算 350–500MB；WIN MAC 单进程约 80MB。
- **没有 Dock/Shell 层能力**：不替代任务栏，不做 genie/Spotlight/Control Center。
- **规则仍以扩展名/大小/年龄为主**；AI 分类需要用户自配 OpenAI 兼容 API。
- **许可证尚未声明**：公开仓库若要明确开源边界，应尽快选择 MIT/Apache-2.0/GPL-3.0 之一。

## 5. 来源
- WIN MAC 仓库/README/Cargo.toml/src：https://github.com/Maxodus126/WinMac
- Fences 官方：https://www.stardock.com/products/fences/
- Nimi Places 官方：https://mynimi.net/Projects/Nimi-Places/
- DesktopOK 官方：https://www.softwareok.com/?seite=Freeware/DesktopOK
- DropIt 官方：https://www.dropitproject.com
- File Juggler 官方：https://www.filejuggler.com
- organize：https://github.com/tfeldmann/organize
- Czkawka：https://github.com/qarmin/czkawka
- WinDirStat：https://github.com/windirstat/windirstat
- btop：https://github.com/aristocratos/btop
- Flow Launcher：https://github.com/Flow-Launcher/Flow.Launcher
- PowerToys：https://github.com/microsoft/PowerToys
- QuickLook：https://github.com/QL-Win/QuickLook
