# NestDesk Native v1.2 测试报告

日期：2026-12-07

## 自动门禁

- `cargo fmt --all -- --check`：通过。
- `cargo test --offline --all-targets -- --test-threads=1`：231 passed / 0 failed；2 个 PowerShell HTTP 集成用例默认忽略。
- `cargo clippy --offline --all-targets -- -D warnings`：通过。
- 禁用 API 扫描：41 个源文件，0 findings。
- 许可证/署名：通过。
- Release `--selftest`：15/15。
- Release `--compat-selftest`：10/10。
- S5 CLI：22/22。

## 本轮回归覆盖

`tests/experience_wave.rs` 共 11 项：

1. 命令面板空查询常用动作、键盘循环、Esc 关闭、托盘入口一致。
2. 动作/应用/文件/归巢/待办/雷达混合分组与无结果。
3. 八主题 × 六预设强调色可读前景对比度。
4. 强调色 HEX 校验、持久化、非法输入不修改设置。
5. 专注模式持久化、动画、隐藏卡片鼠标命中过滤、滚轮命中过滤。
6. 专注切换取消拖拽、淡入完成前隐藏卡片不可命中。
7. 非法 accent JSON 只回退该字段，其他 native 偏好保留。
8. 搜索结果随选择滚动且所有可见行位于 overlay 内。
9. 待办搜索将目标行滚动到首行，命中映射真实索引。
10. 极端 z 序归一化，无整数溢出。
11. 首次启动欢迎页、关闭后重启不再显示、旧配置兼容。

## 独立评审闭环

- 初评：9 findings（1 high）。
- 复评：3 findings。
- 终评：1 finding。
- 最终：0 findings。

主要修复：字段级 accent 容错、托盘搜索刷新、SearchView 滚动、Todo 滚动定位、专注淡入淡出命中、拖拽取消、真实绘制路径对比度、快捷键文案、z 序溢出防护。

## 资源回归闭环

- 首轮 v1.2 测量发现系统壁纸 WIC 在 MTA 下留下 20 个稳定线程，超过 12 线程预算。
- 根因：`app_catalog` 首次 COM 初始化选择 MTA，WIC 解码随后创建持久线程池。
- 修复：实际 WIC 解码器与主线程 COM 初始化统一使用 STA；AppsFolder Shell 枚举移到短生命周期 MTA 工作线程，图标使用 `Arc` 跨线程传递；UI 入口与系统音量操作 defensive 初始化 STA。
- 系统壁纸隔离 profile 实测从 24/20 个线程降至 11 个；程序化壁纸与旧 v1.1 基线均为 11 个线程，未放宽预算。
- 测量脚本写入 `onboarding_done=true`，资源门禁测稳定桌面态；首次欢迎页由截图与回归测试单独覆盖。
