//! Six native desktop widgets and their visible-value dirty keys.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::app::{AppState, CardRect, SurfaceId, SysmonState};
use crate::render::primitives::{Font, Ui};
use crate::render::theme::Palette;
use crate::ui::layout::point_in_rect;
use crate::ui::shelf::draw_shelf;
use crate::ui::UiAction;

const TITLE_HEIGHT: f32 = 34.0;
const CONTENT_PADDING: f32 = 12.0;
const TODO_INPUT_TOP: f32 = 42.0;
const TODO_INPUT_HEIGHT: f32 = 30.0;
const TODO_LIST_TOP: f32 = 82.0;
const TODO_ROW_HEIGHT: f32 = 30.0;
const RADAR_ROW_HEIGHT: f32 = 28.0;

fn font(px: i32, weight: i32) -> Font {
    Font { px, weight }
}

fn rgb(color: (u8, u8, u8, u8)) -> (u8, u8, u8) {
    (color.0, color.1, color.2)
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

fn fmt_rate(bytes_per_sec: u64) -> String {
    if bytes_per_sec < 1024 {
        format!("{bytes_per_sec} B/s")
    } else if bytes_per_sec < 1024 * 1024 {
        format!("{:.1} KB/s", bytes_per_sec as f64 / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes_per_sec as f64 / (1024.0 * 1024.0))
    }
}

fn fraction_percent(value: f64) -> u32 {
    if !value.is_finite() {
        0
    } else {
        (value.clamp(0.0, 1.0) * 100.0).round() as u32
    }
}

fn core_percent(value: f32) -> u32 {
    fraction_percent(value as f64)
}

fn memory_percent(sysmon: &SysmonState) -> u32 {
    if sysmon.mem_total == 0 {
        0
    } else {
        ((sysmon.mem_used as f64 / sysmon.mem_total as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u32
    }
}

fn current_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug)]
struct LocalDateTime {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    weekday: u32,
}

impl LocalDateTime {
    fn time_text(self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }

    fn date_text(self) -> String {
        let weekday = ["日", "一", "二", "三", "四", "五", "六"][self.weekday.min(6) as usize];
        format!(
            "{:04}-{:02}-{:02} 周{}",
            self.year, self.month, self.day, weekday
        )
    }

    fn dirty_key(self) -> String {
        format!(
            "{:04}-{:02}-{:02}-{}|{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.weekday, self.hour, self.minute, self.second
        )
    }
}

#[cfg(windows)]
fn local_datetime(now_ms: u64) -> LocalDateTime {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToLocalFileTime(input: *const FileTime, output: *mut FileTime) -> i32;
        fn FileTimeToSystemTime(input: *const FileTime, output: *mut SystemTime) -> i32;
    }

    const UNIX_EPOCH_AS_FILETIME: i64 = 11_644_473_600_000;
    let ticks = (now_ms as i64)
        .saturating_add(UNIX_EPOCH_AS_FILETIME)
        .saturating_mul(10_000);
    let utc = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    unsafe {
        let mut local = FileTime::default();
        let mut system = SystemTime::default();
        if FileTimeToLocalFileTime(&utc, &mut local) == 0
            || FileTimeToSystemTime(&local, &mut system) == 0
        {
            return utc_datetime(now_ms);
        }
        LocalDateTime {
            year: system.year as i32,
            month: system.month as u32,
            day: system.day as u32,
            hour: system.hour as u32,
            minute: system.minute as u32,
            second: system.second as u32,
            weekday: system.day_of_week as u32,
        }
    }
}

#[cfg(not(windows))]
fn local_datetime(now_ms: u64) -> LocalDateTime {
    utc_datetime(now_ms)
}

fn utc_datetime(now_ms: u64) -> LocalDateTime {
    // Howard Hinnant's civil-from-days algorithm, with 1970-01-01 as day 0.
    let days = (now_ms / 86_400_000) as i64;
    let seconds_of_day = (now_ms % 86_400_000) as u32;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let weekday = (days + 4).rem_euclid(7) as u32;
    LocalDateTime {
        year: year as i32,
        month: month as u32,
        day: day as u32,
        hour: seconds_of_day / 3_600_000,
        minute: (seconds_of_day / 60_000) % 60,
        second: (seconds_of_day / 1_000) % 60,
        weekday,
    }
}

fn draw_card_base(ui: &mut Ui, rect: CardRect, title: &str, palette: &Palette) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    ui.rrect(rect.x, rect.y, rect.width, rect.height, 16.0, palette.card);
    ui.stroke_rrect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        16.0,
        1.0,
        palette.border,
    );
    ui.rrect(
        rect.x + 1.0,
        rect.y + 1.0,
        rect.width - 2.0,
        TITLE_HEIGHT,
        15.0,
        palette.shelf,
    );
    ui.text(
        title,
        rect.x + CONTENT_PADDING,
        rect.y + 8.0,
        font(13, 600),
        rgb(palette.text),
    );
    ui.circle(
        rect.x + rect.width - 17.0,
        rect.y + 17.0,
        5.0,
        palette.accent,
    );
}

fn draw_clock(ui: &mut Ui, rect: CardRect, now_ms: u64, palette: &Palette) {
    draw_card_base(ui, rect, "时钟", palette);
    let now = local_datetime(now_ms);
    ui.text(
        &now.time_text(),
        rect.x + CONTENT_PADDING,
        rect.y + 48.0,
        font(30, 600),
        rgb(palette.text),
    );
    ui.text(
        &now.date_text(),
        rect.x + CONTENT_PADDING,
        rect.y + 94.0,
        font(11, 400),
        rgb(palette.muted),
    );
    ui.line(
        rect.x + CONTENT_PADDING,
        rect.y + 120.0,
        rect.x + rect.width - CONTENT_PADDING,
        rect.y + 120.0,
        2.0,
        palette.accent,
    );
}

fn draw_meter(ui: &mut Ui, x: f32, y: f32, width: f32, percent: u32, palette: &Palette) {
    let width = width.max(1.0);
    ui.rrect(x, y, width, 6.0, 3.0, palette.shelf);
    let fill = (width * percent.min(100) as f32 / 100.0).max(0.0);
    if fill > 0.0 {
        ui.rrect(x, y, fill, 6.0, 3.0, palette.accent);
    }
}

fn draw_sysmon(ui: &mut Ui, rect: CardRect, state: &AppState, palette: &Palette) {
    draw_card_base(ui, rect, "系统监视", palette);
    let sysmon = &state.sysmon;
    let x = rect.x + CONTENT_PADDING;
    let width = (rect.width - CONTENT_PADDING * 2.0).max(20.0);
    let mut y = rect.y + 44.0;

    let cpu = fraction_percent(sysmon.cpu);
    ui.text(
        &format!("CPU {cpu}%"),
        x,
        y,
        font(11, 600),
        rgb(palette.text),
    );
    draw_meter(ui, x, y + 17.0, width, cpu, palette);

    if !sysmon.cores.is_empty() {
        let gap = 2.0;
        let core_width = ((width - gap * (sysmon.cores.len() as f32 - 1.0))
            / sysmon.cores.len() as f32)
            .max(1.0);
        for (index, core) in sysmon.cores.iter().enumerate() {
            let percent = core_percent(*core);
            let cx = x + index as f32 * (core_width + gap);
            ui.rrect(cx, y + 27.0, core_width, 5.0, 2.0, palette.shelf);
            let fill = (core_width * percent as f32 / 100.0).max(0.0);
            if fill > 0.0 {
                ui.rrect(cx, y + 27.0, fill, 5.0, 2.0, palette.accent);
            }
        }
    }

    y += 44.0;
    let mem = memory_percent(sysmon);
    ui.text(
        &format!(
            "内存 {} / {} · {mem}%",
            fmt_bytes(sysmon.mem_used),
            fmt_bytes(sysmon.mem_total)
        ),
        x,
        y,
        font(10, 500),
        rgb(palette.text),
    );
    draw_meter(ui, x, y + 16.0, width, mem, palette);

    y += 34.0;
    ui.text(
        &format!(
            "网络 ↓{} ↑{}",
            fmt_rate(sysmon.net_down),
            fmt_rate(sysmon.net_up)
        ),
        x,
        y,
        font(10, 500),
        rgb(palette.muted),
    );

    y += 24.0;
    let column = (width - 8.0) * 0.5;
    if let Some(disk) = &sysmon.disk {
        ui.text(
            &format!("{} 磁盘 {}%", disk.drive, disk.pct.round() as u32),
            x,
            y,
            font(9, 600),
            rgb(palette.text),
        );
        ui.text(
            &format!("剩 {} / {}", fmt_bytes(disk.free), fmt_bytes(disk.total)),
            x,
            y + 14.0,
            font(8, 400),
            rgb(palette.muted),
        );
    }
    if let Some(battery) = &sysmon.battery {
        let label = if battery.charging {
            "充电中"
        } else if battery.ac {
            "已插电"
        } else {
            "电池"
        };
        ui.text(
            &format!("{label} {}%", battery.percent),
            x + column + 8.0,
            y,
            font(9, 600),
            rgb(palette.text),
        );
        ui.text(
            if battery.charging {
                "AC 供电"
            } else {
                "本地供电"
            },
            x + column + 8.0,
            y + 14.0,
            font(8, 400),
            rgb(palette.muted),
        );
    }
}

fn note_status(state: &AppState, now_ms: u64) -> String {
    if let Some(toast) = &state.ui.toast {
        if toast.until_ms >= now_ms {
            if toast.text.contains("未保存") {
                return "未保存".to_string();
            }
            if toast.text.contains("已保存") {
                return "已保存".to_string();
            }
        }
    }
    "自动保存".to_string()
}

fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        let mut count = 0usize;
        for ch in paragraph.chars() {
            if count >= max_chars {
                lines.push(std::mem::take(&mut line));
                count = 0;
            }
            line.push(ch);
            count += 1;
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

fn draw_note(ui: &mut Ui, rect: CardRect, state: &AppState, now_ms: u64, palette: &Palette) {
    draw_card_base(ui, rect, "便利贴", palette);
    let status = note_status(state, now_ms);
    ui.text(
        &status,
        rect.x + rect.width - 62.0,
        rect.y + 9.0,
        font(9, 400),
        rgb(palette.muted),
    );
    let body = CardRect {
        x: rect.x + 10.0,
        y: rect.y + 42.0,
        width: rect.width - 20.0,
        height: rect.height - 54.0,
    };
    if body.width <= 0.0 || body.height <= 0.0 {
        return;
    }
    ui.rrect(body.x, body.y, body.width, body.height, 9.0, palette.shelf);
    if state.note.is_empty() {
        ui.text(
            "写点什么…（自动保存，重启不丢）",
            body.x + 9.0,
            body.y + 9.0,
            font(10, 400),
            rgb(palette.muted),
        );
        return;
    }
    let chars_per_line = ((body.width - 18.0) / 7.0).max(8.0) as usize;
    let max_lines = ((body.height - 12.0) / 16.0).max(1.0) as usize;
    for (index, line) in wrap_text(&state.note, chars_per_line)
        .into_iter()
        .take(max_lines)
        .enumerate()
    {
        ui.text(
            &line,
            body.x + 9.0,
            body.y + 8.0 + index as f32 * 16.0,
            font(10, 400),
            rgb(palette.text),
        );
    }
}

fn todo_input_rect(rect: CardRect) -> CardRect {
    CardRect {
        x: rect.x + CONTENT_PADDING,
        y: rect.y + TODO_INPUT_TOP,
        width: (rect.width - CONTENT_PADDING * 2.0 - 38.0).max(20.0),
        height: TODO_INPUT_HEIGHT,
    }
}

fn todo_add_rect(rect: CardRect) -> CardRect {
    CardRect {
        x: rect.x + rect.width - CONTENT_PADDING - 30.0,
        y: rect.y + TODO_INPUT_TOP,
        width: 30.0,
        height: TODO_INPUT_HEIGHT,
    }
}

fn todo_row_rect(rect: CardRect, index: usize) -> CardRect {
    CardRect {
        x: rect.x + 8.0,
        y: rect.y + TODO_LIST_TOP + index as f32 * TODO_ROW_HEIGHT,
        width: rect.width - 16.0,
        height: TODO_ROW_HEIGHT,
    }
}

fn draw_todo(ui: &mut Ui, rect: CardRect, state: &AppState, palette: &Palette) {
    draw_card_base(ui, rect, "待办", palette);
    let input = todo_input_rect(rect);
    ui.rrect(
        input.x,
        input.y,
        input.width,
        input.height,
        8.0,
        palette.shelf,
    );
    ui.stroke_rrect(
        input.x,
        input.y,
        input.width,
        input.height,
        8.0,
        1.0,
        palette.border,
    );
    ui.text(
        "记一条…回车收录",
        input.x + 8.0,
        input.y + 9.0,
        font(10, 400),
        rgb(palette.muted),
    );
    let add = todo_add_rect(rect);
    ui.rrect(add.x, add.y, add.width, add.height, 8.0, palette.accent);
    ui.text(
        "+",
        add.x + 10.0,
        add.y + 6.0,
        font(15, 600),
        crate::render::theme::readable_text_on(rgb(palette.accent)),
    );

    if state.todos.is_empty() {
        ui.text(
            "空空如也，桌面想到什么随时记",
            rect.x + CONTENT_PADDING,
            rect.y + TODO_LIST_TOP + 4.0,
            font(10, 400),
            rgb(palette.muted),
        );
    }

    let limit = rect.y + rect.height - 8.0;
    for (visible_index, (_, todo)) in state
        .todos
        .iter()
        .enumerate()
        .skip(state.ui.todo_scroll)
        .enumerate()
    {
        let row = todo_row_rect(rect, visible_index);
        if row.y + row.height > limit {
            break;
        }
        ui.stroke_rrect(
            row.x + 4.0,
            row.y + 9.0,
            12.0,
            12.0,
            3.0,
            1.0,
            palette.border,
        );
        if todo.done {
            ui.line(
                row.x + 6.0,
                row.y + 15.0,
                row.x + 14.0,
                row.y + 15.0,
                1.5,
                palette.accent,
            );
        }
        let text_width = (row.width - 58.0).max(20.0);
        let chars = (text_width / 7.0).max(4.0) as usize;
        ui.text(
            &ellipsis(&todo.text, chars),
            row.x + 24.0,
            row.y + 8.0,
            font(10, if todo.done { 400 } else { 500 }),
            rgb(if todo.done {
                palette.muted
            } else {
                palette.text
            }),
        );
        if todo.done {
            ui.line(
                row.x + 24.0,
                row.y + 14.0,
                row.x + 24.0 + text_width.min(chars as f32 * 7.0),
                row.y + 14.0,
                1.0,
                palette.muted,
            );
        }
        ui.text(
            "×",
            row.x + row.width - 18.0,
            row.y + 7.0,
            font(12, 500),
            rgb(palette.muted),
        );
    }
}

fn radar_row_rect(rect: CardRect, index: usize) -> CardRect {
    CardRect {
        x: rect.x + 8.0,
        y: rect.y + 42.0 + index as f32 * RADAR_ROW_HEIGHT,
        width: rect.width - 16.0,
        height: RADAR_ROW_HEIGHT,
    }
}

fn draw_radar(ui: &mut Ui, rect: CardRect, state: &AppState, palette: &Palette) {
    draw_card_base(ui, rect, "资讯雷达", palette);
    if state.radar.items.is_empty() {
        ui.text(
            "暂无资讯，控制台「雷达」页加源",
            rect.x + CONTENT_PADDING,
            rect.y + 48.0,
            font(10, 400),
            rgb(palette.muted),
        );
        return;
    }
    let limit = rect.y + rect.height - 6.0;
    for (index, item) in state.radar.items.iter().take(6).enumerate() {
        let row = radar_row_rect(rect, index);
        if row.y + row.height > limit {
            break;
        }
        ui.text(
            &ellipsis(&item.title, 38),
            row.x + 4.0,
            row.y + 3.0,
            font(10, 500),
            rgb(palette.text),
        );
        if !item.source.is_empty() {
            ui.text(
                &ellipsis(&item.source, 30),
                row.x + 4.0,
                row.y + 15.0,
                font(8, 400),
                rgb(palette.muted),
            );
        }
    }
}

/// Draw a widget at the supplied timestamp.
pub fn draw_widget_at(
    ui: &mut Ui,
    surface: SurfaceId,
    rect: CardRect,
    state: &AppState,
    palette: &Palette,
    now_ms: u64,
) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    match surface {
        SurfaceId::Shelf => draw_shelf(ui, rect, state, palette),
        SurfaceId::Clock => draw_clock(ui, rect, now_ms, palette),
        SurfaceId::Sysmon => draw_sysmon(ui, rect, state, palette),
        SurfaceId::Note => draw_note(ui, rect, state, now_ms, palette),
        SurfaceId::Todo => draw_todo(ui, rect, state, palette),
        SurfaceId::Radar => draw_radar(ui, rect, state, palette),
    }
}

/// Hit-test a widget card. The caller handles Shelf separately because its
/// file rows and buttons are richer than the other widgets.
pub fn action_at(
    surface: SurfaceId,
    rect: CardRect,
    state: &AppState,
    point: (f32, f32),
    secondary: bool,
) -> Option<UiAction> {
    if !point_in_rect(point, rect) {
        return None;
    }
    if point.1 < rect.y + TITLE_HEIGHT {
        return Some(if point.0 >= rect.x + rect.width - 30.0 {
            UiAction::CycleTheme
        } else {
            UiAction::DragSurface(surface)
        });
    }
    match surface {
        SurfaceId::Shelf => None,
        SurfaceId::Clock | SurfaceId::Sysmon => None,
        SurfaceId::Note => {
            let body = CardRect {
                x: rect.x + 10.0,
                y: rect.y + 42.0,
                width: rect.width - 20.0,
                height: rect.height - 54.0,
            };
            if point_in_rect(point, body) {
                Some(UiAction::FocusNote)
            } else {
                None
            }
        }
        SurfaceId::Todo => {
            if point_in_rect(point, todo_input_rect(rect)) {
                return Some(UiAction::FocusTodoInput);
            }
            if point_in_rect(point, todo_add_rect(rect)) {
                return Some(UiAction::RequestAddTodo);
            }
            for (visible_index, (index, _)) in state
                .todos
                .iter()
                .enumerate()
                .skip(state.ui.todo_scroll)
                .enumerate()
            {
                let row = todo_row_rect(rect, visible_index);
                if !point_in_rect(point, row) {
                    continue;
                }
                if point.0 >= row.x + row.width - 26.0 {
                    return Some(UiAction::DeleteTodo(index));
                }
                if point.0 <= row.x + 24.0 {
                    return Some(UiAction::ToggleTodo(index));
                }
            }
            None
        }
        SurfaceId::Radar => {
            for (index, item) in state.radar.items.iter().take(6).enumerate() {
                if point_in_rect(point, radar_row_rect(rect, index)) {
                    return Some(if secondary {
                        UiAction::RadarToTodo(index)
                    } else {
                        UiAction::OpenRadar(item.link.clone())
                    });
                }
            }
            None
        }
    }
}

/// Draw a widget using the current wall clock.
pub fn draw_widget(
    ui: &mut Ui,
    surface: SurfaceId,
    rect: CardRect,
    state: &AppState,
    palette: &Palette,
) {
    draw_widget_at(ui, surface, rect, state, palette, current_ms());
}

/// Return a stable key for every value visible on `surface`.
pub fn widget_dirty_key(surface: SurfaceId, state: &AppState, now_ms: u64) -> String {
    match surface {
        SurfaceId::Shelf => {
            let mut key = format!(
                "{}:{}:{}:{}",
                state.snapshot.desktop_files,
                state.snapshot.inbox_total,
                state.snapshot.journal_len,
                state.snapshot.journal_bytes
            );
            for group in &state.snapshot.inbox {
                key.push_str(&format!(
                    "|{}:{}:{}:{}",
                    group.group,
                    group.count,
                    group.bytes,
                    state.ui.shelf_expanded.contains(&group.group)
                ));
                if state.ui.shelf_expanded.contains(&group.group) {
                    for path in group.files.iter().take(60) {
                        key.push('|');
                        key.push_str(path);
                    }
                }
            }
            key
        }
        SurfaceId::Clock => local_datetime(now_ms - now_ms % 5_000).dirty_key(),
        SurfaceId::Sysmon => {
            let sysmon = &state.sysmon;
            let mut key = format!(
                "{}:{}:{}:{}:{}:{}",
                fraction_percent(sysmon.cpu),
                fmt_bytes(sysmon.mem_used),
                fmt_bytes(sysmon.mem_total),
                memory_percent(sysmon),
                sysmon.net_down,
                sysmon.net_up
            );
            for core in &sysmon.cores {
                key.push_str(&format!("|c{}", core_percent(*core)));
            }
            if let Some(disk) = &sysmon.disk {
                key.push_str(&format!(
                    "|d{}:{}:{}:{}",
                    disk.drive,
                    disk.pct.round() as u32,
                    fmt_bytes(disk.free),
                    fmt_bytes(disk.total)
                ));
            } else {
                key.push_str("|d-");
            }
            if let Some(battery) = &sysmon.battery {
                key.push_str(&format!(
                    "|b{}:{}:{}",
                    battery.percent, battery.ac, battery.charging
                ));
            } else {
                key.push_str("|b-");
            }
            key
        }
        SurfaceId::Note => format!("{}|{}", state.note, note_status(state, now_ms)),
        SurfaceId::Todo => {
            let mut key = String::new();
            for todo in &state.todos {
                key.push_str(&format!("|{}:{}", todo.done, todo.text));
            }
            key.push_str(&format!("|scroll:{}", state.ui.todo_scroll));
            key
        }
        SurfaceId::Radar => {
            let mut key = String::new();
            for item in state.radar.items.iter().take(6) {
                key.push_str(&format!("|{}:{}", item.title, item.source));
            }
            key
        }
    }
}

/// State-aware hit-test for widget chrome and content controls.
pub fn widget_action_at(
    surface: SurfaceId,
    rect: CardRect,
    point: (f32, f32),
    state: &AppState,
) -> Option<UiAction> {
    if !point_in_rect(point, rect) {
        return None;
    }
    if point.1 < rect.y + TITLE_HEIGHT {
        return Some(UiAction::DragSurface(surface));
    }
    match surface {
        SurfaceId::Shelf | SurfaceId::Clock | SurfaceId::Sysmon => None,
        SurfaceId::Note => {
            if point.1 >= rect.y + 40.0 {
                Some(UiAction::FocusNote)
            } else {
                None
            }
        }
        SurfaceId::Todo => {
            if point_in_rect(point, todo_input_rect(rect)) {
                return Some(UiAction::FocusTodoInput);
            }
            if point_in_rect(point, todo_add_rect(rect)) {
                return Some(UiAction::RequestAddTodo);
            }
            for (visible_index, (index, _)) in state
                .todos
                .iter()
                .enumerate()
                .skip(state.ui.todo_scroll)
                .enumerate()
            {
                let row = todo_row_rect(rect, visible_index);
                if point_in_rect(point, row) {
                    if point.0 >= row.x + row.width - 26.0 {
                        return Some(UiAction::DeleteTodo(index));
                    }
                    if point.0 <= row.x + 30.0 {
                        return Some(UiAction::ToggleTodo(index));
                    }
                }
            }
            None
        }
        SurfaceId::Radar => {
            for (index, item) in state.radar.items.iter().take(6).enumerate() {
                if point_in_rect(point, radar_row_rect(rect, index)) {
                    return Some(UiAction::OpenRadar(item.link.clone()));
                }
            }
            None
        }
    }
}
