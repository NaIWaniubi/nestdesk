//! Native overlay routes: Search, TextInput, ControlCenter and Settings.
use crate::app::{
    AppState, CardRect, Route, SearchResult, SearchResultKind, SettingsTab, TextTarget,
};
use crate::render::primitives::{Font, Ui};
use crate::render::theme::Palette;
use crate::ui::layout::point_in_rect;

pub const OVERLAY_W: f32 = 760.0;
pub const OVERLAY_H: f32 = 560.0;

const PLAYER_BG: (u8, u8, u8, u8) = (14, 24, 38, 248);
const PLAYER_SURFACE: (u8, u8, u8, u8) = (28, 43, 58, 255);
const PLAYER_MINT: (u8, u8, u8, u8) = (105, 239, 205, 255);
const PLAYER_AMBER: (u8, u8, u8, u8) = (255, 194, 108, 255);
const PLAYER_TEXT: (u8, u8, u8, u8) = (234, 242, 246, 255);
const PLAYER_MUTED: (u8, u8, u8, u8) = (157, 181, 197, 255);
const PLAYER_BORDER: (u8, u8, u8, u8) = (87, 125, 145, 120);

#[derive(Clone, Debug, PartialEq)]
pub enum OverlayAction {
    SelectSearch(usize),
    SettingsTab(SettingsTab),
    ToggleWatch,
    ToggleRadar,
    VolumeDown,
    VolumeUp,
    SetVolume(f32),
    BrightnessDown,
    BrightnessUp,
    SetBrightness(u8),
    CyclePower,
    MediaPrevious,
    MediaPlayPause,
    MediaNext,
    SaveText,
    CancelText,
    Close,
    CollectDesktop,
    ConfirmIngestPreview,
    CancelIngestPreview,
    UndoLast,
    UndoAll,
    CycleTheme,
    CycleWallpaper,
    PickWallpaper,
    ResetWallpaper,
    ToggleFocus,
    CycleAccent,
    EditAccent,
    ResetAccent,
    DismissOnboarding,
    StartOnboarding,
    SuggestPlan,
    ApplyPlan,
    AddRuleGroup,
    ExportYaml,
    ImportYaml,
    RefreshBatches,
    ToggleBatch(String),
    UndoSelectedBatches,
    RefreshDuplicates,
    ToggleDuplicate(String),
    ArchiveSelectedDuplicates,
    ToggleKeepNewest,
    ScanDisk,
    DrillDisk(String),
    RefreshRadar,
    AddRadarFeed,
    RadarIntervalDown,
    RadarIntervalUp,
    ClassifyAi,
    EditAiBaseUrl,
    EditAiModel,
    ApplyAi,
    RefreshWeekly,
    ExportWeekly,
    ToggleAutostart,
    ToggleContextMenu,
    LaunchLegacy,
}

pub fn draw_overlay(ui: &mut Ui, state: &AppState, palette: &Palette, now_ms: u64) {
    if state.ui.route == Route::Desktop {
        return;
    }
    ui.rrect(0.0, 0.0, OVERLAY_W, OVERLAY_H, 26.0, palette.card);
    ui.stroke_rrect(
        0.5,
        0.5,
        OVERLAY_W - 1.0,
        OVERLAY_H - 1.0,
        26.0,
        1.0,
        (palette.accent.0, palette.accent.1, palette.accent.2, 150),
    );
    ui.stroke_rrect(
        3.5,
        3.5,
        OVERLAY_W - 7.0,
        OVERLAY_H - 7.0,
        23.0,
        1.0,
        (palette.accent.0, palette.accent.1, palette.accent.2, 42),
    );
    match state.ui.route {
        Route::Search => draw_search(ui, state, palette),
        Route::TextInput => draw_text_input(ui, state, palette, now_ms),
        Route::ControlCenter => draw_control_center(ui, state, palette, now_ms),
        Route::IngestPreview => draw_ingest_preview(ui, state, palette),
        Route::Settings => draw_settings(ui, state, palette),
        Route::Welcome => draw_welcome(ui, state, palette),
        Route::Desktop => {}
    }
}

fn draw_search(ui: &mut Ui, state: &AppState, palette: &Palette) {
    ui.text("搜索", 28.0, 22.0, font(22, 600), rgb(palette.text));
    ui.text(
        "应用 · 文件 · 归巢 · 待办 · 雷达",
        96.0,
        30.0,
        font(11, 400),
        rgb(palette.muted),
    );
    let input = CardRect {
        x: 28.0,
        y: 66.0,
        width: 704.0,
        height: 46.0,
    };
    ui.rrect(
        input.x,
        input.y,
        input.width,
        input.height,
        12.0,
        palette.shelf,
    );
    ui.stroke_rrect(
        input.x,
        input.y,
        input.width,
        input.height,
        12.0,
        1.0,
        palette.border,
    );
    let query = if state.ui.search_query.is_empty() {
        "输入关键字…"
    } else {
        &state.ui.search_query
    };
    ui.text(
        query,
        input.x + 14.0,
        input.y + 14.0,
        font(14, 400),
        rgb(if state.ui.search_query.is_empty() {
            palette.muted
        } else {
            palette.text
        }),
    );
    if state.ui.search_results.is_empty() {
        ui.text(
            if state.ui.search_query.is_empty() {
                "开始输入以搜索"
            } else {
                "没有匹配结果"
            },
            28.0,
            142.0,
            font(12, 400),
            rgb(palette.muted),
        );
        ui.text(
            "Backspace 清空    ·    Esc 关闭",
            28.0,
            166.0,
            font(10, 400),
            rgb(palette.muted),
        );
        return;
    }
    let view = search_view(&state.ui.search_results, state.ui.selected_search);
    for (kind, y) in &view.headers {
        ui.text(
            result_group(kind.clone()),
            32.0,
            *y,
            font(9, 600),
            rgb(palette.text),
        );
    }
    for (index, y) in &view.rows {
        let result = &state.ui.search_results[*index];
        let row = CardRect {
            x: 28.0,
            y: *y,
            width: 704.0,
            height: 38.0,
        };
        let selected = *index == state.ui.selected_search;
        let hovered = state
            .overlay_pointer
            .is_some_and(|point| point_in_rect(point, row));
        if selected {
            ui.rrect(row.x, row.y, row.width, row.height, 10.0, palette.accent);
        } else if hovered {
            ui.rrect(
                row.x,
                row.y,
                row.width,
                row.height,
                10.0,
                (palette.accent.0, palette.accent.1, palette.accent.2, 34),
            );
        }
        let title_color = if selected {
            crate::render::theme::accent_text(palette)
        } else {
            rgb(palette.text)
        };
        let subtitle_color = if selected {
            title_color
        } else {
            rgb(palette.muted)
        };
        ui.text(
            &result.title,
            row.x + 12.0,
            row.y + 6.0,
            font(12, 600),
            title_color,
        );
        ui.text(
            &result.subtitle,
            row.x + 12.0,
            row.y + 22.0,
            font(9, 400),
            subtitle_color,
        );
    }
    let hint = if view.hidden {
        match (view.rows.first(), view.rows.last()) {
            (Some((first, _)), Some((last, _))) => format!(
                "显示 {}-{} / 共 {} · ↑↓ 选择 · Enter 打开 · 输入以缩小范围",
                first + 1,
                last + 1,
                state.ui.search_results.len()
            ),
            _ => "输入以缩小范围".into(),
        }
    } else {
        "↑↓ 选择 · Enter 打开 · Esc 关闭".into()
    };
    ui.text(&hint, 28.0, 518.0, font(9, 400), rgb(palette.muted));
}

fn result_group(kind: SearchResultKind) -> &'static str {
    match kind {
        SearchResultKind::Action => "常用动作",
        SearchResultKind::App => "应用",
        SearchResultKind::File => "桌面文件",
        SearchResultKind::NestFile => "归巢分组",
        SearchResultKind::Todo => "待办",
        SearchResultKind::Radar => "资讯雷达",
    }
}

pub struct SearchView {
    pub rows: Vec<(usize, f32)>,
    pub headers: Vec<(SearchResultKind, f32)>,
    pub hidden: bool,
}

enum SearchEntry {
    Header(SearchResultKind, f32, f32),
    Row(usize, f32, f32),
}

pub fn search_view(results: &[SearchResult], selected: usize) -> SearchView {
    let mut entries = Vec::new();
    let mut y = 148.0;
    let mut previous = None;
    for (index, result) in results.iter().enumerate() {
        if previous.as_ref() != Some(&result.kind) {
            let has_previous = previous.is_some();
            if has_previous {
                y += 13.0;
            }
            entries.push(SearchEntry::Header(
                result.kind.clone(),
                y,
                if has_previous { 28.0 } else { 15.0 },
            ));
            y += 15.0;
            previous = Some(result.kind.clone());
        }
        entries.push(SearchEntry::Row(index, y, 38.0));
        y += 38.0;
    }
    if entries.is_empty() {
        return SearchView {
            rows: Vec::new(),
            headers: Vec::new(),
            hidden: false,
        };
    }

    let selected_entry = entries
        .iter()
        .position(|entry| matches!(entry, SearchEntry::Row(index, _, _) if *index == selected))
        .unwrap_or(0);
    let viewport_height = 514.0 - 148.0;
    let mut start = selected_entry;
    let mut used = match &entries[start] {
        SearchEntry::Header(_, _, height) | SearchEntry::Row(_, _, height) => *height,
    };
    while start > 0 {
        let height = match &entries[start - 1] {
            SearchEntry::Header(_, _, height) | SearchEntry::Row(_, _, height) => *height,
        };
        if used + height > viewport_height {
            break;
        }
        start -= 1;
        used += height;
    }
    let offset = match &entries[start] {
        SearchEntry::Header(_, y, _) | SearchEntry::Row(_, y, _) => y - 148.0,
    };
    let mut end = start;
    let mut visible_height = 0.0;
    while end < entries.len() {
        let height = match &entries[end] {
            SearchEntry::Header(_, _, height) | SearchEntry::Row(_, _, height) => *height,
        };
        if visible_height + height > viewport_height {
            break;
        }
        visible_height += height;
        end += 1;
    }
    let mut rows = Vec::new();
    let mut headers = Vec::new();
    for entry in &entries[start..end] {
        match entry {
            SearchEntry::Header(kind, y, _) => headers.push((kind.clone(), y - offset)),
            SearchEntry::Row(index, y, _) => rows.push((*index, y - offset)),
        }
    }
    SearchView {
        rows,
        headers,
        hidden: start > 0 || end < entries.len(),
    }
}

fn draw_welcome(ui: &mut Ui, state: &AppState, palette: &Palette) {
    ui.text("NestDesk", 48.0, 60.0, font(34, 700), rgb(palette.text));
    ui.text(
        "让桌面归位，让注意力留给自己。",
        50.0,
        112.0,
        font(15, 400),
        rgb(palette.muted),
    );
    let cards = [
        (48.0, 174.0, "01  收取", "先预演，再归档；每一步都可复原。"),
        (
            282.0,
            174.0,
            "02  专注",
            "一键隐去干扰，只留下收件箱与时钟。",
        ),
        (
            516.0,
            174.0,
            "03  表达",
            "八套皮肤、动态壁纸与自定义强调色。",
        ),
    ];
    for (x, y, title, body) in cards {
        ui.rrect(x, y, 196.0, 150.0, 16.0, palette.shelf);
        ui.stroke_rrect(x, y, 196.0, 150.0, 16.0, 1.0, palette.border);
        ui.text(title, x + 16.0, y + 18.0, font(14, 700), rgb(palette.text));
        let mut line_y = y + 56.0;
        let chars: Vec<char> = body.chars().collect();
        for chunk in chars.chunks(9) {
            let text: String = chunk.iter().collect();
            ui.text(&text, x + 16.0, line_y, font(10, 400), rgb(palette.text));
            line_y += 20.0;
        }
    }
    ui.text(
        "Ctrl + Alt + F 打开命令面板    ·    Ctrl + Alt + Shift + F 切换专注",
        48.0,
        370.0,
        font(11, 400),
        rgb(palette.muted),
    );
    let start = CardRect {
        x: 48.0,
        y: 438.0,
        width: 220.0,
        height: 52.0,
    };
    let dismiss = CardRect {
        x: 282.0,
        y: 438.0,
        width: 180.0,
        height: 52.0,
    };
    for (rect, label, primary) in [(start, "开始使用", true), (dismiss, "稍后再说", false)]
    {
        ui.rrect(
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            12.0,
            if primary {
                palette.accent
            } else {
                palette.shelf
            },
        );
        ui.text(
            label,
            rect.x + 16.0,
            rect.y + 17.0,
            font(12, 600),
            if primary {
                crate::render::theme::accent_text(palette)
            } else {
                rgb(palette.text)
            },
        );
    }
    if state.snapshot.desktop_files == 0 {
        ui.text(
            "你的桌面已就绪。首次引导只显示一次。",
            48.0,
            516.0,
            font(9, 400),
            rgb(palette.muted),
        );
    }
}

fn draw_text_input(ui: &mut Ui, state: &AppState, palette: &Palette, now_ms: u64) {
    let title = match state.ui.text_target {
        TextTarget::Note => "编辑便利贴",
        TextTarget::Todo => "添加待办",
        TextTarget::Yaml => "导入归纳规则 YAML",
        TextTarget::RuleGroup => "新增分组（格式：组名: 扩展名1 扩展名2）",
        TextTarget::RadarFeed => "新增资讯来源（RSS/Atom/JSON URL）",
        TextTarget::AiBaseUrl => "修改 AI API 地址",
        TextTarget::AiModel => "修改 AI 模型名称",
        TextTarget::AccentHex => "自定义强调色（6 位 HEX，可带 #）",
    };
    ui.text(title, 28.0, 22.0, font(22, 600), rgb(palette.text));
    let body = CardRect {
        x: 28.0,
        y: 70.0,
        width: 704.0,
        height: 420.0,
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
    let chars_per_line = 86usize;
    let mut line = String::new();
    let mut y = body.y + 16.0;
    for ch in state.ui.text_buffer.chars() {
        if ch == '\n' || line.chars().count() >= chars_per_line {
            ui.text(&line, body.x + 16.0, y, font(13, 400), rgb(palette.text));
            y += 22.0;
            line.clear();
            if ch != '\n' {
                line.push(ch);
            }
        } else {
            line.push(ch);
        }
    }
    ui.text(&line, body.x + 16.0, y, font(13, 400), rgb(palette.text));
    if (now_ms / 500).is_multiple_of(2) {
        let cx = body.x + 16.0 + (line.chars().count() as f32 * 7.0).min(body.width - 40.0);
        ui.rrect(cx, y + 2.0, 2.0, 17.0, 1.0, palette.accent);
    }
    ui.text(
        "Enter 保存    Esc 取消",
        28.0,
        514.0,
        font(11, 400),
        rgb(palette.muted),
    );
}

fn draw_control_center(ui: &mut Ui, state: &AppState, palette: &Palette, now_ms: u64) {
    ui.rrect(0.0, 0.0, OVERLAY_W, OVERLAY_H, 26.0, PLAYER_BG);
    ui.stroke_rrect(
        0.5,
        0.5,
        OVERLAY_W - 1.0,
        OVERLAY_H - 1.0,
        26.0,
        1.0,
        PLAYER_BORDER,
    );
    ui.text("归巢", 28.0, 22.0, font(22, 700), rgb(PLAYER_TEXT));
    ui.text("控制中心", 91.0, 30.0, font(11, 500), rgb(PLAYER_MUTED));
    ui.text("设备与媒体", 648.0, 28.0, font(9, 400), rgb(PLAYER_MUTED));
    let cc = &state.ui.control_center;
    tile(
        ui,
        CardRect {
            x: 28.0,
            y: 70.0,
            width: 220.0,
            height: 120.0,
        },
        "音量",
        &format!("{}%", cc.volume.map(|v| (v * 100.0) as u32).unwrap_or(0)),
        palette,
    );
    tile(
        ui,
        CardRect {
            x: 264.0,
            y: 70.0,
            width: 220.0,
            height: 120.0,
        },
        "亮度",
        &format!("{}%", cc.brightness.unwrap_or(0)),
        palette,
    );
    tile(
        ui,
        CardRect {
            x: 500.0,
            y: 70.0,
            width: 232.0,
            height: 120.0,
        },
        "电源模式",
        ["平衡", "节能", "高性能"][cc.power_mode.min(2)],
        palette,
    );
    slider(ui, 42.0, 156.0, 192.0, cc.volume.unwrap_or(0.0), palette);
    slider(
        ui,
        278.0,
        156.0,
        192.0,
        cc.brightness.unwrap_or(0) as f32 / 100.0,
        palette,
    );
    draw_media_card(
        ui,
        cc.media.as_ref(),
        now_ms,
        cc.audio_bands.as_ref(),
        cc.audio_available,
    );
    tile(
        ui,
        CardRect {
            x: 504.0,
            y: 206.0,
            width: 228.0,
            height: 130.0,
        },
        "桌面监听",
        if cc.watch_enabled { "开启" } else { "关闭" },
        palette,
    );
    tile(
        ui,
        CardRect {
            x: 28.0,
            y: 352.0,
            width: 228.0,
            height: 120.0,
        },
        "资讯雷达",
        if cc.radar_enabled { "开启" } else { "关闭" },
        palette,
    );
    draw_media_controls(
        ui,
        cc.media.as_ref().map(|m| m.playing).unwrap_or(false),
        cc.media.is_some(),
    );
    ui.text("Esc 关闭", 28.0, 514.0, font(11, 400), rgb(PLAYER_MUTED));
}

fn draw_media_card(
    ui: &mut Ui,
    media: Option<&crate::app::MediaState>,
    now_ms: u64,
    audio_bands: Option<&[u8; crate::app::AUDIO_BAND_COUNT]>,
    audio_available: Option<bool>,
) {
    let rect = CardRect {
        x: 28.0,
        y: 206.0,
        width: 460.0,
        height: 130.0,
    };
    ui.rrect(rect.x, rect.y, rect.width, rect.height, 14.0, PLAYER_BG);
    ui.stroke_rrect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        14.0,
        1.0,
        PLAYER_BORDER,
    );
    ui.text(
        "正在播放",
        rect.x + 14.0,
        rect.y + 14.0,
        font(10, 500),
        rgb(PLAYER_MUTED),
    );
    draw_pixel_record(
        ui,
        rect.x + 18.0,
        rect.y + 38.0,
        media.map(|m| m.playing).unwrap_or(false),
        now_ms,
    );

    let (title, artist, playing) = match media {
        Some(media) if !media.title.trim().is_empty() => (
            media.title.trim(),
            if media.artist.trim().is_empty() {
                "未知艺人"
            } else {
                media.artist.trim()
            },
            media.playing,
        ),
        _ => ("没有活动的播放会话", "打开音乐应用后可在此控制", false),
    };
    ui.text(
        &ellipsis(title, 34),
        rect.x + 104.0,
        rect.y + 50.0,
        font(14, 600),
        rgb(PLAYER_TEXT),
    );
    ui.text(
        &ellipsis(artist, 38),
        rect.x + 104.0,
        rect.y + 71.0,
        font(10, 400),
        rgb(PLAYER_MUTED),
    );
    ui.text(
        if playing {
            match (audio_available, audio_bands.is_some()) {
                (Some(false), _) => "扬声器不可用  ·  媒体仍可控制",
                (Some(true), true) => "真实音频频谱  ·  正在播放",
                (Some(true), false) => "等待扬声器音频  ·  正在播放",
                (None, _) => "正在连接扬声器音频…",
            }
        } else if media.is_none() {
            "等待媒体会话  ·  打开音乐应用后显示频谱"
        } else {
            "像素频谱  ·  已暂停"
        },
        rect.x + 104.0,
        rect.y + 92.0,
        font(9, 500),
        rgb(PLAYER_MINT),
    );
    draw_pixel_spectrum(ui, rect.x + 104.0, rect.y + 116.0, 24, audio_bands);
}

fn draw_pixel_record(ui: &mut Ui, x: f32, y: f32, playing: bool, now_ms: u64) {
    let cell = 6.0;
    ui.rrect(x, y, 72.0, 72.0, 8.0, PLAYER_SURFACE);
    let color = if playing { PLAYER_MINT } else { PLAYER_MUTED };
    let pixels: [(u8, u8); 22] = [
        (4, 0),
        (5, 0),
        (3, 1),
        (6, 1),
        (2, 2),
        (7, 2),
        (1, 3),
        (8, 3),
        (1, 4),
        (3, 4),
        (4, 4),
        (5, 4),
        (6, 4),
        (8, 4),
        (1, 5),
        (8, 5),
        (2, 6),
        (7, 6),
        (3, 7),
        (6, 7),
        (4, 8),
        (5, 8),
    ];
    let spin = if playing {
        ((now_ms / 160) % 4) as usize
    } else {
        0
    };
    for (index, (px, py)) in pixels.iter().enumerate() {
        let (px, py) = if index == 10 || index == 11 {
            let positions = [(4, 4), (5, 4), (5, 5), (4, 5)];
            positions[spin]
        } else {
            (*px, *py)
        };
        ui.rrect(
            x + 9.0 + px as f32 * cell,
            y + 8.0 + py as f32 * cell,
            cell - 1.0,
            cell - 1.0,
            0.0,
            color,
        );
    }
    ui.rrect(x + 8.0, y + 62.0, 56.0, 2.0, 0.0, PLAYER_BORDER);
}

fn pixel_bar_height(level: u8) -> f32 {
    2.0 + (level as f32 / 255.0) * 18.0
}

fn draw_pixel_spectrum(
    ui: &mut Ui,
    x: f32,
    baseline: f32,
    count: usize,
    bands: Option<&[u8; crate::app::AUDIO_BAND_COUNT]>,
) {
    for index in 0..count {
        let level = bands
            .and_then(|values| values.get(index))
            .copied()
            .unwrap_or(0);
        let height = pixel_bar_height(level);
        let color = if index % 8 == 0 {
            PLAYER_AMBER
        } else {
            PLAYER_MINT
        };
        ui.rrect(
            x + index as f32 * 7.0,
            baseline - height,
            4.0,
            height,
            0.0,
            color,
        );
    }
}

fn draw_media_controls(ui: &mut Ui, playing: bool, available: bool) {
    let rect = CardRect {
        x: 272.0,
        y: 352.0,
        width: 460.0,
        height: 120.0,
    };
    ui.rrect(rect.x, rect.y, rect.width, rect.height, 14.0, PLAYER_BG);
    ui.stroke_rrect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        14.0,
        1.0,
        PLAYER_BORDER,
    );
    ui.text(
        "媒体控制",
        rect.x + 16.0,
        rect.y + 18.0,
        font(10, 500),
        rgb(PLAYER_MUTED),
    );
    let center_x = rect.x + rect.width * 0.5;
    let center_y = rect.y + 68.0;
    draw_transport_button(
        ui,
        center_x - 78.0,
        center_y,
        TransportIcon::Previous,
        false,
        available,
    );
    draw_transport_button(
        ui,
        center_x,
        center_y,
        if playing {
            TransportIcon::Pause
        } else {
            TransportIcon::Play
        },
        true,
        available,
    );
    draw_transport_button(
        ui,
        center_x + 78.0,
        center_y,
        TransportIcon::Next,
        false,
        available,
    );
    ui.text(
        "上一首",
        center_x - 100.0,
        rect.y + 105.0,
        font(8, 400),
        rgb(PLAYER_MUTED),
    );
    ui.text(
        if available {
            if playing {
                "暂停"
            } else {
                "播放"
            }
        } else {
            "无会话"
        },
        center_x - 20.0,
        rect.y + 105.0,
        font(8, 400),
        rgb(PLAYER_MUTED),
    );
    ui.text(
        "下一首",
        center_x + 57.0,
        rect.y + 105.0,
        font(8, 400),
        rgb(PLAYER_MUTED),
    );
}

#[derive(Clone, Copy)]
enum TransportIcon {
    Previous,
    Play,
    Pause,
    Next,
}

fn draw_transport_button(
    ui: &mut Ui,
    center_x: f32,
    center_y: f32,
    icon: TransportIcon,
    primary: bool,
    available: bool,
) {
    let bg = if !available {
        PLAYER_SURFACE
    } else if primary {
        PLAYER_MINT
    } else {
        PLAYER_SURFACE
    };
    let fg = if !available {
        PLAYER_MUTED
    } else if primary {
        PLAYER_BG
    } else {
        PLAYER_TEXT
    };
    ui.rrect(
        center_x - 23.0,
        center_y - 19.0,
        46.0,
        38.0,
        if primary { 12.0 } else { 10.0 },
        bg,
    );
    match icon {
        TransportIcon::Play => {
            for row in 0..7 {
                let width = (row + 1) as f32 * 3.0;
                ui.rrect(
                    center_x - 9.0,
                    center_y - 9.0 + row as f32 * 3.0,
                    width,
                    3.0,
                    0.0,
                    fg,
                );
            }
        }
        TransportIcon::Pause => {
            ui.rrect(center_x - 7.0, center_y - 10.0, 5.0, 20.0, 0.0, fg);
            ui.rrect(center_x + 2.0, center_y - 10.0, 5.0, 20.0, 0.0, fg);
        }
        TransportIcon::Previous | TransportIcon::Next => {
            let previous = matches!(icon, TransportIcon::Previous);
            let bar_x = if previous {
                center_x + 6.0
            } else {
                center_x - 9.0
            };
            ui.rrect(bar_x, center_y - 10.0, 3.0, 20.0, 0.0, fg);
            for row in 0..7 {
                let width = (row + 1) as f32 * 3.0;
                let x = if previous {
                    center_x + 3.0 - width
                } else {
                    center_x - 6.0
                };
                ui.rrect(x, center_y - 9.0 + row as f32 * 3.0, width, 3.0, 0.0, fg);
            }
        }
    }
}

fn draw_ingest_preview(ui: &mut Ui, state: &AppState, palette: &Palette) {
    let Some(preview) = state.ingest_preview.as_ref() else {
        ui.text(
            "正在生成归档预演…",
            28.0,
            28.0,
            font(20, 600),
            rgb(palette.text),
        );
        return;
    };
    ui.text("归档预演", 28.0, 24.0, font(22, 700), rgb(palette.text));
    ui.text(
        &format!(
            "{} 项将归档 · {} 项需检查 · 共 {}",
            preview.ready,
            preview.skipped,
            format_bytes(preview.total_bytes)
        ),
        28.0,
        58.0,
        font(12, 500),
        rgb(palette.muted),
    );
    if preview
        .items
        .iter()
        .any(|item| item.source.contains("DownloadStaging"))
    {
        ui.text(
            "来源：GeZi 下载暂存区 · 完成后可导入 NestDesk",
            42.0,
            79.0,
            font(9, 500),
            rgb(PLAYER_MINT),
        );
    }
    ui.rrect(28.0, 92.0, 704.0, 350.0, 14.0, palette.shelf);
    for (index, item) in preview.items.iter().take(9).enumerate() {
        let y = 105.0 + index as f32 * 34.0;
        let source = item
            .source
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&item.source);
        let color = if item.status == crate::fs_core::PreviewStatus::Ready {
            palette.text
        } else {
            (255, 194, 108, 255)
        };
        ui.text(&ellipsis(source, 27), 42.0, y, font(10, 500), rgb(color));
        ui.text(
            &ellipsis(item.group.as_deref().unwrap_or("—"), 12),
            225.0,
            y,
            font(9, 500),
            rgb(PLAYER_MINT),
        );
        ui.text(
            &ellipsis(item.destination.as_deref().unwrap_or("不执行"), 58),
            320.0,
            y,
            font(9, 400),
            rgb(palette.muted),
        );
        if let Some(reason) = item.reason.as_deref() {
            ui.text(
                &ellipsis(reason, 72),
                320.0,
                y + 13.0,
                font(8, 400),
                rgb(PLAYER_AMBER),
            );
        }
    }
    if preview.items.len() > 9 {
        ui.text(
            &format!("另有 {} 项，确认后继续处理", preview.items.len() - 9),
            42.0,
            426.0,
            font(9, 400),
            rgb(palette.muted),
        );
    }
    let can_archive = preview.ready > 0;
    let confirm = CardRect {
        x: 478.0,
        y: 464.0,
        width: 150.0,
        height: 42.0,
    };
    ui.rrect(
        confirm.x,
        confirm.y,
        confirm.width,
        confirm.height,
        10.0,
        if can_archive {
            palette.accent
        } else {
            palette.shelf
        },
    );
    ui.text(
        "确认归档",
        confirm.x + 43.0,
        confirm.y + 13.0,
        font(11, 600),
        if can_archive {
            crate::render::theme::accent_text(palette)
        } else {
            rgb(palette.text)
        },
    );
    let cancel = CardRect {
        x: 640.0,
        y: 464.0,
        width: 92.0,
        height: 42.0,
    };
    ui.rrect(
        cancel.x,
        cancel.y,
        cancel.width,
        cancel.height,
        10.0,
        palette.shelf,
    );
    ui.text(
        "取消",
        cancel.x + 30.0,
        cancel.y + 13.0,
        font(11, 500),
        rgb(palette.text),
    );
    let source_is_download_staging = preview
        .items
        .iter()
        .any(|item| item.source.contains("DownloadStaging"));
    if source_is_download_staging {
        ui.text(
            "GeZi 暂存下载 · 完成后回收件箱点「导入下载」",
            28.0,
            506.0,
            font(9, 500),
            rgb(PLAYER_MINT),
        );
    } else {
        ui.text(
            "预演不移动文件、不创建目录、不写 journal",
            28.0,
            520.0,
            font(9, 400),
            rgb(palette.muted),
        );
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn draw_settings(ui: &mut Ui, state: &AppState, palette: &Palette) {
    crate::ui::settings::draw_settings(ui, state, palette);
}

#[cfg(any())]
fn draw_settings_legacy(ui: &mut Ui, state: &AppState, palette: &Palette) {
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
        let col = index % 5;
        let row = index / 5;
        let r = CardRect {
            x: 28.0 + col as f32 * 142.0,
            y: 66.0 + row as f32 * 38.0,
            width: 132.0,
            height: 30.0,
        };
        if *tab == state.ui.settings_tab {
            ui.rrect(r.x, r.y, r.width, r.height, 8.0, palette.accent);
        } else {
            ui.rrect(r.x, r.y, r.width, r.height, 8.0, palette.shelf);
        }
        ui.text(
            tab_name(*tab),
            r.x + 10.0,
            r.y + 8.0,
            font(10, 600),
            rgb(palette.text),
        );
    }
    let body = CardRect {
        x: 28.0,
        y: 158.0,
        width: 704.0,
        height: 346.0,
    };
    ui.rrect(body.x, body.y, body.width, body.height, 14.0, palette.shelf);
    match state.ui.settings_tab {
        SettingsTab::Desktop => {
            ui.text(
                "桌面文件",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                &format!("当前散落 {} 项", state.snapshot.desktop_files),
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
            ui.text(
                "收取桌面 / 撤销上批 / 全部复原",
                body.x + 18.0,
                body.y + 82.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::Rules => {
            ui.text(
                "归纳规则",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            for (i, group) in state.settings.groups.iter().take(9).enumerate() {
                ui.text(
                    &format!("{}  ·  {}", group.name, group.exts.join(" ")),
                    body.x + 18.0,
                    body.y + 52.0 + i as f32 * 24.0,
                    font(10, 400),
                    rgb(palette.muted),
                );
            }
        }
        SettingsTab::Transactions => {
            ui.text(
                "事务批次",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                &format!(
                    "journal {} 条 · {} 字节",
                    state.snapshot.journal_len, state.snapshot.journal_bytes
                ),
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::Duplicates => {
            ui.text(
                "重复文件",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                "SHA-256 查重 · 归档前复验 · journal 可复原",
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::Radar => {
            ui.text(
                "资讯雷达",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                &format!(
                    "{} 个来源 · 每 {} 分钟",
                    state.settings.radar.feeds.len(),
                    state.settings.radar.interval_min
                ),
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::Space => {
            ui.text(
                "磁盘空间",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                "矩形树图 · 下钻 · 扩展名过滤",
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::Ai => {
            ui.text(
                "AI 语义分类",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                &format!(
                    "{} · {}",
                    state.settings.ai.base_url, state.settings.ai.model
                ),
                body.x + 18.0,
                body.y + 52.0,
                font(10, 400),
                rgb(palette.muted),
            );
            ui.text(
                "API Key 仅存本机，不写日志",
                body.x + 18.0,
                body.y + 82.0,
                font(10, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::Weekly => {
            ui.text(
                "归档周报",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                &format!("近 7 天归档 {} 个文件", state.weekly.archived_files),
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
        SettingsTab::More => {
            ui.text(
                "系统集成",
                body.x + 18.0,
                body.y + 18.0,
                font(14, 600),
                rgb(palette.text),
            );
            ui.text(
                "开机自启 · 右键整理 · 自动监听 · 主题",
                body.x + 18.0,
                body.y + 52.0,
                font(11, 400),
                rgb(palette.muted),
            );
        }
    }
    ui.text("Esc 关闭", 28.0, 514.0, font(11, 400), rgb(palette.muted));
}

fn slider(ui: &mut Ui, x: f32, y: f32, width: f32, value: f32, palette: &Palette) {
    let value = value.clamp(0.0, 1.0);
    let track = (palette.muted.0, palette.muted.1, palette.muted.2, 72);
    ui.rrect(x, y, width, 6.0, 3.0, track);
    ui.rrect(x, y, width * value, 6.0, 3.0, palette.accent);
    ui.circle(x + width * value, y + 3.0, 5.0, palette.accent);
    ui.circle(x + width * value, y + 3.0, 2.0, palette.card);
}

fn tile(ui: &mut Ui, rect: CardRect, title: &str, value: &str, palette: &Palette) {
    let edge = if palette.light { 56 } else { 72 };
    let value_color = if palette.light {
        PLAYER_TEXT
    } else {
        palette.text
    };
    let muted_color = if palette.light {
        PLAYER_MUTED
    } else {
        palette.muted
    };
    ui.rrect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        14.0,
        if palette.light {
            PLAYER_SURFACE
        } else {
            PLAYER_BG
        },
    );
    ui.stroke_rrect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        14.0,
        1.0,
        (palette.accent.0, palette.accent.1, palette.accent.2, edge),
    );
    ui.text(
        title,
        rect.x + 14.0,
        rect.y + 14.0,
        font(10, 400),
        rgb(muted_color),
    );
    ui.rrect(rect.x + 14.0, rect.y + 28.0, 22.0, 2.0, 0.0, palette.accent);
    ui.text(
        value,
        rect.x + 14.0,
        rect.y + 44.0,
        font(16, 600),
        rgb(value_color),
    );
}

fn media_transport_action(point: (f32, f32), available: bool) -> Option<OverlayAction> {
    if !available {
        return None;
    }
    let center_x = 272.0 + 460.0 * 0.5;
    let center_y = 352.0 + 68.0;
    let previous = CardRect {
        x: center_x - 78.0 - 23.0,
        y: center_y - 19.0,
        width: 46.0,
        height: 38.0,
    };
    let next = CardRect {
        x: center_x + 78.0 - 23.0,
        y: center_y - 19.0,
        width: 46.0,
        height: 38.0,
    };
    let play = CardRect {
        x: center_x - 23.0,
        y: center_y - 19.0,
        width: 46.0,
        height: 38.0,
    };
    if point_in_rect(point, previous) {
        Some(OverlayAction::MediaPrevious)
    } else if point_in_rect(point, next) {
        Some(OverlayAction::MediaNext)
    } else if point_in_rect(point, play) {
        Some(OverlayAction::MediaPlayPause)
    } else {
        None
    }
}

pub fn action_at(state: &AppState, point: (f32, f32)) -> Option<OverlayAction> {
    match state.ui.route {
        Route::Search => search_view(&state.ui.search_results, state.ui.selected_search)
            .rows
            .into_iter()
            .find_map(|(index, y)| {
                let row = CardRect {
                    x: 28.0,
                    y,
                    width: 704.0,
                    height: 38.0,
                };
                point_in_rect(point, row).then_some(OverlayAction::SelectSearch(index))
            }),
        Route::Welcome => welcome_action_at(point),
        Route::TextInput => {
            if point.1 >= 500.0 {
                Some(OverlayAction::SaveText)
            } else {
                None
            }
        }
        Route::ControlCenter => {
            if point_in_rect(
                point,
                CardRect {
                    x: 28.0,
                    y: 70.0,
                    width: 220.0,
                    height: 120.0,
                },
            ) {
                Some(OverlayAction::SetVolume(
                    ((point.0 - 28.0) / 220.0).clamp(0.0, 1.0),
                ))
            } else if point_in_rect(
                point,
                CardRect {
                    x: 264.0,
                    y: 70.0,
                    width: 220.0,
                    height: 120.0,
                },
            ) {
                Some(OverlayAction::SetBrightness(
                    (((point.0 - 264.0) / 220.0).clamp(0.0, 1.0) * 100.0) as u8,
                ))
            } else if point_in_rect(
                point,
                CardRect {
                    x: 500.0,
                    y: 70.0,
                    width: 232.0,
                    height: 120.0,
                },
            ) {
                Some(OverlayAction::CyclePower)
            } else if point_in_rect(
                point,
                CardRect {
                    x: 504.0,
                    y: 206.0,
                    width: 228.0,
                    height: 130.0,
                },
            ) {
                Some(OverlayAction::ToggleWatch)
            } else if point_in_rect(
                point,
                CardRect {
                    x: 28.0,
                    y: 352.0,
                    width: 228.0,
                    height: 120.0,
                },
            ) {
                Some(OverlayAction::ToggleRadar)
            } else if point_in_rect(
                point,
                CardRect {
                    x: 272.0,
                    y: 352.0,
                    width: 460.0,
                    height: 120.0,
                },
            ) {
                media_transport_action(point, state.ui.control_center.media.is_some())
            } else {
                None
            }
        }
        Route::IngestPreview => {
            if !state
                .ingest_preview
                .as_ref()
                .is_some_and(|preview| preview.ready > 0)
            {
                if point_in_rect(
                    point,
                    CardRect {
                        x: 640.0,
                        y: 464.0,
                        width: 92.0,
                        height: 42.0,
                    },
                ) {
                    return Some(OverlayAction::CancelIngestPreview);
                }
                return None;
            }
            if point_in_rect(
                point,
                CardRect {
                    x: 478.0,
                    y: 464.0,
                    width: 150.0,
                    height: 42.0,
                },
            ) {
                Some(OverlayAction::ConfirmIngestPreview)
            } else if point_in_rect(
                point,
                CardRect {
                    x: 640.0,
                    y: 464.0,
                    width: 92.0,
                    height: 42.0,
                },
            ) {
                Some(OverlayAction::CancelIngestPreview)
            } else {
                None
            }
        }
        Route::Settings => crate::ui::settings::action_at(state, point),
        Route::Desktop => None,
    }
}

fn welcome_action_at(point: (f32, f32)) -> Option<OverlayAction> {
    if point_in_rect(
        point,
        CardRect {
            x: 48.0,
            y: 438.0,
            width: 220.0,
            height: 52.0,
        },
    ) {
        Some(OverlayAction::StartOnboarding)
    } else if point_in_rect(
        point,
        CardRect {
            x: 282.0,
            y: 438.0,
            width: 180.0,
            height: 52.0,
        },
    ) {
        Some(OverlayAction::DismissOnboarding)
    } else {
        None
    }
}

fn ellipsis(text: &str, max_chars: usize) -> String {
    let chars: Vec<_> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let mut result: String = chars
        .into_iter()
        .take(max_chars.saturating_sub(1))
        .collect();
    result.push('…');
    result
}

fn font(px: i32, weight: i32) -> Font {
    Font { px, weight }
}
fn rgb(c: (u8, u8, u8, u8)) -> (u8, u8, u8) {
    (c.0, c.1, c.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_bars_follow_real_band_levels() {
        assert_eq!(pixel_bar_height(0), 2.0);
        assert_eq!(pixel_bar_height(255), 20.0);
        assert!(pixel_bar_height(128) > pixel_bar_height(64));
    }

    #[test]
    fn control_center_transport_buttons_map_to_media_actions() {
        assert_eq!(
            media_transport_action((424.0, 420.0), true),
            Some(OverlayAction::MediaPrevious)
        );
        assert_eq!(
            media_transport_action((502.0, 420.0), true),
            Some(OverlayAction::MediaPlayPause)
        );
        assert_eq!(
            media_transport_action((580.0, 420.0), true),
            Some(OverlayAction::MediaNext)
        );
        assert_eq!(media_transport_action((502.0, 420.0), false), None);
        assert_eq!(media_transport_action((450.0, 420.0), true), None);
    }
}
