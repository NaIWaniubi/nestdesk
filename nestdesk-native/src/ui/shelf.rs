//! Shelf card: real snapshot rendering and deterministic hit-testing.

use crate::app::{AppState, CardRect, SurfaceId};
use crate::render::primitives::{Font, Ui};
use crate::render::theme::Palette;
use crate::ui::layout::point_in_rect;
use crate::ui::ShelfAction;

pub const SHELF_TITLE_HEIGHT: f32 = 34.0;
pub const SHELF_BUTTON_TOP_OFFSET: f32 = 40.0;
pub const SHELF_BUTTON_HEIGHT: f32 = 30.0;
pub const SHELF_BODY_TOP_OFFSET: f32 = 78.0;
pub const SHELF_GROUP_HEIGHT: f32 = 30.0;
pub const SHELF_FILE_HEIGHT: f32 = 22.0;
pub const SHELF_FOOTER_HEIGHT: f32 = 36.0;

fn font(px: i32, weight: i32) -> Font {
    Font { px, weight }
}

fn rgb(color: (u8, u8, u8, u8)) -> (u8, u8, u8) {
    (color.0, color.1, color.2)
}

fn basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn ellipsis(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn button_rects(rect: CardRect) -> [CardRect; 4] {
    let padding = 10.0;
    let gap = 6.0;
    let inner = (rect.width - padding * 2.0).max(30.0);
    let width = (inner - gap * 3.0).max(24.0) / 4.0;
    let y = rect.y + SHELF_BUTTON_TOP_OFFSET;
    std::array::from_fn(|index| CardRect {
        x: rect.x + padding + index as f32 * (width + gap),
        y,
        width,
        height: SHELF_BUTTON_HEIGHT,
    })
}

fn body_top(rect: CardRect) -> f32 {
    rect.y + SHELF_BODY_TOP_OFFSET
}

fn footer_top(rect: CardRect) -> f32 {
    rect.y + rect.height - SHELF_FOOTER_HEIGHT
}

/// Draw the shelf from the current snapshot only.
pub fn draw_shelf(ui: &mut Ui, rect: CardRect, state: &AppState, palette: &Palette) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }

    ui.rrect(rect.x, rect.y, rect.width, rect.height, 18.0, palette.card);
    ui.stroke_rrect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        18.0,
        1.0,
        palette.border,
    );

    ui.rrect(
        rect.x + 1.0,
        rect.y + 1.0,
        rect.width - 2.0,
        SHELF_TITLE_HEIGHT,
        17.0,
        palette.shelf,
    );
    ui.text(
        "归巢 · 桌面收件箱",
        rect.x + 12.0,
        rect.y + 8.0,
        font(14, 600),
        rgb(palette.text),
    );
    ui.circle(
        rect.x + rect.width - 18.0,
        rect.y + 17.0,
        6.0,
        palette.accent,
    );

    let buttons = button_rects(rect);
    let labels = ["桌面预演", "导入下载", "复原上批", "全部复原"];
    for (button, label) in buttons.iter().zip(labels) {
        let hovered = state
            .desktop_pointer
            .is_some_and(|point| point_in_rect(point, *button));
        ui.rrect(
            button.x,
            button.y,
            button.width,
            button.height,
            8.0,
            if hovered {
                (palette.accent.0, palette.accent.1, palette.accent.2, 34)
            } else {
                palette.shelf
            },
        );
        ui.stroke_rrect(
            button.x,
            button.y,
            button.width,
            button.height,
            8.0,
            1.0,
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        );
        ui.text(
            label,
            button.x + 8.0,
            button.y + 8.0,
            font(11, 500),
            rgb(palette.text),
        );
    }

    let mut y = body_top(rect);
    let limit = footer_top(rect);
    if state.snapshot.inbox.is_empty() {
        ui.text(
            "暂无归档，拖入文件或收取桌面",
            rect.x + 12.0,
            y + 8.0,
            font(11, 400),
            rgb(palette.muted),
        );
    }

    for group in &state.snapshot.inbox {
        if y + SHELF_GROUP_HEIGHT > limit {
            break;
        }
        let expanded = state.ui.shelf_expanded.contains(&group.group);
        if expanded {
            ui.rrect(
                rect.x + 8.0,
                y,
                rect.width - 16.0,
                SHELF_GROUP_HEIGHT,
                7.0,
                palette.shelf,
            );
        }
        let marker = if expanded { "▾" } else { "▸" };
        let title = format!(
            "{} {}  {} 个 · {}",
            marker,
            group.group,
            group.count,
            fmt_bytes(group.bytes)
        );
        ui.text(
            &ellipsis(&title, 40),
            rect.x + 12.0,
            y + 8.0,
            font(11, 600),
            rgb(palette.text),
        );
        y += SHELF_GROUP_HEIGHT;

        if expanded {
            for path in group.files.iter().take(60) {
                if y + SHELF_FILE_HEIGHT > limit {
                    break;
                }
                ui.text(
                    &ellipsis(basename(path), 44),
                    rect.x + 28.0,
                    y + 5.0,
                    font(10, 400),
                    rgb(palette.muted),
                );
                y += SHELF_FILE_HEIGHT;
            }
        }
    }

    if limit > rect.y + SHELF_BODY_TOP_OFFSET {
        ui.line(
            rect.x + 10.0,
            limit,
            rect.x + rect.width - 10.0,
            limit,
            1.0,
            palette.border,
        );
        ui.text(
            &format!(
                "桌面散落 {} · 已归档 {}",
                state.snapshot.desktop_files, state.snapshot.inbox_total
            ),
            rect.x + 12.0,
            limit + 6.0,
            font(9, 400),
            rgb(palette.muted),
        );
        ui.text(
            &format!(
                "journal {} 条 / {}",
                state.snapshot.journal_len,
                fmt_bytes(state.snapshot.journal_bytes)
            ),
            rect.x + 12.0,
            limit + 19.0,
            font(9, 400),
            rgb(palette.muted),
        );
    }
}

/// Left-click/default shelf hit-test.
pub fn action_at(state: &AppState, rect: CardRect, point: (f32, f32)) -> Option<ShelfAction> {
    action_at_with_button(state, rect, point, false)
}

/// Shelf hit-test with explicit secondary-button semantics.
///
/// The frozen `action_at` signature has no mouse button, so it defaults to
/// primary/open. Call `action_at_with_button(..., true)` for right-click
/// reveal semantics.
pub fn action_at_with_button(
    state: &AppState,
    rect: CardRect,
    point: (f32, f32),
    secondary: bool,
) -> Option<ShelfAction> {
    if !point_in_rect(point, rect) {
        return None;
    }

    if point.1 < rect.y + SHELF_TITLE_HEIGHT {
        if point.0 >= rect.x + rect.width - 30.0 {
            return Some(ShelfAction::CycleTheme);
        }
        return Some(ShelfAction::DragSurface(SurfaceId::Shelf));
    }

    let buttons = button_rects(rect);
    if point_in_rect(point, buttons[0]) {
        return Some(ShelfAction::PreviewDesktop);
    }
    if point_in_rect(point, buttons[1]) {
        return Some(ShelfAction::PreviewDownloads);
    }
    if point_in_rect(point, buttons[2]) {
        return Some(ShelfAction::UndoLast);
    }
    if point_in_rect(point, buttons[3]) {
        return Some(ShelfAction::UndoAll);
    }

    let mut y = body_top(rect);
    let limit = footer_top(rect);
    for group in &state.snapshot.inbox {
        if y >= limit {
            break;
        }
        let header = CardRect {
            x: rect.x + 8.0,
            y,
            width: rect.width - 16.0,
            height: SHELF_GROUP_HEIGHT,
        };
        if point_in_rect(point, header) {
            return Some(ShelfAction::ToggleGroup(group.group.clone()));
        }
        y += SHELF_GROUP_HEIGHT;

        if state.ui.shelf_expanded.contains(&group.group) {
            for path in group.files.iter().take(60) {
                let row = CardRect {
                    x: rect.x + 20.0,
                    y,
                    width: rect.width - 28.0,
                    height: SHELF_FILE_HEIGHT,
                };
                if point_in_rect(point, row) {
                    return Some(if secondary {
                        ShelfAction::RevealPath(path.clone())
                    } else {
                        ShelfAction::OpenPath(path.clone())
                    });
                }
                y += SHELF_FILE_HEIGHT;
                if y >= limit {
                    break;
                }
            }
        }
    }
    None
}
