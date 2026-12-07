#![allow(dead_code)]
#![allow(clippy::too_many_arguments, clippy::upper_case_acronyms)]

#[path = "ui_support/mod.rs"]
mod support;

pub use support::{ai, app, disk, fs_core, messages, overlay_ui, radar, render, settings};

#[path = "../src/ui/mod.rs"]
mod ui;

use app::{CardRect, NativeSettings, SurfaceId};
use messages::WindowPlacement;
use std::collections::HashMap;
use ui::layout::{clamp_card_to_bounds, clamp_to_monitors, hit_test, migrate_legacy_layout};
use ui::shelf::{action_at, action_at_with_button, draw_shelf};
use ui::widgets::{draw_widget, widget_action_at, widget_dirty_key};
use ui::{ShelfAction, UiAction};

fn rect(x: f32, y: f32, width: f32, height: f32) -> CardRect {
    CardRect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn legacy_migration_uses_frozen_six_card_dip_layout() {
    let layout = migrate_legacy_layout(&HashMap::new(), &NativeSettings::default());

    assert_eq!(layout.schema_version, 2);
    assert_eq!(layout.cards.len(), 6);
    assert_eq!(
        layout.cards[&SurfaceId::Shelf].rect,
        rect(60.0, 60.0, 360.0, 520.0)
    );
    assert_eq!(
        layout.cards[&SurfaceId::Clock].rect,
        rect(440.0, 60.0, 220.0, 150.0)
    );
    assert_eq!(
        layout.cards[&SurfaceId::Sysmon].rect,
        rect(440.0, 230.0, 300.0, 220.0)
    );
    assert_eq!(
        layout.cards[&SurfaceId::Note].rect,
        rect(440.0, 470.0, 260.0, 240.0)
    );
    assert_eq!(
        layout.cards[&SurfaceId::Todo].rect,
        rect(760.0, 60.0, 260.0, 260.0)
    );
    assert_eq!(
        layout.cards[&SurfaceId::Radar].rect,
        rect(760.0, 340.0, 300.0, 220.0)
    );
}

#[test]
fn legacy_migration_preserves_relative_surface_geometry() {
    let mut legacy = HashMap::new();
    legacy.insert(
        "shelf".to_string(),
        WindowPlacement {
            x: 900,
            y: 40,
            width: 460,
            height: 640,
        },
    );
    legacy.insert(
        "clock".to_string(),
        WindowPlacement {
            x: 1400,
            y: 40,
            width: 240,
            height: 150,
        },
    );

    let layout = migrate_legacy_layout(&legacy, &NativeSettings::default());

    assert_eq!(layout.desktop.x, 900);
    assert_eq!(layout.desktop.y, 40);
    assert_eq!(layout.desktop.width, 740);
    assert_eq!(layout.desktop.height, 640);
    assert_eq!(
        layout.cards[&SurfaceId::Shelf].rect,
        rect(0.0, 0.0, 460.0, 640.0)
    );
    assert_eq!(
        layout.cards[&SurfaceId::Clock].rect,
        rect(500.0, 0.0, 240.0, 150.0)
    );
}

#[test]
fn hit_test_prefers_highest_z_and_ignores_empty_rects() {
    let mut layout = migrate_legacy_layout(&HashMap::new(), &NativeSettings::default());
    layout.cards.insert(
        SurfaceId::Clock,
        app::CardLayout {
            rect: rect(60.0, 60.0, 360.0, 520.0),
            z: 99,
        },
    );
    layout.cards.insert(
        SurfaceId::Radar,
        app::CardLayout {
            rect: rect(-500.0, -500.0, 0.0, 0.0),
            z: 100,
        },
    );

    assert_eq!(hit_test(&layout, (70.0, 70.0)), Some(SurfaceId::Clock));
    assert_eq!(hit_test(&layout, (400.0, 70.0)), Some(SurfaceId::Clock));
    assert_eq!(hit_test(&layout, (0.0, 0.0)), None);
}

#[test]
fn clamp_card_keeps_minimum_visible_area_inside_desktop() {
    let bounds = rect(0.0, 0.0, 800.0, 600.0);
    let clamped = clamp_card_to_bounds(rect(780.0, 590.0, 200.0, 120.0), bounds);

    assert!(clamped.x >= 0.0 && clamped.x + clamped.width <= 800.0);
    assert!(clamped.y >= 0.0 && clamped.y + clamped.height <= 600.0);
    assert!(clamped.x + clamped.width - clamped.x.max(0.0) >= 40.0);
    assert!(clamped.y + clamped.height - clamped.y.max(0.0) >= 40.0);
}

#[test]
fn clamp_to_monitors_recovers_minimized_desktop_placement() {
    let mut layout = migrate_legacy_layout(&HashMap::new(), &NativeSettings::default());
    layout.desktop = WindowPlacement {
        x: -32_000,
        y: -32_000,
        width: 1280,
        height: 800,
    };

    clamp_to_monitors(&mut layout);

    assert!(layout.desktop.x > -30_000);
    assert!(layout.desktop.y > -30_000);
    assert!(layout.desktop.width >= 120);
    assert!(layout.desktop.height >= 80);
    assert_eq!(layout.monitor_by_surface.len(), 6);
}

fn shelf_state() -> app::AppState {
    let mut state = app::AppState::empty();
    state.snapshot.desktop_files = 7;
    state.snapshot.inbox_total = 3;
    state.snapshot.journal_len = 2;
    state.snapshot.journal_bytes = 4096;
    state.snapshot.inbox.push(fs_core::GroupStat {
        group: "图片".to_string(),
        count: 2,
        bytes: 3072,
        files: vec![
            "C:\\Nest\\收件箱\\图片\\a.png".to_string(),
            "C:\\Nest\\收件箱\\图片\\b.png".to_string(),
        ],
    });
    state.snapshot.inbox.push(fs_core::GroupStat {
        group: "文档".to_string(),
        count: 1,
        bytes: 1024,
        files: vec!["C:\\Nest\\收件箱\\文档\\c.pdf".to_string()],
    });
    state
}

#[test]
fn shelf_hit_test_returns_drag_buttons_groups_and_file_actions() {
    let mut state = shelf_state();
    let rect = rect(60.0, 60.0, 360.0, 520.0);

    assert_eq!(
        action_at(&state, rect, (80.0, 75.0)),
        Some(ShelfAction::DragSurface(SurfaceId::Shelf))
    );
    assert_eq!(
        action_at(&state, rect, (80.0, 112.0)),
        Some(ShelfAction::PreviewDesktop)
    );
    assert_eq!(
        action_at(&state, rect, (190.0, 112.0)),
        Some(ShelfAction::PreviewDownloads)
    );
    assert_eq!(
        action_at(&state, rect, (270.0, 112.0)),
        Some(ShelfAction::UndoLast)
    );
    assert_eq!(
        action_at(&state, rect, (350.0, 112.0)),
        Some(ShelfAction::UndoAll)
    );
    assert_eq!(
        action_at(&state, rect, (80.0, 160.0)),
        Some(ShelfAction::ToggleGroup("图片".to_string()))
    );

    state.ui.shelf_expanded.insert("图片".to_string());
    assert_eq!(
        action_at_with_button(&state, rect, (80.0, 180.0), false),
        Some(ShelfAction::OpenPath(
            "C:\\Nest\\收件箱\\图片\\a.png".to_string()
        ))
    );
    assert_eq!(
        action_at_with_button(&state, rect, (80.0, 180.0), true),
        Some(ShelfAction::RevealPath(
            "C:\\Nest\\收件箱\\图片\\a.png".to_string()
        ))
    );
    assert_eq!(action_at(&state, rect, (0.0, 0.0)), None);
}

#[test]
fn settings_hit_test_maps_desktop_actions_to_the_visible_rows() {
    let mut state = app::AppState::empty();
    state.ui.settings_tab = app::SettingsTab::Desktop;

    assert_eq!(
        ui::settings::action_at(&state, (378.0, 239.0)),
        Some(overlay_ui::OverlayAction::CollectDesktop)
    );
    assert_eq!(
        ui::settings::action_at(&state, (378.0, 275.0)),
        Some(overlay_ui::OverlayAction::UndoLast)
    );
    assert_eq!(
        ui::settings::action_at(&state, (378.0, 311.0)),
        Some(overlay_ui::OverlayAction::UndoAll)
    );
    assert_eq!(
        ui::settings::action_at(&state, (378.0, 347.0)),
        Some(overlay_ui::OverlayAction::CycleTheme)
    );
    assert_eq!(
        ui::settings::action_at(&state, (378.0, 383.0)),
        Some(overlay_ui::OverlayAction::CycleWallpaper)
    );
    assert_eq!(
        ui::settings::action_at(&state, (378.0, 419.0)),
        Some(overlay_ui::OverlayAction::PickWallpaper)
    );
    assert_eq!(
        ui::settings::action_at(&state, (378.0, 455.0)),
        Some(overlay_ui::OverlayAction::ResetWallpaper)
    );
}

#[test]
fn shelf_draws_real_snapshot_counts_and_group_names() {
    use render::{DrawOp, Palette, TextRenderer, Ui};
    use std::marker::PhantomData;
    use tiny_skia::{Pixmap, PixmapMut};

    let state = shelf_state();
    let rect = rect(60.0, 60.0, 360.0, 520.0);
    let palette = Palette::test_palette();
    let mut pixmap = Pixmap::new(400, 600).unwrap();
    let mut text = TextRenderer::new();
    let mut pm = PixmapMut::from_bytes(pixmap.data_mut(), 400, 600).unwrap();
    let mut ui = Ui {
        ops: Vec::new(),
        pm: &mut pm,
        text: &mut text,
        scale: 1.0,
        palette: &palette,
        _lifetime: PhantomData,
    };

    draw_shelf(&mut ui, rect, &state, &palette);
    let texts: Vec<&str> = ui
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();

    assert!(texts.iter().any(|s| s.contains("图片")));
    assert!(texts.iter().any(|s| s.contains("文档")));
    assert!(texts.iter().any(|s| s.contains("桌面散落 7")));
    assert!(texts.iter().any(|s| s.contains("已归档 3")));
    assert!(texts.iter().any(|s| s.contains("journal 2 条")));
}

#[test]
fn clock_dirty_key_tracks_five_second_bucket_and_date_but_not_unrelated_state() {
    let mut state = app::AppState::empty();
    let first = widget_dirty_key(SurfaceId::Clock, &state, 1_700_000_000_000);
    assert_eq!(
        first,
        widget_dirty_key(SurfaceId::Clock, &state, 1_700_000_004_999)
    );
    assert_ne!(
        first,
        widget_dirty_key(SurfaceId::Clock, &state, 1_700_000_005_000)
    );
    assert_ne!(
        first,
        widget_dirty_key(SurfaceId::Clock, &state, 1_700_086_400_000)
    );

    state.sysmon.cpu = 0.5;
    assert_eq!(
        first,
        widget_dirty_key(SurfaceId::Clock, &state, 1_700_000_000_002)
    );
}

#[test]
fn sysmon_dirty_key_includes_every_visible_metric() {
    let mut state = app::AppState::empty();
    state.sysmon.cpu = 0.25;
    state.sysmon.mem_total = 1024;
    state.sysmon.mem_used = 512;
    state.sysmon.cores = vec![0.1, 0.2];
    state.sysmon.net_down = 1024;
    state.sysmon.net_up = 2048;
    state.sysmon.disk = Some(disk::DriveSpace {
        drive: "C:".to_string(),
        total: 4096,
        free: 1024,
        used: 3072,
        pct: 75.0,
    });
    state.sysmon.battery = Some(app::BatteryState {
        percent: 80,
        ac: false,
        charging: false,
    });
    let first = widget_dirty_key(SurfaceId::Sysmon, &state, 1_000);

    state.sysmon.cpu = 0.26;
    assert_ne!(first, widget_dirty_key(SurfaceId::Sysmon, &state, 1_000));
    state.sysmon.cpu = 0.25;
    state.sysmon.cores[1] = 0.21;
    assert_ne!(first, widget_dirty_key(SurfaceId::Sysmon, &state, 1_000));
    state.sysmon.cores[1] = 0.2;
    state.sysmon.net_down = 1025;
    assert_ne!(first, widget_dirty_key(SurfaceId::Sysmon, &state, 1_000));
    state.sysmon.net_down = 1024;
    state.sysmon.battery.as_mut().unwrap().percent = 79;
    assert_ne!(first, widget_dirty_key(SurfaceId::Sysmon, &state, 1_000));
}

#[test]
fn note_todo_and_radar_dirty_keys_track_visible_content() {
    let mut state = app::AppState::empty();
    state.note = "first".to_string();
    state.todos.push(app::TodoItem {
        text: "task".to_string(),
        done: false,
        created: 1,
    });
    state.radar.items.push(radar::FeedItem {
        title: "news".to_string(),
        link: "https://example.test".to_string(),
        summary: String::new(),
        source: "feed".to_string(),
        ts: 1,
    });

    let note = widget_dirty_key(SurfaceId::Note, &state, 0);
    let todo = widget_dirty_key(SurfaceId::Todo, &state, 0);
    let radar = widget_dirty_key(SurfaceId::Radar, &state, 0);

    state.note = "second".to_string();
    assert_ne!(note, widget_dirty_key(SurfaceId::Note, &state, 0));
    state.note = "first".to_string();
    state.todos[0].done = true;
    assert_ne!(todo, widget_dirty_key(SurfaceId::Todo, &state, 0));
    state.todos[0].done = false;
    state.radar.items[0].title = "newer".to_string();
    assert_ne!(radar, widget_dirty_key(SurfaceId::Radar, &state, 0));
}

fn collect_widget_ops_in_rect(
    surface: SurfaceId,
    state: &app::AppState,
    rect: CardRect,
) -> Vec<render::DrawOp> {
    use render::{Palette, TextRenderer, Ui};
    use std::marker::PhantomData;
    use tiny_skia::{Pixmap, PixmapMut};

    let palette = Palette::test_palette();
    let mut pixmap = Pixmap::new(320, 260).unwrap();
    let mut text = TextRenderer::new();
    let mut pm = PixmapMut::from_bytes(pixmap.data_mut(), 320, 260).unwrap();
    let mut ui = Ui {
        ops: Vec::new(),
        pm: &mut pm,
        text: &mut text,
        scale: 1.0,
        palette: &palette,
        _lifetime: PhantomData,
    };
    draw_widget(&mut ui, surface, rect, state, &palette);
    ui.ops
}

fn collect_widget_ops(surface: SurfaceId, state: &app::AppState) -> Vec<String> {
    collect_widget_ops_in_rect(surface, state, rect(0.0, 0.0, 320.0, 260.0))
        .into_iter()
        .filter_map(|op| match op {
            render::DrawOp::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn zero_size_widgets_draw_nothing() {
    let state = app::AppState::empty();
    for surface in SurfaceId::ALL {
        assert!(
            collect_widget_ops_in_rect(surface, &state, rect(10.0, 10.0, 0.0, 0.0)).is_empty(),
            "{surface:?} painted into an empty rect"
        );
    }
}

#[test]
fn widgets_draw_their_visible_state_and_radar_limits_to_six() {
    let mut state = app::AppState::empty();
    state.note = "remember this".to_string();
    state.todos.push(app::TodoItem {
        text: "ship it".to_string(),
        done: true,
        created: 1,
    });
    for i in 0..7 {
        state.radar.items.push(radar::FeedItem {
            title: format!("headline {i}"),
            link: format!("https://example.test/{i}"),
            summary: String::new(),
            source: "feed".to_string(),
            ts: i,
        });
    }

    let clock = collect_widget_ops(SurfaceId::Clock, &state).join("\n");
    assert!(clock.contains(':'));
    assert!(clock.contains("周"));

    let sysmon = collect_widget_ops(SurfaceId::Sysmon, &state).join("\n");
    assert!(sysmon.contains("CPU"));
    assert!(sysmon.contains("内存"));
    assert!(sysmon.contains("网络"));

    let note = collect_widget_ops(SurfaceId::Note, &state).join("\n");
    assert!(note.contains("remember this"));

    let todo = collect_widget_ops(SurfaceId::Todo, &state).join("\n");
    assert!(todo.contains("ship it"));
    assert!(todo.contains("记一条"));

    let radar = collect_widget_ops(SurfaceId::Radar, &state).join("\n");
    assert!(radar.contains("headline 0"));
    assert!(radar.contains("headline 5"));
    assert!(!radar.contains("headline 6"));
}

#[test]
fn widget_actions_expose_title_drag_todo_and_radar_intents() {
    let mut state = app::AppState::empty();
    state.todos.push(app::TodoItem {
        text: "task".to_string(),
        done: false,
        created: 1,
    });
    state.radar.items.push(radar::FeedItem {
        title: "news".to_string(),
        link: "https://example.test/news".to_string(),
        summary: String::new(),
        source: "feed".to_string(),
        ts: 1,
    });
    let rect = rect(0.0, 0.0, 320.0, 260.0);

    assert_eq!(
        widget_action_at(SurfaceId::Clock, rect, (20.0, 15.0), &state),
        Some(UiAction::DragSurface(SurfaceId::Clock))
    );
    assert_eq!(
        widget_action_at(SurfaceId::Todo, rect, (20.0, 55.0), &state),
        Some(UiAction::FocusTodoInput)
    );
    assert_eq!(
        widget_action_at(SurfaceId::Todo, rect, (20.0, 100.0), &state),
        Some(UiAction::ToggleTodo(0))
    );
    assert_eq!(
        widget_action_at(SurfaceId::Radar, rect, (20.0, 55.0), &state),
        Some(UiAction::OpenRadar("https://example.test/news".to_string()))
    );
}
