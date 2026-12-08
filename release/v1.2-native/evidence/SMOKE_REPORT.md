# NestDesk Native v1.2 冒烟报告

日期：2026-12-07 · 平台：Windows 11 22631 x64 · DPI：1.5 · 显示器：2560×1528

## 验证方式

- Release 构建与隔离 `%APPDATA%` profile。
- 产品内置 `--screenshot` / `--screenshot-after-ms` / `--smoke-exit-after-ms` 渲染路径。
- reducer、命中、持久化与对比度由自动化回归覆盖。
- 当前自绘窗口不暴露 Windows UIA 树，因此未宣称完成人工目视点击矩阵。

## 证据清单

- `.swarm/smoke/shots/welcome.png`：首次启动欢迎页。
- `.swarm/smoke/shots/search.png`：命令面板空查询常用动作与分组。
- `.swarm/smoke/shots/settings.png`：设置页与外观入口。
- `.swarm/smoke/shots/focus.png`：专注模式仅保留收件箱/时钟，自定义强调色生效。
- `.swarm/smoke/doctor-profile/`：只读 doctor 隔离 profile。

## 结果

- 欢迎页截图已人工审阅：标题、三步说明、快捷键与按钮均完整可见。
- 命令面板截图已人工审阅：空查询显示 10 个常用动作，当前范围与键盘提示可见。
- 设置截图已人工审阅：九页导航、桌面操作与壁纸控件可见。
- 专注截图已人工审阅：仅收件箱与时钟保留，自定义粉色强调色生效。
- 欢迎页关闭/重启、命令面板键盘/滚轮/Enter/Esc、专注命中过滤/持久化、强调色 HEX/对比度/字段回退均由回归测试覆盖。
- `--doctor`：`ok=true`、`read_only=true`。
- 独立评审：0 findings。
- 资源探针：系统壁纸与程序化壁纸均为 11 个稳定线程；WIC 主线程 STA、AppsFolder 短生命周期 MTA worker 的回归已修复。
