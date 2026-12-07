# 归巢 NestDesk — 桌面分区收纳 + 一键复原（Native v2 当前规格）

日期：2026-12-07 · 当前实现：`nestdesk-native/`（Win32 + tiny-skia）· 目标机：Windows 11 22631 x64
下文 v0.1–v0.9 章节保留为 legacy 规格与实现记录。

## 0. Native v2 当前规格

- **窗口**：Desktop（置底/不激活）、Dock（置底/不激活）、Overlay（可聚焦）三个 top-level layered HWND；单进程，无 WebView2。
- **渲染**：tiny-skia premultiplied RGBA 工作缓冲 + BGRA DIB 输出；GDI 文本 alpha mask 缓存；卡片尺寸玻璃合成；1/4 分辨率背景模糊缓存。
- **状态**：`AppState` reducer + `Effect`；`CoreService` 串行 worker 处理文件/网络/AI/雷达；UI 线程只投递命令和接收事件。
- **数据**：与 v0.9 共用 `%APPDATA%\NestDesk\settings.json/journal.jsonl/history.jsonl/config.json/layout.json/note.txt/todo.json/radar.json`；native 只写 `native-settings.json/native-layout.json`。
- **安全**：journal 立即 flush、跨进程 `LockFileEx`、no-overwrite、copy→SHA-256→delete、reparse point 拒绝、监听基线不可变、全部复原二次确认。
- **归档预演**：拖放、桌面收取和 URL 在正式执行前生成只读逐项预览；预演不创建 inbox/分组目录、不写 journal、不移动源；确认后使用现有 Ingest/journal 事务。
- **视觉状态**：八主题统一选中/hover/focus token；强调色前景按 WCAG 对比度自动选黑/白；正文、辅助文字、选中面均有自动对比度测试。
- **事务报告**：批次摘要包含字节数；事务页展示最近三批与上次复原报告（项数、字节、改名、剩余批次、missing/conflict）。
- **DPI/输入**：进程入口设置 Per-Monitor V2；`--doctor` 报告真实 DPI 与物理显示器矩形；渲染使用 1:1 物理像素，DPI 变化通过客户端 Resized 更新对应 renderer；鼠标 lparam 直接按客户区坐标解释。
- **只读诊断**：`--doctor` 只读取设置、journal、文件元数据、显示器与 DPI，不修复、不轮转、不写数据。
- **原生功能**：六卡桌面、Dock Lite、Search、TextInput、Control Center、九页设置、规则/YAML、事务勾选复原、SHA-256 查重、treemap、AI 分类确认、周报、雷达调度、托盘/热键/自启/右键/全屏暂停。
- **热键**：`Ctrl+Alt+N` 收取桌面、`Ctrl+Alt+H` 显隐、`Ctrl+Alt+Z` 复原上批、`Ctrl+Alt+F` 搜索。
- **玻璃**：默认 wallpaper frost（解码上限 1280×720）；`NESTDESK_ENABLE_WGC=1` 可启用独立 worker 的 live WGC，超过 12 线程自动 fallback。本机 live WGC 会创建约 30 个系统线程并超过 120MB，故默认关闭以满足资源预算。
- **壁纸**：`native-settings.json` 新增带默认值的 `wallpaper` 字段，保持 schema v2 兼容；支持系统壁纸与四套原创程序化壁纸循环切换。自定义图片经文件对话框选择后复制到 `wallpapers/custom-<sha256>.<ext>`，限制 32MiB 与常见图片扩展名；不写系统壁纸注册表，加载失败回退渐变。自定义壁纸文件不随现有 bundle 迁移。
- **媒体**：GSMTC 当前会话元信息与 transport 控制；可见控制中心且播放时启动 WASAPI loopback，后台 Goertzel/Hann 分析 24-band PCM 频谱；无会话不采集、静音衰减、设备不可用状态回退并限频重试。
- **性能实测基线（v1.1，2026-12-07）**：exe 1.86MB、首帧 628ms（5 次独立启动中位数）、稳定 Private 55.9MiB、WS 73.8MiB、稳定 CPU 0.3106% 单核、稳定线程峰值 8、句柄无单调增长（90s warm-up + 30s stable）；详细数据见 `release/v1.1-native/measure.json`。
- **当前代码验收（2026-12-07）**：220 项测试通过、0 失败；2 个 PowerShell HTTP 集成用例因主机 HTTP 栈/代理行为不稳定默认忽略，纯 Rust 响应大小/UTF-8 回归始终运行。strict clippy、格式、许可证、禁用 API、S5 CLI 22/22、测量脚本合成门禁 7/7、Release 资源门禁 8/8 通过。Phase 2–5 的视觉状态、事务报告、DPI/输入修复、只读 doctor 与独立发布链已落地；证据见 `RELEASE-v1.1-native.md`。

## 1. 一句话定义

在桌面上放"分区收纳框"（shelves），文件拖入或按规则自动归档进真实文件夹；
所有文件操作写入事务日志，支持任意深度**一键复原**回到操作前的桌面状态。

## 2. 核心设计决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 收纳框本质 | 嵌入桌面层（Progman→WorkerW）的文件夹视图，**不碰真图标、不写注册表视图键** | 复原从"不可能"变"简单"；Fences/Nimi Places 同路线 |
| 技术栈 | Tauri 2 + React(Vite) + Rust(`windows` crate) + rusqlite/SQLite | 工具链已核：rustc 1.98-msvc、VS2026、Node 24、WebView2 157 全在 |
| 归档语义 | 真移动文件；目标默认 `%USERPROFILE%\Nest\<框名>\`，每框可改 | 与"展示层"分离，可审计可回滚 |
| 复原语义 | journal 逆序回放（op 级）+ 布局 JSON 重载 + "显示真图标"不受污染 | 无残留是架构保证，不是兜底承诺 |
| 冲突策略 | 同名不覆盖：自动加 ` (2)` 后缀，journal 记真实落点 | 复原按落点走，不猜 |
| 危险对象 | 云占位符(OneDrive)/网络盘/重解析点 默认**跳过并提示**，不静默搬 | 防断链；见兼容矩阵 |

## 3. 兼容矩阵（验收时逐项勾）

| # | 场景 | 期望 |
|---|---|---|
| C1 | Win+D 显示桌面→恢复 | shelves 位置不变、仍在桌面层（重挂机制） |
| C2 | 分辨率切换 / 125%/150% DPI 缩放 | 框与内容不糊不偏移（Per-Monitor V2，1:1 物理像素渲染，Resized 更新对应 renderer） |
| C3 | 双显示器（含主屏变更） | 框跟随所属屏坐标，不跳没 |
| C4 | explorer.exe 重启（进程被杀拉起） | 自动重挂 WorkerW，位置/状态无感 |
| C5 | 系统重启 | 开机自启（若开启），从 DB+JSON 完整恢复 |
| C6 | 最大化应用窗口覆盖 | 框只在桌面可见（正确挂层），不浮于应用上 |
| C7 | 拖入被占用文件（Word 开着） | 重试 N 次后放弃并记 journal=skipped，不卡 UI |
| C8 | 路径>260 字符 / Unicode 中文文件名 | 长路径前缀 + UTF-8 全链路无乱码 |
| C9 | OneDrive「释放空间」占位符 | 检测重解析点，跳过并 toast 提示 |
| C10 | 框内文件被外部（资源管理器）改名/删除 | journal 复原时检测源缺失→报告"该文件已不可回滚"，其余照常回滚 |
| C11 | 管理员权限窗口的拖放 | UIPI：应用以普通权限运行，接受限制并记录（边界，见 §7） |
| C12 | 全屏游戏/演示 | 托盘一键"暂停 shelves"（隐藏+停止重挂） |

## 4. 阶段切片

### M1 桌面收纳框（先 spike 再功能）
- **S0 spike ✅ 已完成（2026-11-24，spike/ 目录，188KB 零依赖 exe）**：子窗口路线实测作废（§7），
  桌面层定案 = top-level `WS_POPUP|WS_EX_LAYERED|WS_EX_TOOLWINDOW` + `HWND_BOTTOM` + 2s 定时器回魂。
  已验证：清屏后桌面可见、被普通窗口正确压底、无重挂抖动。
- 框 CRUD：新建/改名/改色/调整大小/删除（删除框=可选"文件留在原地"）。
- 拖入归档：WebView2 收 HTML5 drop（拿到文件路径需走 Rust 端 `DroppingFiles`/IDropTarget 桥，spike 时验证）。
- 规则引擎 v1：per-box 规则 = 扩展名集合 / 文件名通配 / 大小 / mtime 年龄；`自动收件箱`框 = 桌面散落文件定时吸入。规则格式借鉴 organize（YAML 兼容子集），MVP 先 GUI 表单，YAML 导入导出留 M4。
- 托盘图标 + 全局显隐快捷键。

### M2 事务与一键复原
- journal（SQLite，WAL）：`batch(op_id, ts, kind, old_path, new_path, sha256?, status)`；
  每次归档/规则批量跑 = 一个 batch。
- **一键复原**：按 batch 逆序回放 → 文件移回原位（原路径被占则同策略加后缀）；
  全局"全部复原"清空 journal 回放。C10 缺失项进报告页。
- 布局持久化：框几何/颜色/规则存 `%APPDATA%\NestDesk\layout.json`（原子写 + 保留上一份 `.bak`）。
- 开机自启开关（注册表 Run 键——唯一允许的注册表写入，卸载即删）。

### M1.5 桌面小组件（与 M1 共用 surface 引擎）
小组件 = 收纳框的同构兄弟：同一个 top-level 沉底窗口引擎，只是内容不同、无文件系统语义。
- 每个组件独立窗口：无边框透明、可拖拽、位置随 layout.json 持久化；
- **组件包 v1（全离线数据源）**：
  - `clock` 时钟+日期（S/M 两尺寸）
  - `sysmon` CPU/内存实时监视（GetSystemTimes/GlobalMemoryStatusEx）
  - `battery` 电量+充电状态（GetSystemPowerStatus，笔记本场景刚需）
  - `note` 便利贴（内容存 SQLite，重启不丢）
  - `shelf-stats` 收纳框统计（联动 M1：每框文件数/体积，一键跳 journal）
- **组件包 v2（联网，TUN 开启才显示，失败自动降级为隐藏）**：
  - `weather`（open-meteo，免 key）
  - `countdown` 倒计时（赛事 deadline 用得上）
- **改装体系**：皮肤 = JSON（调色板/字号/圆角/透明度），内置 4 套（夜航/落日晚霞/高对比/雨雾）；
  布局 = layout.json 里每个 surface 的 x/y/w/h/skin/visible。改皮不改位。
- 验收：A8 组件在 Win+D 后存活且位置不变；A9 切皮肤保持几何与便利贴内容；A10 断网时 weather 静默隐藏不报错弹窗。

## 5. 验收断言（真机逐条跑，脚本化优先）

| # | 断言 | 方法 |
|---|---|---|
| A1 | spike 窗口在 Win+D 与 explorer 重启后仍在桌面层且坐标不变 | 手动 + `taskkill /f /im explorer.exe` 脚本 |
| A2 | 拖入 1 文件后，桌面源消失、框目录出现、journal 有记录 | 自动化脚本（PowerShell 造文件 + 读 SQLite） |
| A3 | 一键复原后文件回到**原盘符原路径**，字节级一致（SHA256 比对 200 文件混合类型样本） | 脚本 |
| A4 | 全部复原幂等：连按两次复原，第二次 no-op 且无报错 | 脚本 |
| A5 | 规则批量跑（桌面 500 杂物→5 框）耗时 < 10s，UI 不冻结 | 计时 |
| A6 | 重启后框布局/规则/journal 完整；关掉软件后桌面回到原生状态（真图标零污染） | 手动 |
| A7 | C7/C9/C10 三种异常路径各触发一次且提示正确、可复原 | 手动构造 |

## 8. 实现进度（滚动更新）
- ✅ v0.1（2026-11-24）：M1 收纳框（拖入+分类+收取桌面）、M1.5 组件（时钟/系统监视/便利贴+4皮肤+布局自动持久化）、
  M2 journal（JSONL，undo_last/undo_all，missing/conflict 报告）、内置 12 断言 selftest。
  代码 nestdesk-app/；spike 结论已固化进 layer.rs。
- ✅ v0.3（2026-11-24）：融合开源能力——控制台五标签（桌面勾选收取/归纳+✨智能推荐方案+organize 兼容 YAML 导入导出/事务批次勾选回滚/Czkawka 式 SHA-256 查重→_重复待清理过 journal 可复原/透明度+皮肤）；selftest 16/16。
- ✅ v0.4（2026-11-24）：双参照融合（vendor/folia AGPL、vendor/deskbox GPL，均只借范式不抄码）——S-A copy-verify 跨卷、S-B 链接拖放下载、S-C 农历时钟（.NET 日历实测正确：2026-11-24=农历十月十六·马年）、S-D 待办组件、S-E Folia 进程托管入口；selftest 16/16、demo 355/355 回归通过；详见 FUSION-PLAN.md。
- ✅ v0.5（2026-11-24）：**五视角审查集群（功能/Win32/数据/架构/性能）80 条 finding → P0/P1 全修**。
  数据层：move_any 无哈希不搬（含目录逐文件比对）、save_url 120s 超时+撤销语义（`@url|` 哨兵）、
  journal 原子替换+读写互斥、查重流式哈希、YAML 导出导入严格互逆、组名防穿越；
  窗口层：`SW_SHOWNOACTIVATE`（不抢焦点）、死 HWND 清理、屏外钳制、alpha/Z 序变化才下发；
  安全：AppManifest + 6 窗口拆分 capability（最小权限，22 项授权矩阵实测通过）、CSP 收敛；
  体验：双击打开/右键定位、透明度即时预览、批次文件清单、桌面列表可展开、对比度/焦点可见性。
  **selftest 20/20**；真机端到端 3 文件 ingest→undo 字节级一致。汇总见 REVIEW-SUMMARY.md。
- ✅ v0.7（2026-11-26）：**磁盘空间 treemap + btop 式系统监视 + 6 套皮肤**。
  磁盘：squarified treemap（面积严格等比）、目录按主导类型着色、下钻/面包屑/类型过滤、
  120k 节点/5s 限额、跳过 14 类噪音目录；只读不删。
  监视：CPU/内存 60 点 sparkline、磁盘/电池环形（GetDiskFreeSpaceExW）、负载变色。
  视觉：新增极光/赛博皮肤，卡片内发光与玻璃分层；修复控制台从不应用 data-theme 的缺陷。
  **selftest 28/28**、disk 单测 3/3；真机 treemap 面积 55.6%/44.4% 与体积一致。
- ✅ v0.8（2026-11-26）：**液态玻璃材质**（参考 nikdelvin/liquid-glass 与 kubai087/glasswork 的技法，
  未引入其代码）。tint/rim light/色散边/bevel/feTurbulence 噪点/指针镜面高光/liquid-drift 动效七层；
  皮肤 6→8，液态玻璃设为默认；玻璃皮肤下按钮与进度条同步玻璃化。
  像素验收：浅色 meanLum 233.2/sd 41.6、深色 158.6/sd 70.9；文字对比 ≈13:1。
  边界：桌面分层窗口无法对壁纸做真实 backdrop 采样，故为「自足玻璃」而非折射实景。
- ✅ v0.9（2026-11-27）：**玻璃边缘折射 + 每核 CPU/网络速率 + 开机自启 + 右键整理 + AI 语义分类 + 归档周报**。
  SVG feDisplacementMap 仅作用于玻璃高光层并支持降级；NtQuerySystemInformation 每核、GetIfEntry 网络速率；
  autostart 插件 + HKCU Run；winreg 右键菜单 + --organize CLI；OpenAI 兼容 API 语义分类（严格 JSON/组名/路径校验）；
  history.jsonl 周报聚合。**selftest 31/31**；AI 单测 4/4；真机网络速率、自启/右键、AI mock、周报均通过。
  竞品对比（含 WinMac/Fences/Nimi Places/DropIt/WinDirStat/btop 等）见 RESEARCH-competitive.md。
- ✅ Native v2（2026-11-28）：Win32 + tiny-skia 单进程原生 Shell、Dock/Search/Control Center、九页设置、WGC worker + wallpaper fallback、全量兼容/回滚/发布门禁。
- ⏳ 后续：年龄/大小规则、天气倒计时、剪贴板历史、更多桌面组件。
- ✅ v0.6（2026-11-26）：**桌面自动归档（opt-in）+ 托盘/全局快捷键 + 资讯雷达**。
  监听改为 `WatchState{baseline,pending}`：基线文件永不自动搬走（初版曾把 354 个历史文件全部搬走，
  已 journal 复原 354/354 并新增 `--undo-all-offline` 救援入口，记录见 PLAN-v0.6.md §4）；
  托盘 5 项 + `Ctrl+Alt+N/H/Z`；雷达支持 RSS/Atom/任意 JSON API、关键词过滤、10–1440 分钟定时、
  radar.json(+.bak) 保留 200 条、可转待办、桌面只读卡片。
  **selftest 26/26**、雷达单测 4/4；真机 357 基线零移动 / 新文件 10s 归位 / HN 真实抓取 10 条。

## 6. 非目标（legacy MVP 明确不做；Native v2 已实现其中 Dock/Control Center）
完整音乐播放器（仅留 now-playing 数据接口）、规则 YAML 可视化编辑器、多用户同步、macOS/Linux。

## 7. 已知边界（说实话的部分）
- ~~WorkerW 嵌入是未公开但十年稳定的机制~~ → **S0 实测结论（2026-11-24）：子窗口路线作废**。
  `SetLayeredWindowAttributes` 对子窗口无效（分层窗口必须是 top-level），挂 Progman/WorkerW 的框会全透明。
  正确架构 = Fences 本尊的做法：**top-level `WS_POPUP | WS_EX_LAYERED | WS_EX_TOOLWINDOW` + `SetWindowPos(HWND_BOTTOM)`**，
  用 2s 定时器兜底（Win+D 会最小化我们 → IsIconic 则 SW_RESTORE + 重新沉底）。已在 spike 上验证：
  清屏后桌面层可见 ✅、普通窗口之上自动沉底 ✅、日志无重挂抖动 ✅。
- **合成黑洞（v0.1 实测，最终定案）**：tauri `transparent:true` 窗口带 `WS_EX_NOREDIRECTIONBITMAP(0x40000)`，
  该样式窗口沉底后完全不参与桌面合成（A/B：PrintWindow 有内容、屏摄/GDI 均无）。
  修复 = 每窗**一次性**去掉 0x40000、补 `WS_EX_LAYERED + LWA_ALPHA(254)`（layer.rs::ensure_layered）；
  **样式只打一次**——每 2s 重写扩展样式 + DWM ACRYLIC backdrop 都会把窗口踢出合成（层层踩坑实录）。
  最终验证（pxcnt.ps1 GDI 读数）：note 区 RGB(199,218,236) < 邻区(209,228,246)，卡片参与合成 ✓。
- Explorer 重启对 top-level 方案天然无父链依赖，Z 序漂移由 2s 钉扎循环兜底。
- 跨权限拖放（从管理员资源管理器拖入）受 UIPI 限制，MVP 不解决，走"框上右键→从此路径导入"兜底。
- 复原的前提是文件仍在本机且未被用户手动删除（C10 报告机制兜底）。
- 待办：M1 用 Tauri 重写窗口层（`windows` crate 调同一组 API，WebView 内容层负责皮肤），真拖放需 `IDropTarget` 桥。
