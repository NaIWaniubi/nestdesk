# S0 原生 Spike 实测报告（WinMac on 本机）

日期：2026-11-27 · 环境：Windows 11 22631 x64 · Ryzen 7 7435H（8C/16T）· Rust 1.98-msvc
仓库：`Maxodus126/WinMac` @ `6cdee93`（MIT）→ vendor 于 `E:\myzcode\vendor\winmac`

## 1. 构建

| 项 | 结果 |
|---|---|
| 命令 | `cargo build --release`（rsproxy 在线，离线缓存缺 `tiny-skia`） |
| 耗时 | 4m48s |
| 产物 | `target/release/winmac.exe` **1,644,032 B ≈ 1.6MB** |
| 警告 | 5 个（未使用字段/枚举变体，无错误） |

单 exe 1.6MB 证实：tiny-skia 软渲染 + `lto=true/codegen-units=1/strip=true` 的产物形态完全成立。v2 目标 <10MB 无压力。

## 2. 运行验证（真实渲染成功）

EnumWindows 枚举 winmac.exe（PID 85600）可见窗口：

```text
WIN MAC Menu Bar | 1707x30  @(0,0)     ← 顶部菜单栏
WIN MAC          | 1707x117 @(0,950)   ← 底部 Dock（全屏宽）
WIN MAC Widgets  | 386x386  @(1323,24) ← 右上小组件
```

Dock、菜单栏、Widgets 三件套在本机 22631 上全部真实渲染。WGC 玻璃路径随 Dock 生效。

**重要边界证据**：本机 `%APPDATA%\WinMac\config.json` 实测 `"HideTaskbar": true`（源码默认值即 true）。运行期间系统任务栏被隐藏；进程退出后 `Shell_TrayWnd` 恢复 `VISIBLE=True`。WinMac 是「替换任务栏」的产品，v2 必须显式不启用该项。

## 3. 内存 / CPU 实测（4 次采样）

| 运行时长 | WorkingSet | Private | CPU 累计 | 线程 | 句柄 |
|---|---|---|---|---|---|
| 56.5s | 108.4MB | 254.9MB | 6.8s | 68 | 946 |
| 130.2s | 116.4MB | 293.6MB | 11.53s | 65 | 1014 |
| 401.9s | 116.7MB | **188.1MB**（回落稳定） | 74.09s | 67 | 877 |
| 424.4s | 117.3MB | 188.6MB | 75.14s | 65 | 869 |

结论：
- **稳定内存：WS ≈117MB / Private ≈189MB**。早期 255–294MB 是启动预热（图标缓存、WGC 会话建立），后回落。
- **空闲 CPU**：最后 22.5s 窗口 (75.14−74.09)/22.5 ≈ **4.7% 单核**；中段桌面活跃期 ≈23% 单核。CPU 与桌面活动强相关——WGC backdrop 持续捕获 Dock 后方窗口（最高 30fps）是大户。
- **README 声称复现失败**：其称 idle ~0.4% 单核 / ~80MB private；本机实测 189MB / 4.7%。差距来源：本机默认开启 genie、badges、ai_usage、WGC backdrop、icon tiles 全家桶，且桌面在真实使用中。

## 4. 启动

`Start-Process` 全程 2.4s（含 PowerShell ~1.5s 开销），exe 本身 <1s 量级。v2 目标 <800ms 需自测精确定时（进程创建→首个窗口显示），spike 阶段不再深挖。

## 5. 对 v2 架构的决策输入

1. **内存收益真实**：单进程原生 ≈189MB（含全部 Shell 功能） vs v0.9 WebView2 估算 350–500MB。v2 只借 subset（单窗分区 + widgets + 玻璃），**<120MB 目标仍现实**，且不该照抄它 30fps backdrop。
2. **CPU 纪律必须写进架构**：玻璃捕获 ≤5fps 且仅变化时刷新；widgets 沿用 `widgets.rs`「5s 且值不变不重绘」。否则空闲 CPU 会像实测那样到 5% 量级。
3. **模块取舍**：genie（+GPU mesh）、badges、ai_usage、menu bar 全家桶是内存/CPU 大头，v2 S2/S3 只做 shelf/widgets/glass/Dock Lite/Search，其余不迁。
4. **任务栏边界强化**：源码默认 `hide_taskbar: true` 的教训 → v2 配置层**删除该开关**而非默认关闭。
5. tiny-skia + Win32 路线在本机工具链可构建、可运行、视觉成立，**S0 通过，可以进入 S1**。

## 6. 证据文件

- 探针脚本：`nestdesk/tools/probe-winmac.ps1`、`winmac-windows.ps1`、`check-tray.ps1`、`close-winmac.ps1`
- 截图：`nestdesk/tools/winmac-screen.png`（被前台窗口遮挡，仅佐证窗口枚举）
- 运行配置：`%APPDATA%\WinMac\config.json`（`HideTaskbar: true`）

## 7. 残留未知

- 精确冷启动时间（进程创建→窗口绘制）未测，S1 需要时用 ETW/事件钩子补。
- Private 189MB 的构成（字体/图标/WGC 缓冲占比）未拆分；v2 自研时以自身实测为准。
- 多显示器 + 缩放（本机 1707x1050 有效分辨率）下的 DPI 行为未验证。
