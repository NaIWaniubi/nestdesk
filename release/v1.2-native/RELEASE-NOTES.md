# NestDesk Native v1.2 发布验收

日期：2026-12-07 · 平台：Windows 11 22631 x64 · 产物：`release/v1.2-native/`

## 1. 本版范围

- 命令面板 2.0：空查询常用动作、六类结果分组、键盘/滚轮导航、随选择滚动、可见范围提示、明确空态。
- 专注模式：`Ctrl+Alt+Shift+F`、淡入淡出、隐藏卡片停止鼠标/滚轮命中、拖拽取消、持久化、减少动态效果适配。
- 强调色工作室：六组预设、自定义 HEX、恢复默认、真实绘制路径可读前景、非法颜色字段级回退。
- 首次启动：新安装欢迎页、可关闭、旧配置兼容、真实空态、不展示假数据。
- 待办搜索定位：目标待办卡置顶、目标行滚动到首行、真实索引命中保持一致。
- 资源回归修复：系统壁纸 WIC 与首次 COM 初始化统一使用 STA，避免 MTA 解码线程池；资源测量使用完成引导后的稳定桌面态。

## 2. 自动门禁

| 门禁 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo test --offline --all-targets -- --test-threads=1` | 231 通过 / 0 失败 / 2 个 PowerShell HTTP 集成用例默认忽略 |
| `cargo clippy --offline --all-targets -- -D warnings` | 通过 |
| 独立代码评审 | 0 findings |
| Release `--selftest` | 15/15 |
| Release `--compat-selftest` | 10/10 |
| S5 CLI | 22/22 |
| 禁用 API 扫描 | 0 findings |
| 许可证/署名 | 通过 |
| `--doctor` | `ok=true`、`read_only=true`、真实 DPI 1.5、物理显示器 2560×1528 |

## 3. 真机与渲染证据

- 欢迎页、命令面板、专注模式截图：`.swarm/smoke/shots/`
- 隔离 profile：`.swarm/smoke/welcome/`、`.swarm/smoke/search/`、`.swarm/smoke/focus/`
- 当前环境为单台 2560×1528、150% DPI 显示器；实体双屏与真实音频设备矩阵不在本轮范围。
- 自绘窗口不暴露 Windows UIA 树，交互正确性由 reducer/命中回归测试覆盖，视觉证据由产品内置渲染截图路径生成。

## 4. 资源门禁

| 指标 | 实测 | 预算 |
|---|---:|---:|
| release exe | 1.92 MB（2,010,624 bytes） | <10 MB |
| 首帧 | 609 ms（5 次独立启动中位数） | <800 ms |
| 稳定 Private Bytes | 56.1 MiB | <120 MB |
| 稳定 Working Set | 74.8 MiB | <140 MB |
| 稳定空闲 CPU | 0.970% 单核 | <1% |
| 稳定线程峰值 | 8 | <=12 |
| 句柄 | 无单调增长 | 60min 无单调增长 |

测量使用隔离 profile、`auto_watch=false`、`onboarding_done=true` 的稳定桌面态；首次欢迎页另由截图与回归测试覆盖。

## 5. 已知边界

- 真实全局快捷键注册已通过 Windows API 编译与映射单测；当前自动化环境无法通过 UIA 观察自绘窗口，未宣称完成人工目视点击矩阵。
- 两个默认忽略用例需要可用的 Windows PowerShell HTTP 栈；纯 Rust 响应大小/UTF-8 限制回归始终运行。
- 旧 `release/v1.0-native.zip` 与 `release/v1.1-native.zip` 不覆盖、不改写。

## 6. 产物校验

Release exe：2,010,624 bytes，SHA-256 `cc037054a958d8a2b2e81578cba2794dc53f6ef3094b93e705eca7f0eebae418`。

- zip SHA-256 见 `release/v1.2-native.zip.sha256`。
- `manifest.json` 列出包内全部文件（含 `evidence/` 截图与测试报告）的逐文件 SHA-256。
