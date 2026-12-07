# NestDesk Native v2 全项目断层升级路线图

> 本文是滚动执行计划。按 Phase 顺序推进；每个 Phase 必须独立通过本节兼容矩阵与验收门，未通过不得叠加下一 Phase。仓库已有未提交工作是当前基线，执行时不得 reset、覆盖或提交/推送。

**Goal:** 把 NestDesk 从功能齐全的原生桌面工具升级为能证明安全、资源克制、视觉统一、音乐体验真实、升级回退可靠的 Windows 桌面产品。

**Architecture:** 延续 Rust 单进程 Win32 + tiny-skia + reducer/worker 架构；文件操作继续经 CoreService 和 JSONL journal；捕获、音频分析等实时工作放在独立可取消 worker，UI 只接限频快照。把视觉系统、桌面壳、文件域、系统集成、发布质量作为分离纵切，避免一次性重写。

**Tech Stack:** Rust 2021、Win32 / Windows crate、tiny-skia、serde/JSON、现有 PowerShell 验收脚本；WASAPI loopback 复用现有 `windows` 0.58 绑定，不加入非必要运行时依赖。

**Spec:** `SPEC.md`（兼容与文件安全）、`ARCHITECTURE-v2-native.md`（架构/资源预算）、`RELEASE-v1.0-native.md`（发布验收）、本计划。

## 全局硬约束

- 目标仍为 Windows 11 x64 原生单进程，不增加 WebView2/Electron。
- 不隐藏或改写任务栏，不修改 Explorer 桌面图标/视图键。
- 不改变 v0.9 共享 `settings.json`、`journal.jsonl`、`history.jsonl`、`config.json`、`layout.json` 的 schema 与回滚语义。
- 所有文件移动仍走不覆盖、校验、journal、可逆路径；新 UI 不得直写文件。
- WGC 继续默认关闭、超预算 fallback；任何新实时 worker 必须有明确启动条件、取消和资源预算。
- 所有现有未提交改动均视为用户数据，保留；不提交、不推送、不覆盖既有 v1.0 发行归档。
- 每个用户可见状态必须有明确空态/错误态/禁用态；不以无反馈的空操作伪装成功。

## 当前基线和已知差距

- 已有 Native v2：六张桌面卡、Dock、搜索、控制中心、九页设置、文件归档/复原、查重、treemap、AI 分类、雷达、周报、系统集成。
- 已有验证基线：当前完整回归 220 项通过、0 失败，2 个 PowerShell HTTP 集成用例默认忽略；严格 Clippy/格式通过。现有旧发行包仍是 2026-11-28 基线，不能视为含后续源码改动。
- 已有设计差距：八套主题和原生控件并存，但主题/token/层次仍需统一审计与截图回归。
- 已有媒体差距：Windows GSMTC 元信息和 transport 控制已接入；像素频谱仍是基于播放状态的装饰动画，没有真实振幅数据，也没有独立播放器/播放列表。
- 已有可靠性差距：自动化覆盖很强，但完整多显示器、Explorer 重启、DPI 切换、长时间可见动效、真实音频设备切换仍要补自动化/真机证据。

## 兼容矩阵（所有阶段维持）

| 领域 | 约束 | 必须验证 |
|---|---|---|
| 旧数据 | v0.9 文件和 journal 字节/字段兼容 | `tests/data_compat.rs` 全绿；compat selftest 通过 |
| 文件安全 | no-overwrite、hash-before-delete、reparse 拒绝、事务可复原 | journal safety 与 junction/reparse 回归全绿 |
| 任务栏/Explorer | 不改任务栏，不污染桌面图标 | 禁用 API 扫描 0 findings；taskbar gate 为 true |
| 资源 | Private <120MB、WS <140MB、线程峰值 <=12、闲置 CPU <1% 单核 | Release 测量脚本真实执行，不用旧数据冒充 |
| 窗口 | 96/125/150% DPI、多屏切换、Win+D、全屏暂停 | 原生 HWND 冒烟截图 + 对应几何/消息单测 |
| 媒体 | GSMTC 无会话时禁用；WASAPI 工作跟随播放/可见性 | DSP 单测 + 无设备/设备切换/静音冒烟 |
| 发布 | 不覆盖旧 zip；新版本产物带独立 digest/证据 | 从最终 binary 现场计算 hash；manifest 与归档内容一致 |

---

## Phase 0：证据基线与工作树守护（先做，每轮都跑）

**目标：** 确保每次升级从真实、可复现的当前源码出发，不将旧发布记录混写成当前结果。

**文件：** `README.md`、`RELEASE-v1.0-native.md`、`tools/measure-native.ps1`、新版本独立 `RELEASE-v1.1-native.md`。

**验收：** 记录源码 revision/工作区状态、当前测试数、Strict Clippy、license/forbidden API、release digest、资源数据时间；旧发行文件及其 hash 不变。只要某条测量未运行，就在报告中标“未运行”，不继承旧基线数字。

## Phase 1：真实音乐响应与媒体韧性（本轮首做）

**目标：** 以 WASAPI loopback 获取真实系统输出 PCM，生成有明确语义的像素频谱；没有活动会话、静音、音频设备重启时可正确降级；停止播放/关闭控制中心即停采集。

**文件与职责：**
- `nestdesk-native/src/capture/audio.rs`：WASAPI loopback worker 生命周期、PCM 格式转换、24 频带 Goertzel/Hann 分析、平滑、取消和设备状态。
- `nestdesk-native/src/capture/mod.rs`：导出 audio 子模块。
- `nestdesk-native/src/app.rs`：状态仅持有固定长度 24-band 快照与采集状态，不持有无界样本。
- `nestdesk-native/src/composition.rs`：仅当控制中心可见且 GSMTC playing 时 start；暂停、隐藏、关面板、退出时 stop；只消费最新快照。
- `nestdesk-native/src/ui/overlay.rs`：用真实 band snapshot 绘制像素 bars；设备不可用/等待/静音有明确文案。
- `nestdesk-native` 模块内单测：DSP 使用纯样本输入，硬件采集部分不要求 CI 真实设备。
- `README.md`：区分真实频谱输入、静音和设备不可用状态。

**接口冻结：** `AudioWorker::start() -> AudioWorker`；`AudioWorker::status() -> AudioWorkerStatus`；`AudioWorker::latest() -> Option<AudioSnapshot>`（只返回最新快照）；`AudioWorker::stop(self)`。`AudioSnapshot { bands: [u8; 24], peak: u8, silent: bool }`。PCM 仅在线程内处理，不进入 UI 消息或 reducer 状态。

**验收断言：** 1kHz 测试正弦使有信号 band 高于静音底噪；连续静音窗口输出衰减至零附近；NaN/Inf、未知格式、错误对齐和超大帧被拒绝；每快照固定 24 个 0..255 值；无 GSMTC playing 或控制中心不可见时无音频 worker；设备不可用时状态回落且动画停；设备不可用每 3 秒至多重试一次；Release 线程/内存预算不退化。

**执行记录（2026-11-30）：** 已实现 WASAPI loopback + PCM16/24/32/float 下混 + 24-band Goertzel/Hann 分析；音频状态为 Starting/Running/Unavailable，设备不可用按 3 秒节流重试；UI 消费 latest-only 快照；全目标测试 188 项通过、严格 Clippy 通过。Release 测量（60 秒 warm-up + 30 秒稳定窗口）：exe 1,885,184 bytes、首帧 627ms、Private 66,899,968 bytes、WS 84,561,920 bytes、稳定 CPU 0.1548% 单核、线程峰值 9、handles 无单调增长，8 项预算全部通过。当前机器未提供活动媒体播放与 loopback 真机音频证据，因此真实硬件频谱响应/设备热插拔仍未实机验收；Windows 绑定编译、合成样本 DSP 和无会话 UI 已验证。Release SHA-256 `75c24f474b8702d6b3523a08225efaa4f109c32eb8d0bce2ed80537a178eb970`。

## Phase 2：视觉系统与交互一致性

**目标：** 把八主题、桌面卡、Overlay、Dock、设置页收敛为一套可校验 design tokens 与行为状态。

**文件：** `render/theme.rs`（颜色语义/token）、`render/primitives.rs`（绘制原语及安全边界）、`ui/widgets.rs`、`ui/shelf.rs`、`ui/overlay.rs`、`ui/settings.rs`、`shell/dock.rs`、`render/acceptance.rs`、`tests/ui_contract.rs`、截图工具。

**子切片：** P2.1 八主题色值/对比度表和角色完整性测试；P2.2 focus/hover/pressed/disabled/error/empty states；P2.3 清晰层级和文字截断；P2.4 缓存字节预算与局部重绘统计。

**验收：** 八主题唯一且所有角色都有值；正文/交互文本对比达到 WCAG AA 目标（小字 4.5:1）；键盘焦点可见；缩放到 125/150% 无文字/图标溢出；每页至少一张 golden screenshot 人工审阅；静态无用户动作时无持续动画帧。

**P2 执行记录（2026-12-07）：** 已增加强调色前景 token（按 WCAG 对比度自动选黑/白），统一设置、搜索、预演与确认按钮的 selected/hover/focus 状态；正文/辅助文字与选中面对比度测试覆盖八主题。最终八主题截图位于 `F:/dev-cache/nestdesk-target/theme-gallery-v1.1-release/`，人工审阅无文字/标签裁切；真机 150% DPI 下 Overlay 保持完整 760×560 逻辑布局。

## Phase 3：文件工作流可理解、可预览、可恢复

**目标：** 让首次使用者清楚“将搬哪些文件、放到哪里、如何撤销”，强化事故恢复能力，不改变 journal 格式。

**文件：** `ui/shelf.rs`、`ui/settings.rs`、`app.rs`、`core_service.rs`、`fs_core.rs`、`messages.rs`、`tests/journal_safety.rs`、`tests/ui_reducer.rs`、`README.md`。

**子切片：** P3.1 ingest preview（路径/规则命中/冲突/跳过原因，只读）；P3.2 每批摘要和一键撤销入口；P3.3 长任务进度/取消语义；P3.4 恢复报告将 missing/conflict/权限错误可视呈现。

**P3.1 执行记录（2026-12-01）：** 已完成只读 core 预演、worker 命令、原生预演路由与确认执行闭环。收件箱按钮、文件拖放、URL 拖放、托盘/快捷键入口均走预演；确认后仍调用现有 Ingest/journal，取消/ESC 不触碰文件。每项显示源名、分组、目标、预计字节及碰撞改名/跳过理由；超出 10 行显示其余数量。单测覆盖缺失源、重解析点、同名碰撞、字节统计；worker/UI 集成测试证明预览后源内容、journal 与归档组目录不发生写入。

**本轮验收：** `cargo test --offline --all-targets` 196/196；strict Clippy 和 fmt 通过；禁用 API 0 findings；license/attribution OK；S5 CLI 18/18；Release selftest 15/15、compat selftest 10/10。Release exe 1,885,184 bytes，SHA-256 `fe2ad075ea1fe7f0603a56b940009b1fc2302c7bffe9167819b3869b8e19090e`。预演 UI smoke 截图 `F:/dev-cache/nestdesk-target/ui-ingest-preview.png`（桌面无可预演文件，展示了 0 项空态及禁用确认）。新建 `target` 放在 F 盘生成缓存以避开 E 盘空间告警；旧 release zip 未改。

**P3.1 执行记录（2026-12-01）：** 已完成只读 core 预演、worker 命令、原生预演路由与确认执行闭环。收件箱按钮、文件拖放、URL 拖放、托盘/快捷键入口均走预演；确认后仍调用现有 Ingest/journal，取消/ESC 不触碰文件。每项显示源名、分组、目标、预计字节及碰撞改名/跳过理由；超出 10 行显示其余数量。单测覆盖缺失源、重解析点、同名碰撞、字节统计；worker/UI 集成测试证明预览后源内容、journal 与归档组目录不发生写入。

**P3.1b 网盘交接执行记录（2026-12-01）：** 不捆绑 GeZi-downloader（AGPL-3.0）或调用未文档化私有接口；新增“导入下载”按钮，扫描 `%APPDATA%\\NestDesk\\DownloadStaging`，随后沿用同一只读预演和 journal ingest。GeZi 保持独立安装，由用户将其下载目录指向暂存目录。

**P3.2/P3.4 执行记录（2026-12-07）：** 批次摘要新增字节统计，复原报告新增 `restored_bytes`；事务页显示最近三批与上次复原项数/字节/改名/剩余批次/missing 原因。真机自动验收脚本 `tools/capture-transaction-report.ps1` 在隔离 profile 中制造一批 journal、点击“撤销上批”、切到事务页并输出 `result.json` 与截图，验证源文件恢复、归档文件移除、journal 清空且报告不遮挡列表。修复启动 `Snapshot` 对真实桌面递归扫描占住唯一 worker 的问题，改为顶层预算，撤销/事务命令可及时响应；`auto_watch=false` 时跳过监听基线播种，减少启动开销。

**本轮验收（文件预演基线）：** `cargo test --offline --all-targets` 196/196；strict Clippy 和 fmt 通过；禁用 API 0 findings；license/attribution OK；S5 CLI 18/18；Release selftest 15/15、compat selftest 10/10。该预演版 Release exe SHA-256 `fe2ad075ea1fe7f0603a56b940009b1fc2302c7bffe9167819b3869b8e19090e`。预演 UI smoke 截图 `F:/dev-cache/nestdesk-target/ui-ingest-preview.png`（桌面无样本文件，展示 0 项空态）。旧 v1.0 zip 未修改。


**验收：** 预览不创建目录、不写 journal、不移动；同一输入预览与正式执行分类一致；取消只停止尚未提交的项、已提交项可 journal 复原；每种跳过原因有回归测试；journal 导出/导入兼容测试字节级通过。

## Phase 4：桌面与多屏系统集成

**目标：** 把 Win32 难点变为脚本化兼容证据，降低分辨率/DPI/Explorer 重启导致面板丢失的概率。

**文件：** `window_host.rs`、`native_window.rs`、`ui/layout.rs`、`composition.rs`、`tools/inspect-native-windows.ps1`、`tools/capture-native-window.ps1`、新增 Windows 冒烟测试脚本。

**测试矩阵：** Win+D、Explorer 重启、分辨率变化、主屏切换、125/150% DPI、双屏异向坐标、全屏应用暂停/恢复、拖动超出工作区再恢复。

**验收：** 自动检查每个窗口 HWND 的 owner/style/rect/visibility/Z-order；坐标变更后持久化并恢复到可见区域；任务栏没有被改动；所有真机脚本对失败 exit 1 并落 JSON 证据。

**执行记录（2026-12-07）：** 进程入口即启用 Per-Monitor V2，`--doctor` 在真机 150% DPI 下正确报告 `system_dpi_scale=1.5` 与物理显示器矩形；渲染改为 1:1 物理像素，`Resized` 按 Desktop/Overlay/Dock 路由到对应 renderer。修复 WM_MOUSE lparam 被二次 `ScreenToClient` 导致非原点窗口点击偏移的问题，并加入回归测试。新增 `tools/capture-window-evidence.ps1` 输出三窗口 JSON、截图与任务栏可见性；`tools/inspect-native-windows.ps1` 支持 DPI-aware 物理坐标与 `-Json`。真机为单显示器，双屏负坐标由单测覆盖，未宣称完成实体双屏矩阵。

## Phase 5：发布运维、更新与可诊断性

**目标：** 让绿色包、旧数据备份、故障日志、回退、升级验证成为一条可重复发布链。

**文件：** `main.rs` CLI、`store.rs`、`tools/check-licenses.ps1`、`tools/test-s5-cli.ps1`、`tools/measure-native.ps1`、`RELEASE-v1.1-native.md`、新增 release manifest。

**子切片：** `--doctor` 只读诊断；数据目录备份/校验；结构化匿名本地诊断；每次 release 自动打包许可证/第三方清单/manifest/hash；旧 archive 永不覆写。

**验收：** `--doctor` 不改数据；备份导入后所有共享文件 hash 一致；损坏包拒绝且保留原目录；manifest digest 与现场 hash 一致；发布包可在无开发工具的 Windows 11 机器启动；旧 v1.0 zip SHA 不变；release gate 失败阻断产物标记。

**执行记录（2026-12-07）：** 已新增只读 `--doctor` 与 4 条 CLI 断言，S5 CLI 22/22 通过；测量脚本合成门禁 7/7、Release 资源门禁 8/8 通过。`tools/package-native-release.ps1` 可拒绝覆盖旧产物、自动跑格式/测试/Clippy/安全/许可证/CLI 门禁，默认再跑隔离 profile 资源门禁并把 `measure.json` 打入 manifest，生成独立目录、zip 与 SHA-256。`tools/measure-native.ps1` 使用 probe 实测启动耗时作为 smoke 宽限，修复 90s 测量在产品 timer 到期前被强杀、metrics 缺失的问题；同时校验 `Seconds > WarmupSeconds`，防止稳定窗口被启动阶段污染；首帧使用 5 次独立启动的中位数，降低宿主负载带来的单次噪声；系统指标采样调整为 10s，wallpaper fallback 解码上限降至 1280×720，降低空闲重绘 CPU 与首帧开销。测量与截图脚本统一使用隔离 profile 并关闭 auto_watch/radar，避免验收过程触碰真实桌面或数据。最终包与资源数据见 `RELEASE-v1.1-native.md`。

## 执行顺序与完成定义

1. Phase 0 记录当前基线和工作树。
2. 完成 Phase 1 真实 WASAPI 音频响应；所有 DSP/生命周期单测通过后做真机设备冒烟。
3. 完成 Phase 2 视觉与交互；逐主题截图审查后继续。
4. 完成 Phase 3 文件预览/恢复闭环。
5. 完成 Phase 4 多屏/DPI/Explorer 系统矩阵。
6. 完成 Phase 5 `--doctor`、发布 manifest 与独立包。
7. 每个 Phase 单独实现、复核 diff、运行全量测试/Clippy/安全和资源门禁；不在未验证阶段上叠新变更。

## 首轮现实边界

“断层第一”是竞争目标不是可通过一次承诺保证的事实。本计划用可复现实测、兼容门禁和用户工作流完整度衡量提升；不会把装饰动画称为真实频谱，也不会以旧版本 soak 数据替代新 Release 测量。

## Phase 2–5 完成记录（2026-12-07）

- 210 项测试通过、0 失败，2 个 PowerShell HTTP 集成用例默认忽略；strict Clippy、格式、禁用 API、许可证、S5 CLI 22/22、测量脚本 7/7、Release 资源门禁 8/8 均通过。
- 最终资源：首帧 628ms（5 次启动中位数）、Private 55.9MiB、WS 73.8MiB、CPU 0.311% 单核、稳定线程 8、句柄无单调增长。
- 独立发布包：`release/v1.1-native/` 与 `release/v1.1-native.zip`；zip SHA-256 `d9f338a48834252f6245eb1d5f472f87b4494a409c19a6b4040451d41301ea2f`。旧 v1.0 zip hash 未变。
- 实体双屏、真实音频设备热插拔仍未实机验收；对应边界已在 `RELEASE-v1.1-native.md` 明示。

## 壁纸扩展记录（2026-12-07）

- 设置页新增“切换壁纸 / 自定义壁纸 / 恢复系统壁纸”，内置系统、极光、暮色、流彩、网格五种来源。
- 自定义图片通过 Windows 文件对话框选择，worker 复制到 `%APPDATA%\NestDesk\wallpapers\custom-<sha256>.<ext>`，限制 32MiB 与常见图片扩展名；不修改系统壁纸。
- `WallpaperSettings` 以 serde 默认字段加入 `native-settings.json`，保持 schema v2 兼容；`BackdropCapture` 支持热切换并通知 WGC worker，加载失败回退渐变。
