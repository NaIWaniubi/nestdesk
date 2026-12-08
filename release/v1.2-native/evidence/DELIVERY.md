# NestDesk Native v1.2 交付说明

日期：2026-12-07

## 交付内容

- 命令面板 2.0：常用动作、六类分组、键盘/滚轮导航、结果滚动、空态提示。
- 专注模式：快捷键、淡入淡出、隐藏卡片输入隔离、持久化、减少动态效果。
- 强调色工作室：预设、自定义 HEX、恢复默认、可读前景、字段级容错。
- 首次启动欢迎页与真实空态。
- 待办搜索定位与滚动。
- STA COM 初始化修复系统壁纸 WIC 线程池回归；UI 入口显式初始化主线程 STA，AppsFolder 枚举隔离到短生命周期 MTA 线程，稳定线程保持 11。
- 一键启动：`run.bat`。

## 验证摘要

- 全量测试：231 passed / 0 failed。
- Strict Clippy、格式、禁用 API、许可证：通过。
- Release selftest：15/15；compat selftest：10/10；S5 CLI：22/22。
- 独立评审：0 findings。
- 只读 doctor：`ok=true`、`read_only=true`。
- 资源门禁：首帧 609ms、Private 56.1MiB、Working Set 74.8MiB、CPU 0.970% 单核、稳定线程 8，全部通过。

## 产物

- `release/v1.2-native/`
- `release/v1.2-native.zip`
- `release/v1.2-native.zip.sha256`
- `RELEASE-v1.2-native.md`
- `.swarm/TEST_REPORT.md`
- `.swarm/SMOKE_REPORT.md`

## 使用

```powershell
.\run.bat
```

快捷键：

- `Ctrl+Alt+F`：命令面板
- `Ctrl+Alt+Shift+F`：专注模式
- `Ctrl+Alt+N`：收取桌面预演
- `Ctrl+Alt+H`：显示/隐藏桌面卡片
- `Ctrl+Alt+Z`：撤销上批

## 发布状态

- 本地修改与发布包已完成。
- 尚未提交或推送；需要用户明确授权后执行。
