use nestdesk_native::app::{
    accent_hex, next_accent, AppState, DragState, NativeSettings, Route, SearchResult,
    SearchResultKind, SearchTarget, SurfaceId, ThemeId,
};
use nestdesk_native::fs_core::{Config, DeskItem, GroupStat};
use nestdesk_native::messages::{
    Effect, Event, Hotkey, MouseButton, TrayCommand, WindowEvent, WindowTarget,
};
use nestdesk_native::radar::FeedItem;
use nestdesk_native::render::theme::{accent_text, palette_with_accent, THEMES};
use nestdesk_native::shell::app_catalog::AppEntry;
use nestdesk_native::shell::search::{search, SearchSources};
use nestdesk_native::store::Store;
use nestdesk_native::ui::UiAction;
use std::path::PathBuf;

fn fresh(tag: &str) -> (PathBuf, Store, AppState) {
    let root = std::env::temp_dir().join(format!(
        "nestdesk-experience-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(root.join("desktop")).unwrap();
    std::fs::create_dir_all(root.join("inbox")).unwrap();
    let store = Store::new(data);
    let state = AppState::load(
        &store,
        Config {
            desktop: root.join("desktop"),
            inbox_root: root.join("inbox"),
            journal: root.join("journal.jsonl"),
            groups: None,
        },
    )
    .unwrap();
    (root, store, state)
}

fn click(state: &mut AppState, x: f32, y: f32, now_ms: u64) {
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Overlay,
            x,
            y,
            button: MouseButton::Left,
        }),
        now_ms,
    );
    state.reduce(
        Event::Window(WindowEvent::PointerUp {
            target: WindowTarget::Overlay,
            x,
            y,
            button: MouseButton::Left,
        }),
        now_ms + 1,
    );
}

#[test]
fn command_palette_empty_query_offers_actions_and_keyboard_navigation_wraps() {
    let (_root, _store, mut state) = fresh("palette");
    state.native.onboarding_done = true;
    state.ui.route = Route::Search;
    state.refresh_search_results();
    assert_eq!(state.ui.search_results.len(), 10);
    state.ui.route = Route::Desktop;
    state.reduce(Event::Hotkey(Hotkey::OpenSearch), 1);
    assert_eq!(state.ui.route, Route::Search);
    assert_eq!(state.ui.search_results.len(), 10);
    assert!(state
        .ui
        .search_results
        .iter()
        .all(|result| result.kind == SearchResultKind::Action));

    state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x26,
            target: WindowTarget::Overlay,
        }),
        2,
    );
    assert_eq!(state.ui.selected_search, 9);
    state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x28,
            target: WindowTarget::Overlay,
        }),
        3,
    );
    assert_eq!(state.ui.selected_search, 0);
    state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x1B,
            target: WindowTarget::Overlay,
        }),
        4,
    );
    assert_eq!(state.ui.route, Route::Desktop);
    state.reduce(Event::Tray(TrayCommand::OpenSearch), 5);
    assert_eq!(state.ui.route, Route::Search);
    assert_eq!(state.ui.search_results.len(), 10);
}

#[test]
fn command_palette_groups_mixed_results_and_handles_no_match() {
    let apps = vec![AppEntry {
        name: "NestDesk".into(),
        spec: "nestdesk".into(),
        icon: None,
    }];
    let files = vec![DeskItem {
        path: "C:/desktop/nest.txt".into(),
        name: "nest.txt".into(),
        size: 1,
        is_dir: false,
        group: "文档".into(),
    }];
    let nest = vec![GroupStat {
        group: "nest-group".into(),
        count: 1,
        bytes: 1,
        files: vec!["C:/inbox/nest.txt".into()],
    }];
    let todos = vec![nestdesk_native::app::TodoItem {
        text: "nest todo".into(),
        done: false,
        created: 1,
    }];
    let radar = vec![FeedItem {
        title: "nest news".into(),
        link: "https://example.test/nest".into(),
        summary: String::new(),
        source: "test".into(),
        ts: 1,
    }];
    let results = search(
        "nest",
        SearchSources {
            apps: &apps,
            files: &files,
            nest: &nest,
            todos: &todos,
            radar: &radar,
        },
        20,
    );
    assert_eq!(results.len(), 5);
    assert_eq!(results[0].kind, SearchResultKind::App);
    assert_eq!(results[1].kind, SearchResultKind::File);
    assert_eq!(results[2].kind, SearchResultKind::NestFile);
    assert_eq!(results[3].kind, SearchResultKind::Todo);
    assert_eq!(results[4].kind, SearchResultKind::Radar);
    assert!(search(
        "no-such-result",
        SearchSources {
            apps: &apps,
            files: &files,
            nest: &nest,
            todos: &todos,
            radar: &radar,
        },
        20,
    )
    .is_empty());
}

#[test]
fn focus_mode_persists_filters_hit_testing_and_animates() {
    let (_root, _store, mut state) = fresh("focus");
    state.native.onboarding_done = true;
    state.ui.route = Route::Desktop;
    let note = state.layout.cards[&SurfaceId::Note].rect;
    let shelf = state.layout.cards[&SurfaceId::Shelf].rect;
    let reduced = state.reduce(Event::Hotkey(Hotkey::ToggleFocus), 10);
    assert!(state.native.focus_mode);
    assert!(reduced
        .effects
        .iter()
        .any(|effect| matches!(effect, Effect::PersistNativeSettings(_))));
    assert!(state.is_animating());
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x: note.x + note.width * 0.5,
            y: note.y + note.height * 0.5,
            button: MouseButton::Left,
        }),
        11,
    );
    assert!(
        state.ui.drag.is_none(),
        "hidden cards must not capture input"
    );
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x: shelf.x + 24.0,
            y: shelf.y + 24.0,
            button: MouseButton::Left,
        }),
        12,
    );
    assert_eq!(
        state.ui.drag.as_ref().map(|drag| drag.surface),
        Some(SurfaceId::Shelf)
    );
    state.ui.drag = None;
    for now in 0..80 {
        state.reduce(Event::AnimationTick { now_ms: now * 16 }, 100 + now * 16);
    }
    assert_eq!(state.ui.focus_alpha, 0.0);
    assert!(!state.is_animating());

    state.todos.push(nestdesk_native::app::TodoItem {
        text: "hidden todo".into(),
        done: false,
        created: 1,
    });
    state.todos.push(nestdesk_native::app::TodoItem {
        text: "visible todo".into(),
        done: false,
        created: 2,
    });
    let todo = state.layout.cards[&SurfaceId::Todo].rect;
    state.desktop_pointer = Some((todo.x + 20.0, todo.y + 100.0));
    state.reduce(
        Event::Window(WindowEvent::Wheel {
            target: WindowTarget::Desktop,
            delta: -120,
        }),
        400,
    );
    assert_eq!(state.ui.todo_scroll, 0);

    state.native.reduced_motion = true;
    state.reduce(Event::Hotkey(Hotkey::ToggleFocus), 500);
    assert_eq!(state.ui.focus_alpha, 1.0);
    state.reduce(
        Event::Window(WindowEvent::Wheel {
            target: WindowTarget::Desktop,
            delta: -120,
        }),
        501,
    );
    assert_eq!(state.ui.todo_scroll, 1);
}

#[test]
fn accent_controls_validate_hex_and_persist_valid_colors() {
    let (_root, _store, mut state) = fresh("accent");
    state.native.onboarding_done = true;
    state.ui.route = Route::Settings;
    state.ui.settings_tab = nestdesk_native::app::SettingsTab::More;
    click(&mut state, 480.0, 419.0, 1);
    assert_eq!(state.ui.route, Route::TextInput);
    assert_eq!(
        state.ui.text_target,
        nestdesk_native::app::TextTarget::AccentHex
    );
    for ch in "ZZZZZZ".chars() {
        state.reduce(
            Event::Window(WindowEvent::Char {
                ch,
                target: WindowTarget::Overlay,
            }),
            2,
        );
    }
    state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x0D,
            target: WindowTarget::Overlay,
        }),
        3,
    );
    assert_eq!(state.native.accent, None);
    assert!(state
        .ui
        .toast
        .as_ref()
        .is_some_and(|toast| toast.text.contains("HEX")));
    assert_eq!(state.ui.route, Route::Settings);

    click(&mut state, 480.0, 419.0, 4);
    for ch in "#0A84FF".chars() {
        state.reduce(
            Event::Window(WindowEvent::Char {
                ch,
                target: WindowTarget::Overlay,
            }),
            5,
        );
    }
    let reduced = state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x0D,
            target: WindowTarget::Overlay,
        }),
        6,
    );
    assert_eq!(state.native.accent, Some((10, 132, 255)));
    assert!(reduced
        .effects
        .iter()
        .any(|effect| matches!(effect, Effect::PersistNativeSettings(_))));
    assert_eq!(accent_hex(state.native.accent), "#0A84FF");
}

#[test]
fn every_theme_and_accent_preset_has_accessible_accent_text() {
    for theme in THEMES {
        for preset in nestdesk_native::app::ACCENT_PRESETS {
            let palette = palette_with_accent(theme, Some(preset));
            let foreground = accent_text(&palette);
            let luminance = |channel: u8| {
                let value = channel as f64 / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            let luminance_of = |color: (u8, u8, u8)| {
                0.2126 * luminance(color.0)
                    + 0.7152 * luminance(color.1)
                    + 0.0722 * luminance(color.2)
            };
            let background = luminance_of((palette.accent.0, palette.accent.1, palette.accent.2));
            let text = luminance_of(foreground);
            let contrast = (background.max(text) + 0.05) / (background.min(text) + 0.05);
            assert!(contrast >= 4.5, "{theme:?} {preset:?} contrast={contrast}");
        }
    }
    assert_eq!(
        next_accent(None),
        Some(nestdesk_native::app::ACCENT_PRESETS[0])
    );
    assert_eq!(
        next_accent(Some(nestdesk_native::app::ACCENT_PRESETS[5])),
        Some(nestdesk_native::app::ACCENT_PRESETS[0])
    );
    for theme in ThemeId::ALL {
        assert_eq!(
            palette_with_accent(theme, Some((1, 2, 3))).accent,
            (1, 2, 3, 255)
        );
    }
}

#[test]
fn mixed_search_results_scroll_with_the_selection_without_leaving_the_viewport() {
    let kinds = [
        SearchResultKind::Action,
        SearchResultKind::App,
        SearchResultKind::File,
        SearchResultKind::NestFile,
        SearchResultKind::Todo,
        SearchResultKind::Radar,
    ];
    let results: Vec<_> = (0..20)
        .map(|index| SearchResult {
            title: format!("result-{index}"),
            subtitle: String::new(),
            kind: kinds[index % kinds.len()].clone(),
            target: SearchTarget::OpenPath(format!("C:/result-{index}")),
        })
        .collect();
    let first = nestdesk_native::overlay_ui::search_view(&results, 0);
    let last = nestdesk_native::overlay_ui::search_view(&results, 19);
    assert!(first.hidden && last.hidden);
    assert!(first.rows.len() < results.len() && last.rows.len() < results.len());
    assert!(last.rows.iter().any(|(index, _)| *index == 19));
    let rows: Vec<_> = first.rows.iter().chain(last.rows.iter()).collect();
    assert!(
        rows.iter()
            .all(|(_, y)| *y >= 147.99 && *y + 38.0 <= 514.01),
        "first={:?} last={:?}",
        first.rows,
        last.rows
    );
}

#[test]
fn todo_search_result_scrolls_the_target_row_into_view_and_closes_the_palette() {
    let (_root, _store, mut state) = fresh("todo-search");
    state.native.onboarding_done = true;
    for index in 0..12 {
        state.todos.push(nestdesk_native::app::TodoItem {
            text: format!("todo-{index}"),
            done: false,
            created: index,
        });
    }
    let old_z = state.layout.cards[&SurfaceId::Todo].z;
    state.ui.route = Route::Search;
    state.ui.search_results = vec![SearchResult {
        title: "todo-11".into(),
        subtitle: "待办".into(),
        kind: SearchResultKind::Todo,
        target: SearchTarget::ShowTodo(11),
    }];
    state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x0D,
            target: WindowTarget::Overlay,
        }),
        1,
    );
    assert_eq!(state.ui.route, Route::Desktop);
    assert_eq!(state.ui.todo_scroll, 11);
    assert!(state.layout.cards[&SurfaceId::Todo].z > old_z);
    let rect = state.layout.cards[&SurfaceId::Todo].rect;
    assert_eq!(
        nestdesk_native::ui::widgets::widget_action_at(
            SurfaceId::Todo,
            rect,
            (rect.x + 12.0, rect.y + 92.0),
            &state,
        ),
        Some(UiAction::ToggleTodo(11))
    );
}

#[test]
fn todo_search_normalizes_extreme_z_order_without_overflow() {
    let (_root, _store, mut state) = fresh("todo-z-overflow");
    state.native.onboarding_done = true;
    state.todos.push(nestdesk_native::app::TodoItem {
        text: "overflow".into(),
        done: false,
        created: 1,
    });
    state.layout.cards.get_mut(&SurfaceId::Note).unwrap().z = u32::MAX;
    state.ui.route = Route::Search;
    state.ui.search_results = vec![SearchResult {
        title: "overflow".into(),
        subtitle: "待办".into(),
        kind: SearchResultKind::Todo,
        target: SearchTarget::ShowTodo(0),
    }];
    state.reduce(
        Event::Window(WindowEvent::Key {
            vk: 0x0D,
            target: WindowTarget::Overlay,
        }),
        1,
    );
    assert!(
        state.layout.cards[&SurfaceId::Todo].z
            > state
                .layout
                .cards
                .iter()
                .filter(|(surface, _)| **surface != SurfaceId::Todo)
                .map(|(_, card)| card.z)
                .max()
                .unwrap_or(0)
    );
}

#[test]
fn focus_toggle_cancels_drag_and_blocks_hidden_cards_until_fade_in_finishes() {
    let (_root, _store, mut state) = fresh("focus-fade-hit");
    state.native.onboarding_done = true;
    state.native.focus_mode = true;
    state.ui.focus_alpha = 0.0;
    let note = state.layout.cards[&SurfaceId::Note].rect;
    state.ui.drag = Some(DragState {
        surface: SurfaceId::Note,
        offset: (0.0, 0.0),
        start: (note.x, note.y),
        button: MouseButton::Left,
        moved: false,
    });
    state.reduce(Event::Hotkey(Hotkey::ToggleFocus), 1);
    assert!(!state.native.focus_mode);
    assert!(state.ui.drag.is_none());
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x: note.x + 20.0,
            y: note.y + 20.0,
            button: MouseButton::Left,
        }),
        2,
    );
    assert!(state.ui.drag.is_none());
    for now in 0..40 {
        state.reduce(Event::AnimationTick { now_ms: now * 16 }, 3 + now * 16);
    }
    state.reduce(
        Event::Window(WindowEvent::PointerDown {
            target: WindowTarget::Desktop,
            x: note.x + 20.0,
            y: note.y + 20.0,
            button: MouseButton::Left,
        }),
        1000,
    );
    assert_eq!(
        state.ui.drag.as_ref().map(|drag| drag.surface),
        Some(SurfaceId::Note)
    );
}

#[test]
fn invalid_accent_json_only_resets_the_accent_field() {
    let (root, store, _state) = fresh("accent-corruption");
    std::fs::write(
        root.join("data/native-settings.json"),
        r#"{"schema_version":2,"onboarding_done":true,"focus_mode":true,"wallpaper":{"preset":"aurora","custom_path":null},"accent":[999,0,0]}"#,
    )
    .unwrap();
    let loaded = store.load_native_settings();
    assert_eq!(loaded.accent, None);
    assert!(loaded.focus_mode);
    assert!(loaded.onboarding_done);
    assert_eq!(loaded.wallpaper.preset, "aurora");
    assert_eq!(
        nestdesk_native::render::theme::readable_text_on((255, 212, 0)),
        (0, 0, 0)
    );
}

#[test]
fn onboarding_is_first_run_only_and_old_configs_do_not_force_it() {
    let (_root, store, mut state) = fresh("onboarding");
    assert_eq!(state.ui.route, Route::Welcome);
    click(&mut state, 350.0, 460.0, 1);
    assert_eq!(state.ui.route, Route::Desktop);
    assert!(state.native.onboarding_done);
    store.save_native_settings(&state.native).unwrap();
    let reloaded = AppState::load(
        &store,
        Config {
            desktop: _root.join("desktop"),
            inbox_root: _root.join("inbox"),
            journal: _root.join("journal.jsonl"),
            groups: None,
        },
    )
    .unwrap();
    assert_eq!(reloaded.ui.route, Route::Desktop);

    let old: NativeSettings = serde_json::from_str(r#"{"schema_version":2}"#).unwrap();
    assert!(old.onboarding_done);
    assert!(!old.focus_mode);
    assert_eq!(old.accent, None);
}
