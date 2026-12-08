# 归巢 NestDesk

Windows 桌面分区收纳 + 改装小组件 + **一键复原**（Native v2 当前版本，legacy v0.9 见下文）

## Native v2（当前版本，2026-12-07）

- **单进程原生 Shell**：Win32 layered windows + tiny-skia，无 WebView2/Electron；Desktop、Dock、Overlay 三个 HWND。
- **完整原生交互**：六张桌面卡、Dock Lite、命令面板 2.0、文本输入、Control Center、九页设置、托盘与全局快捷键。
- **命令面板 2.0**：空查询直接给出常用动作；应用、桌面文件、归巢、待办与雷达分组显示，支持方向键/滚轮选择、Enter 执行、Esc 关闭；超长结果随选择滚动并显示当前范围，无结果时提供清空/关闭提示。
- **专注模式**：`Ctrl+Alt+Shift+F` 一键淡出非必要卡片，只保留收件箱与时钟；动画期间隐藏卡片停止命中，退出后恢复原布局，偏好持久化且尊重“减少动态效果”。
- **文件安全核心**：沿用 v0.9 的 JSONL journal、no-overwrite、copy→SHA-256→delete、跨进程锁、监听基线保护、二次确认全部复原。
- **原生功能页**：规则/YAML、事务批次勾选复原、SHA-256 查重、squarify treemap、AI 分类确认、近 7 天周报、雷达定时调度。
- **系统集成**：`Ctrl+Alt+N/H/Z/F`、`Ctrl+Alt+Shift+F` 专注模式、HKCU 自启、Explorer 右键「整理到归巢」、全屏自动暂停；永不修改任务栏。
- **媒体与真实像素频谱**：控制中心显示 Windows 当前媒体会话曲名/艺人，支持上一首、播放/暂停、下一首；播放时通过 WASAPI loopback 分析系统输出 PCM 并渲染 24 频带像素柱，暂停或关闭控制中心后停止采集。无播放会话时按钮禁用；扬声器/格式不可用时显示降级状态。频谱采集只在可见控制中心且媒体会话播放中启动。
- **文件归档预演**：收件箱按钮、文件/URL 拖入和托盘收取都会先显示逐项计划（分类、目标路径、预计大小、重名改名或跳过原因）；预览不移动、不创建归档目录、不写 journal。确认后才调用原事务归档，取消/ESC 不改文件。
- **视觉与交互一致性**：八主题统一选中/hover/focus 前景色，强调色上自动选择黑/白文字；设置、搜索、预演与确认按钮使用同一套状态 token。八主题正文、辅助文字和选中面对比度有自动门禁。
- **强调色工作室**：六组预设与自定义 6 位 HEX 即时应用到桌面卡、Dock、Overlay、选中态与焦点环；Dock、待办按钮和 treemap 等真实绘制路径分别计算可读前景，非法颜色只回退该字段，不丢失其他偏好。
- **首次启动与空态**：新安装显示可关闭的欢迎页，旧配置缺字段时不会突然强制引导；收件箱、设置与搜索空态给出真实下一步，不展示假数据。
- **事务复原报告**：事务页显示每批字节数、最近三批摘要，以及上次复原项数、字节、改名数、剩余批次和 missing/conflict 原因；收件箱保留“撤销上批/全部复原”入口。
- **DPI 与输入可靠性**：进程入口即启用 Per-Monitor V2，`--doctor` 报告真实系统 DPI 与物理显示器矩形；软件渲染保持 1:1 物理像素，避免 150% 缩放时裁切。鼠标消息不再重复做 `ScreenToClient`，窗口不在 `(0,0)` 时点击/悬停仍准确。
- **只读诊断**：`nestdesk-native.exe --doctor` 输出数据目录、共享文件、journal 行数、设置解析、显示器与 DPI；不创建、修复或轮转任何数据文件。
- **网盘下载交接**：独立安装 [GeZi-downloader](https://github.com/huaotem-bot/GeZi-downloader)，在 GeZi 设置下载目录为 `%APPDATA%\\NestDesk\\DownloadStaging`；下载完成后点击收件箱“导入下载”，先预演再确认，归档继续可一键复原。NestDesk 不捆绑 GeZi，也不链接其 AGPL 代码；仅通过普通目录交换文件。
- **壁纸切换与自定义**：设置页内置“系统 / 极光 / 暮色 / 流彩 / 网格”五种壁纸；支持通过 Windows 文件对话框选择 PNG/JPEG/BMP/WebP/TIFF，自定义图片会复制到 `%APPDATA%\NestDesk\wallpapers` 内容寻址存储，最多 32MiB，损坏或缺失时自动回退渐变，不修改系统壁纸。
- **玻璃**：卡片尺寸局部合成 + 1/4 分辨率背景模糊缓存；wallpaper fallback 解码上限 1280×720，降低首帧开销。WGC live capture 已实现为独立 worker，但本机实测会额外创建约 30 个系统线程并超过 120MB，因此默认使用 wallpaper frost；需要真背景时设置 `NESTDESK_ENABLE_WGC=1`，超过 12 线程会自动降级。

### 运行

```powershell
.\run.bat
# 或直接运行
nestdesk-native/target/release/nestdesk-native.exe --ui
nestdesk-native/target/release/nestdesk-native.exe --doctor
nestdesk-native/target/release/nestdesk-native.exe --compat-selftest
nestdesk-native/target/release/nestdesk-native.exe --export-bundle . --data-dir "$env:APPDATA\NestDesk"
```

### 当前代码资源验收（Windows 11 22631，2026-12-07；90s warm-up + 30s stable window）

| 指标 | 实测 | 预算 |
|---|---:|---:|
| release exe | 1.92 MB | <10 MB |
| 首帧 | 609 ms（5 次启动中位数） | <800 ms |
| 稳定 Private Bytes | 56.1 MiB | <120 MB |
| 稳定 Working Set | 74.8 MiB | <140 MB |
| 稳定空闲 CPU | 0.970% 单核 | <1% |
| 稳定线程峰值 | 8 | <=12 |
| 句柄 | 无单调增长（120s 窗口） | 60min 无单调增长 |

验证：当前源码 `cargo test --offline --all-targets -- --test-threads=1` **231 通过 / 0 失败 / 2 个 PowerShell HTTP 集成用例默认忽略**；`cargo clippy --offline --all-targets -- -D warnings` 与 `cargo fmt --all -- --check` 通过。文件安全、兼容性与旧 release 门禁记录见 `RELEASE-v1.0-native.md`，Phase 2–5 基线证据见 `RELEASE-v1.1-native.md`，本轮体验升级证据见 `RELEASE-v1.2-native.md`。本次 WASAPI loopback 已通过 Windows API 编译和合成样本 DSP 测试；当前环境没有活动播放会话，真实硬件音频响应尚未采集验证。

---

## v0.9 及以前（legacy，供参考）

## v0.9 新增：边缘折射 + 每核/网络 + 自启/右键 + AI 分类/周报

- **玻璃边缘折射**：新增 SVG `feImage` + `feDisplacementMap` 位移图，只作用于玻璃高光层；
  Chromium/WebView2 自动启用，其它内核静默降级。实测 computed filter = `url("#liquid-edge")`。
- **每核 CPU + 网络速率**：`NtQuerySystemInformation` 读取 16 个逻辑核；`GetIfEntry` 按时间差算上下行。
  实测 LAN 下载约 0.6 MB/s、上传约 36 MB/s。Sysmon 新增每核热力条和网络双 sparkline。
- **开机自启**：控制台「更多」开关，写 HKCU Run；实测开启→读取→关闭→读取状态正确。
- **资源管理器右键「整理到归巢」**：文件/文件夹右键调用 `nestdesk.exe --organize "%1"`，无 GUI 归档后弹结果；
  实测注册→读取→卸载幂等。菜单可在控制台随时移除。
- **AI 语义分类**：OpenAI 兼容 `/chat/completions`，只发送文件名；严格 JSON 解析 + 组名清洗 + 路径白名单；
  本地 mock 服务端到端返回「测试材料」建议成功。密钥仅存本机，不写日志。
- **归档周报**：独立 `history.jsonl` 记录 archive/download/dup/undo；近 7 天归档数/字节/Top 分组/复原数/重复清理节省；
  实测 1 个 16KB 文件归档→复原后周报两项均为 1。支持导出 Markdown。
- **selftest 31/31**（新增 AI 指定分组+周报、OpenAI 解析、每核/网络数据面）。

### 与 WIN MAC 的全面对比
见 [RESEARCH-competitive.md](RESEARCH-competitive.md)。WIN MAC 是 MIT 的 macOS 风格 Dock/menu bar，强在真实 WGC 玻璃与 Shell 体验；
NestDesk 强在真实文件归档、事务复原、自动监听、查重、treemap、雷达、AI 分类和周报。两者互补而非直接替代。

## v0.8 新增：液态玻璃材质（Liquid Glass）

参考开源实现（只借技法不抄码）：
- **nikdelvin/liquid-glass** — iOS 26 Liquid Glass 复刻：位移折射 + 色散（chromatic aberration）
- **kubai087/glasswork** — 可拆解的玻璃材质：tint / blur / rim light / bevel / noise 分层参数化

NestDesk 的实现（桌面分层窗口无法对壁纸做真实 backdrop 采样，故做「自足玻璃」）：
| 层 | 做法 |
|---|---|
| 基底 tint | 双径向 + 线性渐变，浅色 `glass` / 深色 `glassdark` 两套，含青/品红双色散倾向 |
| rim light | 顶部 1px 纯白高光 + 底部弱反光 |
| 色散边 | 左右各 1px 青 / 品红内阴影（chromatic aberration 的低成本近似） |
| bevel | 46px 内发光 + 外投影，制造厚度 |
| 噪点 | 内联 SVG `feTurbulence`（fractalNoise）生成玻璃颗粒，`mix-blend-mode: overlay` |
| 指针高光 | 指针位置写入 `--mx/--my`，径向高光跟随（实测 `::after` opacity 0.16） |
| 液态动效 | `liquid-drift` 14s 缓慢漂移焦散；`prefers-reduced-motion` 自动关闭 |

- 皮肤 6 → **8 套**，液态玻璃为**默认皮肤**（`theme_get` 缺省 = glass）
- 玻璃皮肤下按钮/徽章/进度条/折叠组同步玻璃化（半透明 + 内高光 + 10px 背景模糊）
- 像素验收：浅色玻璃 控制台 meanLum **233.2** / 亮度标准差 **41.6** / 37 色桶；
  深色玻璃 meanLum **158.6** / sd **70.9** / 84 色桶（层次与颗粒均非纯色块）
- 文字对比：浅色玻璃 #0c1a26 on ~233 亮度 ≈ 13:1，远超 WCAG AA

## v0.7 新增：磁盘空间可视化 + 炫酷系统监视 + 6 套皮肤

### 磁盘空间（WinDirStat 范式，控制台「空间」tab）
- **squarified treemap**：矩形面积严格等于文件/目录大小（实测 7.1MB→55.6%、5.7MB→44.4%）
- 目录按**主导文件类型**着色（不再所有目录同色），文件按扩展名着色，20+ 类配色
- 点击任意目录**下钻**，面包屑逐级返回；悬停显示完整路径/大小/占比
- 按类型图例可点选过滤；磁盘容量条（所有盘符 used/total/%）
- 扫描限额：120k 节点 / 5s 软上限，超限标记「已截断」；自动跳过
  `node_modules/.git/target/dist/.venv/__pycache__` 等 14 类噪音目录
- 实测：项目目录 135 文件/1.1MB/235ms（跳过 4 个噪音目录）；桌面 2.56GB/5623 文件 5s 截断
- **只读分析，从不删除/移动任何文件**

### 系统监视（btop/bottom 范式）
- CPU / 内存各一条 **60 点时序 sparkline**（2s 采样 = 2 分钟趋势，渐变填充 + 发光描边）
- 数值按负载变色（>60% 琥珀、>85% 红）
- **磁盘环形图**（GetDiskFreeSpaceExW，64 位、支持 >2TB）+ **电池环形**（充电中/插电/低电三色）
- 实测真实读数：CPU 31%、内存 27.5GB/87%、C: 93%、充电中 69%

### 视觉升级
- 皮肤 4 → **6 套**：新增「极光 Aurora」（青绿→紫径向渐变）与「赛博 Cyber」（品红霓虹）
- 卡片加内发光 + 顶部高光玻璃分层；主题切换 0.45s 渐变
- 修复：控制台窗口此前从不应用 `data-theme`（所有主题变量为 undefined），现已全局应用

## v0.6 新增：桌面监听 + 托盘快捷键 + 资讯雷达

### 桌面自动归档（opt-in，默认关）
控制台「更多」→ 勾选「开启监听」。**只搬开启之后新出现的文件**：
开启那一刻桌面上的所有文件被记为基线，永不自动搬走；新文件需连续两轮（约 10s）指纹一致才搬；
`.crdownload/.part/.tmp` 等下载中临时文件与隐藏文件一律跳过。同样过 journal，可一键复原。
实测：357 个基线文件零移动，新建文件 10s 内自动进格，undo 后字节级归位。

> 事故与修复记录见 `PLAN-v0.6.md` §4：初版把首轮快照当基线，曾在开启后把 354 个历史文件全部搬走，
> 已用 journal 复原 354/354（missing=0），并新增 `--undo-all-offline` 纯命令行救援入口防复发。

### 托盘 + 全局快捷键
托盘菜单：⚡ 收取桌面 / ↩ 复原上批 / ⏸ 暂停面板 / ⚙ 打开控制台 / ✕ 退出。
全局快捷键：`Ctrl+Alt+N` 收取桌面 · `Ctrl+Alt+H` 显隐全部面板 · `Ctrl+Alt+Z` 复原上批。
「暂停面板」会隐藏 6 个桌面面板并停止钉扎（全屏游戏/演示场景），恢复后位置与透明度不变。

### 资讯雷达（自接 API 定时收资讯）
控制台「雷达」tab：
- **源**：任意 RSS/Atom URL，或任意 JSON API（自动识别数组位置与 `title|name|headline`、
  `link|url|html_url`、`summary|description` 字段名）；内置 HN 头条 / GitHub 趋势 / 阮一峰周刊 / 少数派
- **关键词过滤**：任一命中即收（空 = 全收）
- **定时抓取**：10–1440 分钟可调，后台线程执行；结果落 `radar.json`（+.bak 自愈），保留最近 200 条，按 link 去重
- **消费**：每条可「→ 待办」一条条转成 todo；桌面「📡 资讯雷达」卡片显示最新 6 条（只读权限）

实测：真实抓取 Hacker News 10 条；重复抓取 +0（去重生效）；关键词 `rust/ai` 过滤后无关项 0。

## 归档与复原（v0.5 起）

文件拖进收纳框 → 自动按类型归档到 `~/Nest/收件箱/<类别>/`，每一次移动都记进事务日志；
任何时候点「复原上批 / 全部复原 / 勾选批次复原」，文件按原路放回原位（字节级，可验）。
**浏览器链接拖进收纳框直接下载归档**（DeskBox 多来源范式）；下载条目复原 = 撤销下载（不误报 missing）。
桌面层组件：时钟（农历·生肖，Glance 思路）/ 系统监视 / 便利贴 / **待办**，4 套皮肤，
窗口位置自动记忆（layout.json + .bak，损坏自愈，屏外坐标自动拉回可见区）。
跨卷搬运走 copy→SHA-256 校验→删源（DeskBox verify-commit 模式）；**哈希不可得即拒绝搬运，绝不无校验删源**。
收纳框内文件**双击打开、右键定位所在文件夹**。

## v0.5：五视角审查 80 条 → P0/P1 已修
原始报告 `REVIEW-feature.md`（20）/ `REVIEW-win32.md`（10）/ `REVIEW-data.md`（11）/ `REVIEW-arch.md`（24）/ `REVIEW-perf.md`（15），汇总 `REVIEW-SUMMARY.md`。

- **数据安全**：`move_any` 校验失败或源不可哈希一律 abort 且保留源；目录跨卷逐文件哈希比对；
  `save_url` 120s 硬超时 + kill + 清 `.part` + 建目标目录；journal 改 tmp→bak→原子替换（失败回滚）；
  journal 读改写与 append 互斥；查重改流式 64KB 哈希（原整文件读入内存）；`_` 前缀误跳收窄为 `_重复待清理`。
- **YAML 往返**：`- name:` + `exts:` 与导出自洽，**导出→导入严格互逆**；组名禁 `/ \ : ..` 与控制字符（防目录注入）。
- **窗口层**：`SW_SHOWNOACTIVATE` 替代 `SW_RESTORE`（Win+D 后不再抢焦点）；死 HWND 条目自动清理；
  屏外/负坐标钳制；控制台纳入几何记忆；alpha/Z 序**只在变化时下发**（原每 2s 无谓重合成）。
- **最小权限**：`build.rs` 声明 AppManifest，6 窗口拆 6 份 capability——收纳框不能调 `music_open`/`dup_archive`/`settings_save`。实测 22 项授权矩阵全通过。
- **体验**：透明度滑块即时预览 + 独立保存；事务批次可展开文件清单；桌面勾选列表超 120 项可「显示全部」；
  `user-select:text` 恢复文本可复制；`focus-visible` 键盘可达；night/mist 对比度提到 WCAG AA；CSP 收敛到 `script-src 'self'`。
- **selftest 20/20**（v0.5 时；v0.6 扩到 26/26），自清临时目录，panic 也输出 JSON。

## 音乐（S-E：Folia 进程托管，非抄码）
控制台「更多」标签 → 填 Folia 路径（github.com/chthollyphile/folia-major）或其他播放器 exe → 「▶ 打开音乐」。
Folia 为 AGPL-3.0，NestDesk 未引入其源码；宿主关系=进程级托管。
注：Folia 官方仓库在 github.com/chthollyphile/folia-major（用户提供的 cht-hollyphile 拼写会 404）。

文件拖进收纳框 → 自动按类型归档到 `~/Nest/收件箱/<类别>/`，每一次移动都记进事务日志；
任何时候点「复原上批 / 全部复原 / 勾选批次复原」，文件按原路放回原位（字节级，可验）。
桌面层小组件：时钟 / 系统监视(CPU·内存·电池) / 便利贴，4 套皮肤（◐ 循环切换），
窗口位置自动记忆（layout.json + .bak 双备份）。

## 控制台（第五个窗口「归巢 · 控制台」）
五个标签页：
1. **桌面**：散落文件勾选表 + 每行推荐归类列 → 一键收取勾选项；
2. **归纳**：归纳文件夹增删改（兜底格不可删）+ ✨智能推荐方案（扩展名分布分析）
   + 应用推荐 + organize 兼容 YAML 导入导出；
3. **事务**：journal 批次列表 + 勾选批量回滚；
4. **查重**（融合 Czkawka）：收件箱递归 SHA-256 查重，勾选组归档非最新版到
   `_重复待清理/` —— **同样过 journal，随时一键复原**，省空间又零风险；
5. **更多**：四面板透明度滑块（30–255，≤2 秒生效）+ 皮肤切换。
设置持久化 `%APPDATA%\NestDesk\settings.json`（+.bak）。
实测：自定义分组走真桌面 354 文件链路（43 入「论文」格 + 311 兜底 → 全复原）；
alpha=60 经 GetLayeredWindowAttributes 回读验证 =60。

## 架构一句话
所有面板都是 top-level `WS_POPUP|LAYERED|TOOLWINDOW` 窗口 + `HWND_BOTTOM` 沉底 +
2 秒钉扎循环（Win+D/最小化自动回魂）——即 Fences 的同款窗口层；
文件操作全部过 journal（JSONL），复原=逆序回放，从不动真图标、从不清注册表。

## Native v2 开发运行（当前）
```bash
cd nestdesk-native
cargo run --offline -- --ui
cargo test --offline --all-targets -- --test-threads=1
cargo clippy --offline --all-targets -- -D warnings
cargo build --offline --release
```

### 验收与证据脚本

所有 GUI 验收脚本使用独立 `%APPDATA%` profile，并写入 `auto_watch=false`、`radar.enabled=false`，不会移动真实桌面文件或抓取真实雷达源。

```powershell
tools/test-s5-cli.ps1 -Exe F:\dev-cache\nestdesk-target\release\nestdesk-native.exe -SkipBuild
tools/capture-theme-gallery.ps1 -Exe F:\dev-cache\nestdesk-target\release\nestdesk-native.exe -OutDir F:\dev-cache\nestdesk-target\theme-gallery
tools/capture-transaction-report.ps1 -Exe F:\dev-cache\nestdesk-target\release\nestdesk-native.exe -OutDir F:\dev-cache\nestdesk-target\transaction-report
tools/capture-window-evidence.ps1 -Exe F:\dev-cache\nestdesk-target\release\nestdesk-native.exe -OutDir F:\dev-cache\nestdesk-target\window-evidence
tools/measure-native.ps1 -Exe F:\dev-cache\nestdesk-target\release\nestdesk-native.exe -Seconds 120 -WarmupSeconds 90 -Out F:\dev-cache\nestdesk-target\measure.json
tools/package-native-release.ps1 -Version v1.1-native
```

## Legacy v0.9 开发运行（参考）
```bash
cd nestdesk-app
npm install            # 国内镜像：见 .npmrc（npmmirror）；cargo 走 rsproxy（~/.cargo/config.toml）
npm run tauri dev      # 开发模式，四个桌面面板直接出现
npm run tauri build    # 发布 exe
```

## 自检（不碰真实桌面，纯 temp 目录，跑完自清）
```bash
# Native v2
cargo run --offline --release --manifest-path nestdesk-native/Cargo.toml -- --selftest
cargo run --offline --release --manifest-path nestdesk-native/Cargo.toml -- --compat-selftest

# Legacy v0.9
cargo run --bin nestdesk-app --manifest-path nestdesk-app/src-tauri/Cargo.toml -- --selftest
```
Native v2 的 `--selftest` 覆盖归档/复原/周报/查重/监听/AI/分组/settings 兼容；`--compat-selftest` 覆盖 bundle、损坏恢复、legacy layout 只读迁移与注册表开关恢复。
Legacy 31 项断言覆盖批量归档、7 类扩展名分类、跨批同名冲突、missing 报告、全部复原字节级一致、幂等复原、智能推荐、批次复原、查重归档、URL 撤销、YAML 往返、监听基线、雷达解析、磁盘扫描与盘符容量。

## 救援入口（事故急救，不启 GUI）
```bash
cargo run --bin nestdesk-app --manifest-path src-tauri/Cargo.toml -- --undo-all-offline
```
只读 journal 并全部复原，输出 JSON 证据（restored/missing/desktop_after/inbox_after）。
用于批量误搬后 GUI 不方便启动的场景；实测 354/354 复原、missing=0。

## 真实桌面全链路演示（需显式确认，会移动真实桌面文件）
```bash
NESTDESK_DEMO=1 cargo run --bin nestdesk-app --manifest-path src-tauri/Cargo.toml -- --demo
```
实测记录：355 个散落文件 → 7 分类格 → undo_all 355/355 全复原，missing=0。
（未设 `NESTDESK_DEMO=1` 时 `--demo` 拒绝执行并以退出码 2 结束；release 构建默认不含测试入口，需 `--features harness`。）
环境变量 `NESTDESK_NOPIN=1` 可关闭桌面层钉扎（调试用）。

## 目录
- `run.bat` — Windows 一键启动（优先 release 构建，其次 v1.2 发布包）
- `DELIVERY.md` — 本轮交付摘要与产物索引
- `nestdesk-native/src/` — Native v2：`app.rs` reducer、`window_host.rs` Win32 宿主、`render/` tiny-skia、`capture/` WGC、`shell/` Dock/搜索/托盘、`ui/` 九页设置
- `nestdesk-native/tests/` — 数据兼容、journal 安全、性能预算、UI reducer/契约、core worker
- `release/v1.0-native/` — 绿色发布目录（exe + LICENSE + NOTICE + THIRD-PARTY + THIRD_PARTY_LICENSES/）
- `release/v1.1-native/` — Phase 2–5 基线绿色发布目录（含 manifest.json 与 measure.json；zip 与 SHA-256 独立存放）；当前源码额外包含壁纸切换/自定义扩展
- `release/v1.2-native/` — 命令面板 2.0、专注模式、强调色工作室与首次启动引导发布目录（含 manifest.json 与 measure.json）
- `spike/` — S0 桌面层可行性验证（零依赖裸 Win32 FFI，结论见上级 SPEC.md §7）
- `nestdesk-app/src-tauri/src/layer.rs` — 桌面层 & 系统信息 FFI（零第三方依赖）
- `nestdesk-app/src-tauri/src/fs_core.rs` — 归档/分类/journal/复原核心（纯 fs，可独立测试）
- `nestdesk-app/src-tauri/src/lib.rs` — Tauri 命令 + 布局持久化 + 钉扎线程 + selftest
- `nestdesk-app/src/App.tsx` — 四面板单入口（按 window label 路由）
- `../SPEC.md` — 规格：兼容矩阵 C1–C12 / 验收断言 A1–A10 / 阶段切片

## 已知边界
- 从「以管理员身份运行」的资源管理器拖入会被 Windows UIPI 拦（用「⚡收取桌面」兜底）
- OneDrive 云端占位文件（文件未落地）会被跳过——journal 机制保证这类操作永远不会丢文件
- 复原依赖文件未被你自己手动删除/挪走；缺失项会在界面明示而不是假装成功
- 自定义壁纸保存在本机 `%APPDATA%\NestDesk\wallpapers`，不随现有 bundle 导出/导入迁移；迁移后请重新选择图片。
- 两个 PowerShell HTTP 集成用例在部分 Windows 主机上会因系统 HTTP 栈/代理行为超时，默认标记 `ignore`；纯 Rust 响应大小/UTF-8 限制回归始终运行。需要时可执行 `cargo test --offline --lib -- --ignored --nocapture` 显式复测。
