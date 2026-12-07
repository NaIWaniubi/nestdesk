# NestDesk Native v1.1 发布验收

日期：2026-12-07 · 平台：Windows 11 22631 x64 · 产物：`release/v1.1-native/`

## 1. 本版范围

- Phase 2：八主题选中/hover/focus 状态统一，强调色前景自动满足 WCAG 对比度；八主题截图人工审阅。
- Phase 3：只读归档预演、GeZi 下载暂存交接、批次字节摘要、结构化复原报告；修复启动 Snapshot 占住唯一 worker 导致撤销/事务排队的问题。
- Phase 4：进程入口 Per-Monitor V2、真实 DPI/显示器诊断、1:1 物理像素渲染、Resized 按窗口路由、鼠标客户区坐标修复、多屏几何回归。
- Phase 5：只读 `--doctor`、S5 CLI 22 项、隔离 profile 资源测量、独立 manifest/zip/SHA-256 打包链；系统指标采样调整为 10s，wallpaper fallback 解码上限降至 1280×720，降低空闲重绘与首帧开销。

## 2. 自动门禁

| 门禁 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo test --offline --all-targets -- --test-threads=1` | 210 通过 / 0 失败 / 2 个 PowerShell HTTP 集成用例默认忽略 |
| `cargo clippy --offline --all-targets -- -D warnings` | 通过 |
| Release `--selftest` | 15/15 |
| Release `--compat-selftest` | 10/10 |
| S5 CLI | 22/22 |
| 测量脚本合成门禁 | 7/7 |
| 禁用 API 扫描 | 0 findings |
| 许可证/署名 | 通过，18 个派生文件均有 MIT/署名记录 |
| `--doctor` | `ok=true`、`read_only=true`、真实 DPI 1.5、物理显示器 2560×1528 |
| 资源门禁 | 8/8；90s warm-up + 30s stable；首帧为 5 次独立启动中位数；见 `release/v1.1-native/measure.json` |

两个默认忽略的用例需要可用的 Windows PowerShell HTTP 栈，可用以下命令显式复测；纯 Rust 响应大小/UTF-8 限制回归始终运行：

```powershell
cargo test --offline --lib -- --ignored --nocapture
```

## 3. 资源门禁

| 指标 | 实测 | 预算 |
|---|---:|---:|
| release exe | 1.86 MB | <10 MB |
| 首帧 | 628 ms（5 次独立启动中位数） | <800 ms |
| 稳定 Private Bytes | 55.9 MiB | <120 MB |
| 稳定 Working Set | 73.8 MiB | <140 MB |
| 稳定空闲 CPU | 0.311% 单核 | <1% |
| 稳定线程峰值 | 8 | <=12 |
| 句柄 | 无单调增长 | 60min 无单调增长 |

## 4. 真机证据

- 八主题截图：`F:/dev-cache/nestdesk-target/theme-gallery-v1.1-release/`
- 事务复原报告：`F:/dev-cache/nestdesk-target/transaction-report-v1.1-release/`
- 三窗口/任务栏证据：`F:/dev-cache/nestdesk-target/window-evidence-v1.1/`
- 资源测量：`release/v1.1-native/measure.json`（打包门禁现场复测；开发缓存副本 `F:/dev-cache/nestdesk-target/measure-v1.1-final-wallpaper.json`）
- 旧包保护：`release/v1.0-native.zip` SHA-256 仍为 `451cb9a50a5f513b3bb6e173cf076f2d35e599cb9dadb6c4d443918ca3e2de1b`

## 5. 已知边界

- 真机只有一台 2560×1528、150% DPI 显示器；双屏负坐标/主屏恢复由单测覆盖，未宣称完成实体双屏矩阵。
- 当前环境没有活动媒体播放会话，WASAPI 真机音频响应/设备热插拔仍未实机验收。
- 测量与截图脚本使用隔离 `%APPDATA%`，并关闭 `auto_watch` 与 radar；最终测量前后真实 profile 文件 hash 一致。
- 早期一次资源测量曾使用真实 profile，触发 `radar.json` 自动轮转并保留 `radar.json.bak`；未自动回滚以免覆盖新数据。后续脚本已全部修正为隔离 profile。

## 6. 产物校验

最终 exe、zip 与 manifest 的 SHA-256 在打包后回填至本节及 `release/v1.1-native/manifest.json`。

当前 Release exe：1,947,136 bytes，SHA-256 `60d5b3f7cdf5183ed4811e7667b0eea5d9e15c8d79231740f9a97a043237ca50`。

- `release/v1.1-native.zip` SHA-256：`d9f338a48834252f6245eb1d5f472f87b4494a409c19a6b4040451d41301ea2f`
- `manifest.json` 列出 9 个文件，逐文件 SHA-256 已复验一致。
- 打包后 exe 再次通过 `--selftest` 15/15 与 `--doctor`（`ok=true`、`read_only=true`、DPI 1.5）。
- 旧 `release/v1.0-native.zip` SHA-256 未变：`451cb9a50a5f513b3bb6e173cf076f2d35e599cb9dadb6c4d443918ca3e2de1b`。
