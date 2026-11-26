# NestDesk v0.9 规划：玻璃折射 + 硬件监控 + 系统集成 + 智能归档

日期：2026-11-26 · 基线 v0.8（92bf9b1）

## 1. 功能切片与验收

### S1 液态玻璃边缘折射
- 在玻璃皮肤中新增 SVG `feImage` + `feDisplacementMap` 生成的位移图，作用于卡片背景层
- 位移只发生在圆角边缘（中心 0、边缘 6–10px），模拟透镜边缘弯折
- Chromium/WebView2 支持；检测 `CSS.supports('filter', 'url(#id)')`，不支持则静默降级为 v0.8 玻璃
- 性能：滤镜仅静态背景层，不作用于文字；`prefers-reduced-motion` 关闭
- 验收：DOM 中存在 filter 定义且 computed filter 非 none；截图边缘有色散/弯折；帧率无明显下降

### S2 每核 CPU + 网络速率
- Rust：`NtQuerySystemInformation(SystemProcessorPerformanceInformation)` 获取每核 idle/kernel/user
- Rust：`GetIfTable2` 获取各网卡累计字节数，按时间差算上下行速率；过滤 loopback/down
- SysInfo 增 `cores: Vec<f32>`、`net_down: u64`、`net_up: u64`（B/s）
- UI：每核迷你热力条 + 网络上下行 sparkline + 实时 MB/s
- 验收：cores 数量等于逻辑处理器数且 0..1；网络速率非负、有流量时 >0；无网卡时返回 0 不崩

### S3 开机自启
- 使用 `tauri-plugin-autostart`（本地缓存可用）
- 设置项 `autostart: bool`，命令 `autostart_get/set`
- 验收：开启后 HKCU Run 值存在且指向当前 exe；关闭后删除；重启应用状态保持

### S4 资源管理器右键「整理到归巢」
- 安装/卸载 HKCU `Software\\Classes\\Directory\\shell\\NestDeskOrganize` 与 `*\\shell\\...`
- 命令：`context_get/set`；右键调用 `<exe> --organize "%1"`（多选逐次触发）
- CLI `--organize` 不启 GUI，按扩展名归档选中文件/文件夹并写 journal，完成后用 MessageBox 显示结果
- 验收：注册表值存在；对测试文件执行右键命令后文件进正确格且可 undo；卸载后键消失

### S5 AI 语义分类 + 归档周报
- AI 配置：`base_url`、`api_key`、`model`（OpenAI 兼容 `/chat/completions`）
- `ai_classify`：把桌面文件名清单发给模型，返回 `{name, group}` 建议；严格 JSON 解析 + 组名清洗
- 用户确认后按建议归档（仍走 journal，可复原）；API key 仅存本机 settings.json，不写日志
- `weekly_report`：从 journal 聚合近 7 天：归档数、字节、Top 分组、重复清理节省、复原数
- UI：控制台新增「AI」与「周报」tab
- 验收：无 key 时按钮禁用并提示；模拟 API 响应可正确分类；周报数字与 journal 一致

## 2. 非目标
- 不做本地大模型推理（仅 OpenAI 兼容 API）
- 不修改系统图标/桌面视图（与 v0 架构一致）
- 右键菜单不覆盖系统已有项，只新增一项
