//! Native settings workspace. Drawing and hit-testing share one control list so
//! every visible button is actionable and remains keyboard-independent.

use crate::app::{accent_hex, next_accent, AppState, CardRect, SettingsTab, ThemeId};
use crate::overlay_ui::OverlayAction;
use crate::render::primitives::{Font, Ui};
use crate::render::theme::Palette;
use crate::ui::layout::point_in_rect;

const BODY_X: f32 = 28.0;
const BODY_Y: f32 = 158.0;
const BODY_W: f32 = 704.0;
const BODY_H: f32 = 346.0;

struct Control {
    rect: CardRect,
    action: OverlayAction,
    label: String,
    selected: bool,
}

pub fn draw_settings(ui: &mut Ui, state: &AppState, palette: &Palette) {
    ui.text("设置", 28.0, 22.0, font(22, 600), rgb(palette.text));
    let tabs = [
        SettingsTab::Desktop,
        SettingsTab::Rules,
        SettingsTab::Transactions,
        SettingsTab::Duplicates,
        SettingsTab::Radar,
        SettingsTab::Space,
        SettingsTab::Ai,
        SettingsTab::Weekly,
        SettingsTab::More,
    ];
    for (index, tab) in tabs.iter().enumerate() {
        let rect = CardRect {
            x: 28.0 + (index % 5) as f32 * 142.0,
            y: 66.0 + (index / 5) as f32 * 38.0,
            width: 132.0,
            height: 30.0,
        };
        let active = *tab == state.ui.settings_tab;
        let hovered = state
            .overlay_pointer
            .is_some_and(|point| point_in_rect(point, rect));
        let selected_text = if active {
            crate::render::theme::accent_text(palette)
        } else {
            rgb(palette.text)
        };
        ui.rrect(
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            8.0,
            if active {
                palette.accent
            } else if hovered {
                (palette.accent.0, palette.accent.1, palette.accent.2, 34)
            } else {
                palette.shelf
            },
        );
        if active || hovered {
            ui.stroke_rrect(
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                8.0,
                1.0,
                palette.accent,
            );
        }
        ui.text(
            tab_name(*tab),
            rect.x + 10.0,
            rect.y + 8.0,
            font(10, 600),
            selected_text,
        );
    }

    let body = CardRect {
        x: BODY_X,
        y: BODY_Y,
        width: BODY_W,
        height: BODY_H,
    };
    ui.rrect(body.x, body.y, body.width, body.height, 14.0, palette.shelf);
    ui.stroke_rrect(
        body.x,
        body.y,
        body.width,
        body.height,
        14.0,
        1.0,
        palette.border,
    );
    ui.text(
        tab_name(state.ui.settings_tab),
        body.x + 18.0,
        body.y + 14.0,
        font(14, 600),
        rgb(palette.text),
    );
    ui.text(
        &summary(state),
        body.x + 18.0,
        body.y + 38.0,
        font(10, 400),
        rgb(palette.muted),
    );

    if state.ui.settings_tab == SettingsTab::Space {
        if let Some(scan) = &state.disk_scan {
            draw_treemap(ui, scan, palette);
        }
    }

    for control in controls(state) {
        let hovered = state
            .overlay_pointer
            .is_some_and(|point| point_in_rect(point, control.rect));
        let selected_text = if control.selected {
            crate::render::theme::accent_text(palette)
        } else {
            rgb(palette.text)
        };
        ui.rrect(
            control.rect.x,
            control.rect.y,
            control.rect.width,
            control.rect.height,
            8.0,
            if control.selected {
                palette.accent
            } else if hovered {
                (palette.accent.0, palette.accent.1, palette.accent.2, 34)
            } else {
                palette.card
            },
        );
        ui.stroke_rrect(
            control.rect.x,
            control.rect.y,
            control.rect.width,
            control.rect.height,
            8.0,
            1.0,
            if control.selected || hovered {
                palette.accent
            } else {
                palette.border
            },
        );
        ui.text(
            &control.label,
            control.rect.x + 12.0,
            control.rect.y + 9.0,
            font(10, 600),
            selected_text,
        );
    }
    draw_details(ui, state, palette);
    ui.text("Esc 关闭", 28.0, 514.0, font(11, 400), rgb(palette.muted));
}

pub fn action_at(state: &AppState, point: (f32, f32)) -> Option<OverlayAction> {
    let tabs = [
        SettingsTab::Desktop,
        SettingsTab::Rules,
        SettingsTab::Transactions,
        SettingsTab::Duplicates,
        SettingsTab::Radar,
        SettingsTab::Space,
        SettingsTab::Ai,
        SettingsTab::Weekly,
        SettingsTab::More,
    ];
    for (index, tab) in tabs.iter().enumerate() {
        let rect = CardRect {
            x: 28.0 + (index % 5) as f32 * 142.0,
            y: 66.0 + (index / 5) as f32 * 38.0,
            width: 132.0,
            height: 30.0,
        };
        if point_in_rect(point, rect) {
            return Some(OverlayAction::SettingsTab(*tab));
        }
    }
    if state.ui.settings_tab == SettingsTab::Space {
        if let Some(scan) = &state.disk_scan {
            for (rect, path) in treemap_rects(scan) {
                if point_in_rect(point, rect) {
                    return Some(OverlayAction::DrillDisk(path));
                }
            }
        }
    }
    controls(state)
        .into_iter()
        .find(|control| point_in_rect(point, control.rect))
        .map(|control| control.action)
}

fn push_control(
    out: &mut Vec<Control>,
    y: &mut f32,
    action: OverlayAction,
    label: impl Into<String>,
    selected: bool,
) {
    out.push(Control {
        rect: CardRect {
            x: BODY_X + 18.0,
            y: *y,
            width: BODY_W - 36.0,
            height: 30.0,
        },
        action,
        label: label.into(),
        selected,
    });
    *y += 36.0;
}

fn controls(state: &AppState) -> Vec<Control> {
    let mut out = Vec::new();
    let mut y = BODY_Y + 66.0;
    macro_rules! push {
        ($action:expr, $label:expr, $selected:expr $(,)?) => {
            push_control(&mut out, &mut y, $action, $label, $selected)
        };
    }

    match state.ui.settings_tab {
        SettingsTab::Desktop => {
            push!(OverlayAction::CollectDesktop, "收取桌面", false);
            push!(OverlayAction::UndoLast, "撤销上批", false);
            push!(OverlayAction::UndoAll, "全部复原（二次确认）", false);
            push!(
                OverlayAction::CycleTheme,
                format!("切换皮肤：{}", theme_name(state.theme)),
                false,
            );
            push!(
                OverlayAction::CycleWallpaper,
                format!("切换壁纸：{}", state.native.wallpaper.display_name()),
                false,
            );
            push!(OverlayAction::PickWallpaper, "自定义壁纸…", false);
            push!(OverlayAction::ResetWallpaper, "恢复系统壁纸", false);
        }
        SettingsTab::Rules => {
            push!(OverlayAction::SuggestPlan, "扫描扩展名并推荐分组", false);
            if state.suggest_plan.is_some() {
                push!(OverlayAction::ApplyPlan, "应用推荐分组", false);
            }
            push!(
                OverlayAction::AddRuleGroup,
                "新增分组（组名: 扩展名…）",
                false
            );
            push!(OverlayAction::ExportYaml, "导出规则 YAML", false);
            push!(OverlayAction::ImportYaml, "导入规则 YAML…", false);
        }
        SettingsTab::Transactions => {
            push!(OverlayAction::RefreshBatches, "刷新事务批次", false);
            push!(
                OverlayAction::UndoSelectedBatches,
                format!("复原选中批次（{}）", state.selected_batches.len()),
                false,
            );
            for batch in state.batches.iter().take(3) {
                let selected = state.selected_batches.contains(&batch.batch);
                push!(
                    OverlayAction::ToggleBatch(batch.batch.clone()),
                    format!(
                        "{} {} · {} 项 · {} · {} 组",
                        if selected { "[x]" } else { "[ ]" },
                        short_batch(&batch.batch),
                        batch.count,
                        fmt_bytes(batch.bytes),
                        batch.groups.len()
                    ),
                    selected,
                );
            }
        }
        SettingsTab::Duplicates => {
            push!(OverlayAction::RefreshDuplicates, "SHA-256 查重", false);
            push!(
                OverlayAction::ArchiveSelectedDuplicates,
                format!("归档选中重复（{}）", state.selected_duplicates.len()),
                false,
            );
            push!(
                OverlayAction::ToggleKeepNewest,
                format!("保留最新：{}", if state.keep_newest { "是" } else { "否" }),
                state.keep_newest,
            );
            for set in state.duplicates.iter().take(4) {
                let selected = state.selected_duplicates.contains(&set.sha);
                push!(
                    OverlayAction::ToggleDuplicate(set.sha.clone()),
                    format!(
                        "{} {} · {} 份 · 可省 {}",
                        if selected { "[x]" } else { "[ ]" },
                        &set.sha[..set.sha.len().min(10)],
                        set.count,
                        fmt_bytes(set.wasted)
                    ),
                    selected,
                );
            }
        }
        SettingsTab::Radar => {
            push!(OverlayAction::RefreshRadar, "立即抓取资讯", false);
            push!(
                OverlayAction::AddRadarFeed,
                "新增 RSS/Atom/JSON 来源",
                false
            );
            push!(
                OverlayAction::RadarIntervalDown,
                format!("抓取间隔：{} 分钟（-）", state.settings.radar.interval_min),
                false,
            );
            push!(
                OverlayAction::RadarIntervalUp,
                format!("抓取间隔：{} 分钟（+）", state.settings.radar.interval_min),
                false,
            );
        }
        SettingsTab::Space => {
            push!(OverlayAction::ScanDisk, "扫描 C:\\（只读）", false);
        }
        SettingsTab::Ai => {
            push!(OverlayAction::ClassifyAi, "分析桌面文件（仅文件名）", false);
            push!(OverlayAction::EditAiBaseUrl, "修改 API 地址", false);
            push!(OverlayAction::EditAiModel, "修改模型名称", false);
            push!(
                OverlayAction::ApplyAi,
                format!("应用 AI 建议（{}）", state.ai_suggestions.len()),
                false,
            );
        }
        SettingsTab::Weekly => {
            push!(OverlayAction::RefreshWeekly, "刷新近 7 天周报", false);
            push!(OverlayAction::ExportWeekly, "导出 Markdown 周报", false);
        }
        SettingsTab::More => {
            push!(
                OverlayAction::ToggleAutostart,
                format!("开机自启：{}", on_off(state.autostart)),
                state.autostart,
            );
            push!(
                OverlayAction::ToggleContextMenu,
                format!("右键整理到归巢：{}", on_off(state.context_menu)),
                state.context_menu,
            );
            push!(
                OverlayAction::ToggleWatch,
                format!("自动监听：{}", on_off(state.settings.auto_watch)),
                state.settings.auto_watch,
            );
            push!(
                OverlayAction::ToggleFocus,
                format!("专注模式：{}", on_off(state.native.focus_mode)),
                state.native.focus_mode,
            );
            let next = next_accent(state.native.accent);
            push!(
                OverlayAction::CycleAccent,
                format!(
                    "强调色：{} → {}",
                    accent_hex(state.native.accent),
                    accent_hex(next)
                ),
                false,
            );
            push!(
                OverlayAction::EditAccent,
                format!(
                    "自定义强调色：{}（点击输入 HEX）",
                    accent_hex(state.native.accent)
                ),
                false,
            );
            push!(OverlayAction::ResetAccent, "恢复主题默认强调色", false);
            push!(OverlayAction::LaunchLegacy, "启动 legacy 版", false);
        }
    }
    out
}

fn draw_details(ui: &mut Ui, state: &AppState, palette: &Palette) {
    match state.ui.settings_tab {
        SettingsTab::Transactions => {
            if let Some(report) = state.last_undo_report.as_ref() {
                ui.text(
                    &format!(
                        "上次复原：{} 项 · {} · 改名 {} · 剩余 {} 批",
                        report.restored,
                        fmt_bytes(report.restored_bytes),
                        report.renamed,
                        report.batches_left
                    ),
                    BODY_X + 18.0,
                    BODY_Y + 258.0,
                    font(10, 600),
                    rgb(palette.text),
                );
                if report.missing.is_empty() {
                    ui.text(
                        "所有已提交条目均已处理，无缺失或冲突。",
                        BODY_X + 18.0,
                        BODY_Y + 282.0,
                        font(9, 400),
                        rgb(palette.muted),
                    );
                } else {
                    ui.text(
                        &format!("需检查 {} 项：", report.missing.len()),
                        BODY_X + 18.0,
                        BODY_Y + 282.0,
                        font(9, 600),
                        rgb((255, 194, 108, 255)),
                    );
                    for (index, reason) in report.missing.iter().take(3).enumerate() {
                        ui.text(
                            &ellipsis(reason, 76),
                            BODY_X + 18.0,
                            BODY_Y + 302.0 + index as f32 * 20.0,
                            font(8, 400),
                            rgb(palette.muted),
                        );
                    }
                }
            } else {
                ui.text(
                    "尚无复原记录。勾选批次后点击“复原选中批次”。",
                    BODY_X + 18.0,
                    BODY_Y + 258.0,
                    font(9, 400),
                    rgb(palette.muted),
                );
            }
        }
        SettingsTab::Rules => {
            for (index, group) in state.settings.groups.iter().take(4).enumerate() {
                ui.text(
                    &format!("{} · {}", group.name, group.exts.join(" ")),
                    BODY_X + 18.0,
                    BODY_Y + 222.0 + index as f32 * 22.0,
                    font(9, 400),
                    rgb(palette.muted),
                );
            }
        }
        SettingsTab::Radar => {
            for (index, feed) in state.settings.radar.feeds.iter().take(4).enumerate() {
                ui.text(
                    feed,
                    BODY_X + 18.0,
                    BODY_Y + 150.0 + index as f32 * 22.0,
                    font(9, 400),
                    rgb(palette.muted),
                );
            }
        }
        SettingsTab::Ai => {
            for (index, suggestion) in state.ai_suggestions.iter().take(4).enumerate() {
                ui.text(
                    &format!(
                        "{} → {} · {}",
                        suggestion.name, suggestion.group, suggestion.reason
                    ),
                    BODY_X + 18.0,
                    BODY_Y + 150.0 + index as f32 * 22.0,
                    font(9, 400),
                    rgb(palette.muted),
                );
            }
        }
        SettingsTab::Weekly => {
            for (index, (group, count, bytes)) in state.weekly.groups.iter().take(4).enumerate() {
                ui.text(
                    &format!("{group} · {count} 项 · {}", fmt_bytes(*bytes)),
                    BODY_X + 18.0,
                    BODY_Y + 150.0 + index as f32 * 22.0,
                    font(9, 400),
                    rgb(palette.muted),
                );
            }
        }
        _ => {}
    }
}

fn treemap_area() -> CardRect {
    CardRect {
        x: BODY_X + 18.0,
        y: BODY_Y + 108.0,
        width: BODY_W - 36.0,
        height: BODY_H - 126.0,
    }
}

fn treemap_rects(scan: &crate::disk::DiskScan) -> Vec<(CardRect, String)> {
    let total = scan.children.iter().map(|child| child.size).sum::<u64>();
    if total == 0 {
        return Vec::new();
    }
    let mut items = scan
        .children
        .iter()
        .filter(|child| child.size > 0)
        .map(|child| (child.path.clone(), child.size as f64 / total as f64))
        .collect::<Vec<_>>();
    items.sort_by(|left, right| right.1.total_cmp(&left.1));
    squarify(items, treemap_area())
}

fn squarify(mut items: Vec<(String, f64)>, mut free: CardRect) -> Vec<(CardRect, String)> {
    let mut out = Vec::new();
    while !items.is_empty() && free.width > 0.5 && free.height > 0.5 {
        let mut row_len = 1usize;
        let mut best = worst_aspect(&items[..1], free);
        for index in 1..items.len() {
            let candidate = worst_aspect(&items[..=index], free);
            if candidate <= best {
                best = candidate;
                row_len = index + 1;
            } else {
                break;
            }
        }
        let row_sum = items[..row_len].iter().map(|item| item.1).sum::<f64>();
        let (strip, remaining) = layout_strip(free, row_sum);
        let mut offset = 0.0f32;
        for (path, area) in &items[..row_len] {
            let fraction = (*area / row_sum.max(f64::EPSILON)) as f32;
            let rect = if strip.height >= strip.width {
                let height = strip.height * fraction;
                let rect = CardRect {
                    x: strip.x,
                    y: strip.y + offset,
                    width: strip.width,
                    height,
                };
                offset += height;
                rect
            } else {
                let width = strip.width * fraction;
                let rect = CardRect {
                    x: strip.x + offset,
                    y: strip.y,
                    width,
                    height: strip.height,
                };
                offset += width;
                rect
            };
            out.push((rect, path.clone()));
        }
        free = remaining;
        items.drain(..row_len);
    }
    out
}

fn worst_aspect(row: &[(String, f64)], free: CardRect) -> f64 {
    let side = free.width.min(free.height) as f64;
    let sum = row.iter().map(|item| item.1).sum::<f64>();
    let strip = if free.width >= free.height {
        sum * free.width as f64
    } else {
        sum * free.height as f64
    }
    .max(f64::EPSILON);
    row.iter()
        .map(|item| {
            let ratio = (side * side * item.1) / (strip * strip);
            ratio.max(1.0 / ratio.max(f64::EPSILON))
        })
        .fold(0.0f64, f64::max)
}

fn layout_strip(free: CardRect, row_sum: f64) -> (CardRect, CardRect) {
    let area = row_sum * free.width as f64 * free.height as f64;
    if free.width >= free.height {
        let width = (area / free.height as f64).clamp(0.0, free.width as f64) as f32;
        (
            CardRect {
                x: free.x,
                y: free.y,
                width,
                height: free.height,
            },
            CardRect {
                x: free.x + width,
                y: free.y,
                width: free.width - width,
                height: free.height,
            },
        )
    } else {
        let height = (area / free.width as f64).clamp(0.0, free.height as f64) as f32;
        (
            CardRect {
                x: free.x,
                y: free.y,
                width: free.width,
                height,
            },
            CardRect {
                x: free.x,
                y: free.y + height,
                width: free.width,
                height: free.height - height,
            },
        )
    }
}

fn draw_treemap(ui: &mut Ui, scan: &crate::disk::DiskScan, palette: &Palette) {
    let colors = [
        palette.accent,
        palette.glow,
        palette.rim_top,
        palette.border,
        palette.card,
        palette.accent,
    ];
    for (index, (rect, path)) in treemap_rects(scan).into_iter().enumerate() {
        if rect.width < 2.0 || rect.height < 2.0 {
            continue;
        }
        let mut color = colors[index % colors.len()];
        color.3 = color.3.max(90);
        ui.rrect(rect.x, rect.y, rect.width, rect.height, 4.0, color);
        ui.stroke_rrect(
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            4.0,
            1.0,
            palette.border,
        );
        if rect.width > 70.0 && rect.height > 28.0 {
            let name = std::path::Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&path);
            ui.text(
                name,
                rect.x + 6.0,
                rect.y + 6.0,
                font(9, 600),
                crate::render::theme::readable_text_on(rgb(color)),
            );
        }
    }
}

fn summary(state: &AppState) -> String {
    match state.ui.settings_tab {
        SettingsTab::Desktop => format!(
            "散落 {} 项 · 主题 {} · 所有移动均写入 journal",
            state.snapshot.desktop_files,
            theme_name(state.theme)
        ),
        SettingsTab::Rules => format!(
            "{} 个分组 · YAML 导入会先校验再原子替换",
            state.settings.groups.len()
        ),
        SettingsTab::Transactions => format!(
            "journal {} 条 / {} · 已选 {} 批",
            state.snapshot.journal_len,
            fmt_bytes(state.snapshot.journal_bytes),
            state.selected_batches.len()
        ),
        SettingsTab::Duplicates => {
            let wasted = state.duplicates.iter().map(|set| set.wasted).sum::<u64>();
            format!(
                "{} 组重复 · 可省 {}",
                state.duplicates.len(),
                fmt_bytes(wasted)
            )
        }
        SettingsTab::Radar => format!(
            "{} 个来源 · 每 {} 分钟 · 已存 {} 条",
            state.settings.radar.feeds.len(),
            state.settings.radar.interval_min,
            state.radar.items.len()
        ),
        SettingsTab::Space => match &state.disk_scan {
            Some(scan) => format!(
                "{} · {} · {} 文件{}",
                scan.root,
                fmt_bytes(scan.total),
                scan.total_files,
                if scan.truncated { " · 已截断" } else { "" }
            ),
            None => "尚未扫描 · 只读分析，不移动或删除文件".into(),
        },
        SettingsTab::Ai => format!(
            "{} · {} 条待确认建议 · API Key 仅存本机",
            state.settings.ai.model,
            state.ai_suggestions.len()
        ),
        SettingsTab::Weekly => format!(
            "近 7 天归档 {} 项 / {} · 复原 {} 项",
            state.weekly.archived_files,
            fmt_bytes(state.weekly.archived_bytes),
            state.weekly.undo_files
        ),
        SettingsTab::More => format!(
            "自启 {} · 右键 {} · 监听 {}",
            on_off(state.autostart),
            on_off(state.context_menu),
            on_off(state.settings.auto_watch)
        ),
    }
}

fn tab_name(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Desktop => "桌面",
        SettingsTab::Rules => "归纳",
        SettingsTab::Transactions => "事务",
        SettingsTab::Duplicates => "查重",
        SettingsTab::Radar => "雷达",
        SettingsTab::Space => "空间",
        SettingsTab::Ai => "AI",
        SettingsTab::Weekly => "周报",
        SettingsTab::More => "更多",
    }
}

fn theme_name(theme: ThemeId) -> &'static str {
    match theme {
        ThemeId::Glass => "玻璃",
        ThemeId::GlassDark => "深玻璃",
        ThemeId::Night => "夜间",
        ThemeId::Aurora => "极光",
        ThemeId::Cyber => "赛博",
        ThemeId::Sunset => "日落",
        ThemeId::Contrast => "高对比",
        ThemeId::Mist => "薄雾",
    }
}

fn on_off(value: bool) -> &'static str {
    if value {
        "开"
    } else {
        "关"
    }
}

fn ellipsis(text: &str, max_chars: usize) -> String {
    let chars: Vec<_> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let mut out: String = chars
        .into_iter()
        .take(max_chars.saturating_sub(1))
        .collect();
    out.push('…');
    out
}

fn short_batch(id: &str) -> String {
    let chars: Vec<_> = id.chars().collect();
    if chars.len() <= 22 {
        return id.to_string();
    }
    let mut out: String = chars[chars.len() - 21..].iter().collect();
    out.insert(0, '…');
    out
}

fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

fn font(px: i32, weight: i32) -> Font {
    Font { px, weight }
}

fn rgb(c: (u8, u8, u8, u8)) -> (u8, u8, u8) {
    (c.0, c.1, c.2)
}
