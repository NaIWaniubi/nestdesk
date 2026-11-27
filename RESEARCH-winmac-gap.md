# WIN MAC → NestDesk 详细差距与可实施清单

> 基于 WIN MAC 真实源码（`Maxodus126/WinMac`，MIT）与 NestDesk v0.9（c7f7ff7）逐模块对比。
> 目标不是“抄一个 WIN MAC”，而是把其中能增强 NestDesk 的能力按风险/收益拆开。

## 1. 一句话定位差异

- **WIN MAC**：替代/增强 Windows Shell（任务栏、menu bar、Dock、Spotlight、Control Center、窗口切换、genie）。
- **NestDesk**：桌面文件收纳与事务复原平台（分区、自动归档、journal、查重、treemap、雷达、AI 分类、周报）。
- 因此：**WIN MAC 的 Shell 功能不是 NestDesk 的必选项**；值得融合的是“玻璃材质、桌面组件、全局唤起、系统控制、动画反馈、性能策略”。

## 2. 逐模块详细对比

| # | WIN MAC 模块/源码 | 它具体做了什么 | NestDesk 现状 | 可做什么 | 建议 |
|---|---|---|---|---|---|
| 1 | `backdrop.rs` 16.7KB | WGC 捕获 Dock 后方窗口，GPU 纹理回读，边缘透镜弯折，最多 30fps | SVG feDisplacementMap 自足玻璃，无真实背景采样 | **真背景玻璃**：捕获桌面/壁纸或底层窗口，做模糊+色散+边缘位移 | P0，但要解决自捕获反馈 |
| 2 | `gfx.rs` / `tile.rs` | tiny-skia 软件渲染、squircle、shadow、glass、字体 | WebView2/CSS 渲染 | 可借 tiny-skia 做独立原生覆盖层；不必全量替换 | P2，仅重特效时 |
| 3 | `dock.rs` 94.9KB | cosine 放大、bounce、running dots、badge、拖拽排序、auto-hide、AppBar | 无 Dock | **Dock Lite**：底部常用应用/收纳格入口，cosine 放大，点击打开 | P1，独立新窗口，不隐藏任务栏 |
| 4 | `menubar.rs` / `flyout.rs` | macOS menu bar、flyout 面板、时钟、Wi-Fi、电池、托盘宿主 | 无 menu bar | **顶部状态条**：时间/CPU/内存/网络/雷达摘要，可隐藏 | P1，但会占屏幕空间 |
| 5 | `spotlight.rs` | Alt+Space 玻璃胶囊，应用优先+网页搜索，实时长高 | 无全局搜索 | **NestDesk Search**：搜桌面/Nest/应用/规则/雷达条目 | P0，复用现有文件索引和 `open_path` |
| 6 | `switcher.rs` | macOS Alt+Tab、图标面板、Esc/Q/H、quick tap | Windows 原生 Alt+Tab | 可做“NestDesk 窗口 switcher”，但会拦截系统热键 | P2，非核心 |
| 7 | `launchpad.rs` | Shell AppsFolder 枚举、搜索、分页、图标缓存 | 无 | **应用启动器**：枚举 AppsFolder，图标网格，搜索启动 | P1，可与 Spotlight 合并 |
| 8 | `fly_cc.rs` | Wi-Fi/蓝牙/深色模式/电源模式/亮度/音量/now-playing | 只有系统监视和音乐外开 | **控制中心**：音量/亮度/电源/媒体/雷达开关 | P1，做精简版 |
| 9 | `fly_battery.rs` / `power.rs` | 电池健康、cycles、CPU RAPL、GPU NVML | 只有电量/充电 | 可加电池健康、CPU package power（NVML 仅 NVIDIA） | P2 |
| 10 | `genie.rs` / `genie_gpu.rs` | 窗口最小化 genie 动画，128-row mesh，CPU/GPU 两套 | 无 | **窗口 genie**：技术炫但侵入性强，需要低级鼠标钩子 | P2，最后做 |
| 11 | `widgets.rs` 41KB | 2×2 时钟/日期/电池/系统表，5s 且值不变不重绘 | 6 个独立窗口+雷达卡片 | 可合并为“桌面组件中心”，统一布局和重绘调度 | P1，体验收益高 |
| 12 | `ai_usage.rs` | 读 Claude Code/Codex 本地日志，token/限额/速率，7 天事件 | 有 AI 分类，无 usage | **AI 用量卡**：读本地日志，显示 5h/周限额、tok/s | P1，用户本身是 AI 重度用户 |
| 13 | `update.rs` | GitHub release 检查、SHA256 校验、下载安装重启 | 无 | 自更新可后置；先做版本检查 | P2 |
| 14 | `badges.rs` | 标题 `(N)` + Action Center toast → 未读角标 | 无 | 可做“待办/雷达未读角标” | P2 |
| 15 | `taskbar.rs` | 隐藏/恢复 Windows 任务栏 | 不碰任务栏 | **不建议做**：破坏性大，与 NestDesk 哲学冲突 | 不做 |
| 16 | `shell.rs` | 窗口枚举、AppUserModelID、Shell 启动 | 只有 `explorer.exe open_path` | 可补应用枚举、窗口列表、AUMID 启动 | P1，Spotlight/Dock 的基础 |

## 3. 最值得做的三件（按收益/风险）

### 3.1 真背景液态玻璃（P0）
**WIN MAC 做法**：`Windows.Graphics.Capture` 捕获每个下层窗口 → D3D11 纹理 → tiny-skia 读回 → 边缘透镜弯折。

**NestDesk 的难点**：
- 当前卡片是桌面层透明窗口；如果捕获整个显示器，会把**自己**捕进去，形成反馈循环。
- 不能直接照搬 `backdrop.rs` 的“捕获下层窗口”，因为我们的卡片往往就在最底层。

**可行方案**：
1. 捕获 **Progman/WorkerW 桌面窗口**或当前壁纸，而不是整个 monitor；
2. 或捕获 monitor 后，用卡片矩形把自己的区域挖掉（需要额外一次合成）；
3. 低频刷新（1–5fps），卡片移动/壁纸变化时才重算；
4. 用 SVG/DOM 或 Canvas 做模糊+色散+位移。

**验收**：卡片下方是真实壁纸/桌面内容；无自捕获反馈；CPU 占用 < 2%；关闭特效时回退 v0.8 玻璃。

### 3.2 NestDesk Search / Spotlight（P0）
**可借鉴**：WIN MAC `spotlight.rs` 的胶囊动画、应用优先排序、键盘导航。

**NestDesk 特色**：不只搜应用，还搜：
- 桌面散落文件
- Nest 收件箱全部文件
- 自定义分组/规则
- 资讯雷达条目
- 待办

**实现**：
- 全局快捷键 `Ctrl+Alt+Space` 或 `Alt+Space`
- 后端建立轻量索引（文件名/路径/类型/时间）
- 结果分组：应用 / 文件 / 归档 / 雷达 / 待办
- Enter 打开，Ctrl+Enter 定位，Alt+Enter 归档到指定格

**验收**：输入 2 字符出结果；1000 文件搜索 < 50ms；键盘全程可操作。

### 3.3 AI 用量卡（P1）
**直接借鉴** `ai_usage.rs` 的本地日志读取策略：
- Claude Code：`%USERPROFILE%\.claude\projects\**\*.jsonl`
- Codex：`%USERPROFILE%\.codex\sessions\**\*.jsonl`
- 按文件字节偏移增量读取；按 message.id 去重；只保留 7 天

**NestDesk 可做成**：桌面「AI 用量」卡片 + 控制台详情：
- 今日 token、5h/周限额、tok/s
- Claude/Codex 双来源
- 与 AI 分类共用模型配置

**验收**：只读本地日志、无遥测；重复日志不重复计数；无日志时显示“未检测到”。

## 4. 可以做但非核心

| 功能 | 收益 | 风险 | 建议 |
|---|---|---|---|
| Dock Lite | 高（全局入口、动画） | 中（新窗口、Z 序、DPI） | 做，不隐藏任务栏 |
| 顶部状态条 | 中 | 中（占屏、与全屏冲突） | 做可隐藏版 |
| Control Center 精简版 | 高（音量/亮度/媒体） | 中（WinRT/权限） | 做 |
| Launchpad | 中 | 低（Spotlight 可覆盖） | 合并进 Search |
| genie minimize | 炫技 | 高（低级钩子、动画、崩溃风险） | 最后做 |
| macOS Alt+Tab | 中 | 高（拦截系统热键） | 不做，或仅 NestDesk 窗口 |
| 隐藏任务栏 | 低 | 很高（系统侵入、崩溃恢复） | 不做 |
| 自更新 | 中 | 中（签名/回滚） | 后置 |

## 5. 不动的架构边界
- 不隐藏/替换任务栏。
- 不修改真桌面图标或 Explorer 视图键。
- 所有文件操作仍走 journal。
- 新 Dock/Search/Control Center 都是**独立可选窗口**，核心收纳框不依赖它们。
- 借 WIN MAC 代码时保留 MIT 许可与署名；当前 NestDesk 仓库仍需选择自己的 LICENSE。

## 6. 推荐路线

### v1.0「桌面管家」
1. 真背景玻璃（WGC/壁纸捕获）
2. NestDesk Search（Spotlight）
3. AI 用量卡
4. Control Center 精简版

### v1.1「桌面 Shell Lite」
1. Dock Lite（cosine 放大、常用应用、收纳格入口）
2. 顶部状态条（可隐藏）
3. Launchpad 合并进 Search
4. genie minimize（可选开关）

### v1.2「性能与发布」
1. 多 WebView 合并/按需创建，降低内存
2. 自更新 + 签名
3. 明确 LICENSE
4. 安装包与卸载清理（右键菜单、自启、数据导出）
