# Native v2 炫酷精美 × 低内存精修计划

日期：2026-11-30  
基线：当前未提交的 Native v2 工作区（180/180 测试通过）

## 目标

在不提高常驻内存预算的前提下，显著提升液态玻璃质感、层次、动效与交互反馈，并降低重复渲染产生的 CPU/分配峰值。

## 硬约束

- 不修改任务栏，不修改 Explorer 桌面图标。
- 不改变 v0.9 共享数据格式与 journal 语义。
- 默认仍使用 wallpaper frost；WGC 保持 opt-in。
- 不提交、不推送。
- 所有文件操作与安全逻辑不变。

## 切片

### P1 玻璃层缓存与缓冲复用

文件：
- `nestdesk-native/src/render/glass.rs`
- `nestdesk-native/src/render/mod.rs`

改动：
- 为每张卡的玻璃层增加缓存键：背景 generation、卡片 rect、主题、玻璃设置。
- 背景/几何/主题/玻璃设置未变化时复用玻璃层，仅重绘文字与动态内容。
- 指针移动不再重新生成玻璃噪点和遮罩。
- 减少 `glass_card` 内可合并的临时 Pixmap 分配。

验收：
- 相同场景第二次渲染 `glass_builds` 不增加。
- 改变卡片位置/主题/背景 generation 时缓存正确失效。
- 现有玻璃尺寸、圆角裁剪、premultiplied alpha 测试通过。

### P2 指针高光与悬停反馈

文件：
- `nestdesk-native/src/app.rs`
- `nestdesk-native/src/messages.rs`
- `nestdesk-native/src/composition.rs`
- `nestdesk-native/src/render/mod.rs`
- `nestdesk-native/src/ui/widgets.rs`

改动：
- 在 `AppState` 保存各窗口最近指针位置。
- 指针坐标量化到 4px，并对高频 `WM_MOUSEMOVE` 做 30fps 门控。
- 玻璃高光从缓存基底局部叠加，不重建整张玻璃卡。
- 卡片悬停增加边框高光与轻微抬升感；Dock 悬停显示应用名。

验收：
- 指针移动确实改变像素，但玻璃构建次数不增加。
- 指针离开恢复精确基底。
- 无指针事件时空闲 CPU 不上升。

### P3 视觉材质升级

文件：
- `nestdesk-native/src/render/primitives.rs`
- `nestdesk-native/src/render/theme.rs`
- `nestdesk-native/src/render/mod.rs`
- `nestdesk-native/src/ui/overlay.rs`
- `nestdesk-native/src/ui/widgets.rs`
- `nestdesk-native/src/ui/shelf.rs`
- `nestdesk-native/src/ui/settings.rs`

改动：
- 增加渐变圆角矩形、柔和投影、径向光晕、胶囊标签等低开销原语。
- 桌面卡增加顶部高光、层次阴影与更精细的边框。
- Overlay 增加分区背景、选中态光晕和更清晰的导航层次。
- Dock 增加玻璃顶光、运行指示与悬停标签。
- 保持八套皮肤语义与文字对比度。

验收：
- 八套主题仍唯一且颜色角色完整。
- 新原语零尺寸/NaN 安全。
- 截图人工检查无遮挡、无溢出、无对比度回退。

### P4 缓存预算与性能回归

文件：
- `nestdesk-native/src/render/primitives.rs`
- `nestdesk-native/src/render/acceptance.rs`
- `nestdesk-native/tests/perf_budget.rs`
- `nestdesk-native/tests/ui_contract.rs`

改动：
- 文本缓存改为按字节预算淘汰，避免达到条目上限后整体清空。
- 为玻璃缓存增加统计与测试钩子。
- 增加指针移动不重建玻璃、缓存失效、零尺寸绘制等回归测试。
- 更新性能预算测试，确保缓存规模有上限。

验收：
- `cargo test --offline --all-targets` 全绿。
- `cargo clippy --offline --all-targets -- -D warnings` 通过。
- 60 秒真机测量：Private/WS 不高于基线，稳定 CPU 不高于基线。
- 60 分钟 soak 复跑，句柄无单调增长。

## 兼容矩阵

| 场景 | 精修前 | 精修后必须保持 |
|---|---|---|
| v0.9 数据 | 共用 settings/journal/history | 不变 |
| Native 布局 | native-layout.json | 不变 |
| 八套皮肤 | 8 套 | 8 套，名称与配置值不变 |
| WGC | 默认关闭，可 opt-in | 不变 |
| 任务栏 | 不修改 | 不变 |
| 文件安全 | journal/no-overwrite/hash/reparse | 不变 |
| 热键/托盘/右键 | 已实现 | 不变 |
| 低内存预算 | Private <120MB，WS <140MB | 不退化 |

## 实施顺序

1. P1：先落玻璃缓存与统计，单测通过。
2. P2：接入指针状态与局部高光，避免高频全量重绘。
3. P3：在稳定缓存层上做视觉材质升级。
4. P4：补回归测试、clippy、真机测量与 soak。
5. 独立审查 diff，修复发现项后交付。
