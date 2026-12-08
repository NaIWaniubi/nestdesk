// composition.rs — v2 composition root：状态机、worker、窗口、渲染、背景采集的唯一装配点。
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use crate::app::AppState;
use crate::capture::backdrop::BackdropCapture;
use crate::core_service::CoreService;
use crate::messages::{Effect, Event, ScreenRect, WindowEvent, WindowPlacement};
use crate::render::{RenderInput, Renderer};
use crate::settings;
use crate::store::Store;
use crate::window_host::{PresentedFrame, WindowHost, WindowHostConfig};

fn should_capture_audio(
    route: crate::app::Route,
    paused: bool,
    auto_paused: bool,
    media_playing: bool,
) -> bool {
    route == crate::app::Route::ControlCenter && !paused && !auto_paused && media_playing
}

#[derive(Default)]
struct CompositionCpuMetrics {
    ui_cpu_ms_total: f64,
    desktop_render_cpu_ms_total: f64,
    overlay_render_cpu_ms_total: f64,
    dock_render_cpu_ms_total: f64,
}

impl CompositionCpuMetrics {
    fn render_cpu_ms_total(&self) -> f64 {
        self.desktop_render_cpu_ms_total
            + self.overlay_render_cpu_ms_total
            + self.dock_render_cpu_ms_total
    }
}

pub fn run_ui(args: &[String]) -> Result<(), String> {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    // Main-thread COM is STA for WIC and system controls. AppsFolder Shell
    // enumeration runs separately on its own short-lived MTA worker.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let data_dir =
        PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("NestDesk");
    let store = Store::new(data_dir);
    let cfg = settings::real_cfg();
    let mut state = AppState::load(&store, cfg.clone())?;
    if let Some(route) = arg_value(args, "--route") {
        match route {
            "search" => state.ui.route = crate::app::Route::Search,
            "settings" => state.ui.route = crate::app::Route::Settings,
            "control" => state.ui.route = crate::app::Route::ControlCenter,
            "preview" => {
                state.ui.route = crate::app::Route::IngestPreview;
                state.ingest_preview = Some(crate::fs_core::preview_ingest(&cfg, &[]));
            }
            "text-note" => {
                state.ui.route = crate::app::Route::TextInput;
                state.ui.text_target = crate::app::TextTarget::Note;
                state.ui.text_buffer = state.note.clone();
            }
            "text-todo" => {
                state.ui.route = crate::app::Route::TextInput;
                state.ui.text_target = crate::app::TextTarget::Todo;
                state.ui.text_buffer.clear();
            }
            _ => {}
        }
    }
    if state.ui.route == crate::app::Route::Search {
        state.refresh_search_results();
    }
    let native = state.native.clone();
    let mut layout = state.layout.clamped();
    let (sw, sh) = primary_screen_size();
    if layout.desktop.width > sw
        || layout.desktop.height > sh
        || layout.desktop.x < 0
        || layout.desktop.y < 0
    {
        layout.desktop = WindowPlacement {
            x: 0,
            y: 0,
            width: sw,
            height: sh,
        };
        layout = layout.clamped();
    }
    state.layout = layout.clone();
    refresh_dock_items(&mut state);
    // Window placements and UI coordinates are stored in physical pixels. Keep
    // the software renderer at 1:1 so high-DPI displays do not clip the fixed
    // overlay/dock layouts; DPI changes arrive as Resized events instead.
    let desktop_scale = 1.0;
    let overlay_scale = 1.0;
    let dock_scale = 1.0;

    let smoke_ms = arg_value(args, "--smoke-exit-after-ms").and_then(|s| s.parse::<u64>().ok());
    let metrics_path = arg_value(args, "--metrics").map(PathBuf::from);
    let screenshot_path = arg_value(args, "--screenshot").map(PathBuf::from);

    let (event_tx, event_rx) = mpsc::channel::<Event>();
    let _tray = crate::shell::tray::Tray::create(event_tx.clone())?;
    let core = CoreService::start(cfg, state.settings.clone(), event_tx.clone())?;
    let host_cfg = WindowHostConfig {
        desktop: layout.desktop,
        dock: layout.dock,
        overlay: WindowPlacement {
            x: 320,
            y: 180,
            width: 760,
            height: 560,
        },
        desktop_alpha: *state.settings.alpha.get("shelf").unwrap_or(&254) as u8,
        dock_alpha: 238,
    };
    let mut host = WindowHost::new(host_cfg, event_tx.clone())?;
    if state.ui.route != crate::app::Route::Desktop {
        let _ = host.focus_overlay();
    }
    let mut renderer = Renderer::new(layout.desktop.width, layout.desktop.height, desktop_scale)?;
    let mut overlay_renderer = Renderer::new(760, 560, overlay_scale)?;
    let mut dock_renderer = Renderer::new(
        layout.dock.width.max(1),
        layout.dock.height.max(1),
        dock_scale,
    )?;
    let mut backdrop = BackdropCapture::new(
        windows::Win32::Foundation::HWND::default(),
        ScreenRect {
            x: layout.desktop.x,
            y: layout.desktop.y,
            width: layout.desktop.width,
            height: layout.desktop.height,
        },
        native.glass.max_fps,
        &state.native.wallpaper,
    )?;

    let started = Instant::now();
    let start_ms = crate::fs_core::now_ms();
    let mut first_frame = true;
    let mut first_frame_ms = 0u64;
    let mut screenshot_done = false;
    let screenshot_delay_ms = arg_value(args, "--screenshot-after-ms")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(2000);
    let mut last_moved_save = None::<Instant>;
    let mut last_dock_refresh = Instant::now();
    let mut last_media_refresh = Instant::now();
    let mut last_fullscreen_check = Instant::now();
    let mut last_audio_attempt = Instant::now();
    let mut audio_worker = None::<crate::capture::audio::AudioWorker>;
    let mut surfaces_hidden = false;
    let mut cpu_metrics = CompositionCpuMetrics::default();

    submit(&core, &mut state, crate::messages::CommandPayload::Snapshot);
    submit(
        &core,
        &mut state,
        crate::messages::CommandPayload::DeskItems,
    );
    submit(
        &core,
        &mut state,
        crate::messages::CommandPayload::WeeklyReport,
    );

    host.run(|host, event| {
        let callback_started = Instant::now();
        if let Some(ms) = smoke_ms {
            if started.elapsed().as_millis() as u64 >= ms {
                let _ = host.request_close();
                cpu_metrics.ui_cpu_ms_total += callback_started.elapsed().as_secs_f64() * 1000.0;
                return true;
            }
        }
        if last_fullscreen_check.elapsed() >= std::time::Duration::from_secs(1) {
            state.ui.auto_paused = crate::shell::fullscreen::is_fullscreen_app(std::process::id());
            last_fullscreen_check = Instant::now();
        }
        let should_pause = state.ui.paused || state.ui.auto_paused;
        if should_pause != surfaces_hidden {
            if should_pause {
                let _ = host.set_visible(crate::messages::WindowTarget::Desktop, false);
                let _ = host.set_visible(crate::messages::WindowTarget::Dock, false);
            } else {
                let _ = host.set_visible(crate::messages::WindowTarget::Desktop, true);
                if state.native.dock.visible {
                    let _ = host.set_visible(crate::messages::WindowTarget::Dock, true);
                }
            }
            surfaces_hidden = should_pause;
        }
        if let Event::Window(WindowEvent::Moved { placement, .. }) = &event {
            state.layout.desktop = *placement;
            last_moved_save = Some(Instant::now());
        }
        let now_ms = crate::fs_core::now_ms();
        if matches!(&event, Event::Window(WindowEvent::DisplayChanged)) {
            crate::ui::layout::clamp_to_monitors(&mut state.layout);
            let _ = host.apply_layout(state.layout.desktop, state.layout.dock);
            let _ = store.save_native_layout(&state.layout);
            layout = state.layout.clone();
            backdrop.set_region(ScreenRect {
                x: layout.desktop.x,
                y: layout.desktop.y,
                width: layout.desktop.width,
                height: layout.desktop.height,
            });
        }
        while let Ok(ev) = event_rx.try_recv() {
            process_event(
                &mut state,
                &core,
                &store,
                host,
                ev,
                now_ms,
                &mut renderer,
                &mut overlay_renderer,
                &mut dock_renderer,
                &mut backdrop,
                &mut cpu_metrics,
                layout.desktop,
                desktop_scale,
                overlay_scale,
                dock_scale,
                &mut first_frame,
                &mut first_frame_ms,
            );
        }
        process_event(
            &mut state,
            &core,
            &store,
            host,
            event,
            now_ms,
            &mut renderer,
            &mut overlay_renderer,
            &mut dock_renderer,
            &mut backdrop,
            &mut cpu_metrics,
            layout.desktop,
            desktop_scale,
            overlay_scale,
            dock_scale,
            &mut first_frame,
            &mut first_frame_ms,
        );
        let media_playing = state
            .ui
            .control_center
            .media
            .as_ref()
            .map(|media| media.playing)
            .unwrap_or(false);
        let audio_active = should_capture_audio(
            state.ui.route,
            state.ui.paused,
            state.ui.auto_paused,
            media_playing,
        );
        if audio_active
            && audio_worker.is_none()
            && last_audio_attempt.elapsed() >= std::time::Duration::from_secs(2)
        {
            state.ui.control_center.audio_bands = None;
            state.ui.control_center.audio_available = None;
            audio_worker = Some(crate::capture::audio::AudioWorker::start());
            last_audio_attempt = Instant::now();
        } else if !audio_active {
            if let Some(worker) = audio_worker.take() {
                worker.stop();
            }
            state.ui.control_center.audio_bands = None;
        }
        if audio_active {
            if let Some(worker) = audio_worker.as_ref() {
                match worker.status() {
                    crate::capture::audio::AudioWorkerStatus::Running => {
                        state.ui.control_center.audio_available = Some(true);
                    }
                    crate::capture::audio::AudioWorkerStatus::Starting => {
                        state.ui.control_center.audio_available = None;
                    }
                    crate::capture::audio::AudioWorkerStatus::Unavailable => {
                        state.ui.control_center.audio_available = Some(false);
                    }
                }
            }
            if audio_worker
                .as_ref()
                .map(|worker| {
                    worker.status() == crate::capture::audio::AudioWorkerStatus::Unavailable
                })
                .unwrap_or(false)
                && last_audio_attempt.elapsed() >= std::time::Duration::from_secs(3)
            {
                if let Some(worker) = audio_worker.take() {
                    worker.stop();
                }
                state.ui.control_center.audio_available = None;
                last_audio_attempt = Instant::now();
            }
            if let Some(snapshot) = audio_worker.as_ref().and_then(|worker| worker.latest()) {
                state.ui.control_center.audio_bands = Some(snapshot.bands);
            }
        } else {
            state.ui.control_center.audio_bands = None;
            state.ui.control_center.audio_available = None;
        }

        if !screenshot_done && started.elapsed().as_millis() as u64 >= screenshot_delay_ms {
            if let Some(path) = screenshot_path.as_deref().and_then(|p| p.to_str()) {
                if state.ui.route != crate::app::Route::Desktop {
                    let _ = save_bgra_png(overlay_renderer.pixels(), 760, 560, path);
                } else {
                    let _ = save_bgra_png(
                        renderer.pixels(),
                        layout.desktop.width,
                        layout.desktop.height,
                        path,
                    );
                }
            }
            screenshot_done = true;
        }
        if last_dock_refresh.elapsed() >= std::time::Duration::from_secs(5) {
            refresh_dock_items(&mut state);
            last_dock_refresh = Instant::now();
        }
        if state.ui.route == crate::app::Route::ControlCenter
            && last_media_refresh.elapsed() >= std::time::Duration::from_secs(3)
        {
            submit(
                &core,
                &mut state,
                crate::messages::CommandPayload::RefreshControlCenter,
            );
            last_media_refresh = Instant::now();
        }
        _tray.set_paused(state.ui.paused || state.ui.auto_paused);
        host.set_animating(
            !state.ui.paused
                && !state.ui.auto_paused
                && (state.is_animating()
                    || (state.ui.route == crate::app::Route::ControlCenter
                        && state.ui.control_center.audio_available == Some(true)
                        && state
                            .ui
                            .control_center
                            .media
                            .as_ref()
                            .map(|media| media.playing)
                            .unwrap_or(false))),
        );

        if let Some(t) = last_moved_save {
            if t.elapsed() >= std::time::Duration::from_millis(500) {
                let _ = store.save_native_layout(&state.layout);
                last_moved_save = None;
            }
        }
        cpu_metrics.ui_cpu_ms_total += callback_started.elapsed().as_secs_f64() * 1000.0;
        true
    })?;

    if let Some(path) = metrics_path {
        let capture = backdrop.stats();
        let render = renderer.stats();
        let json = serde_json::json!({
            "window_count": 1,
            "first_frame_ms": first_frame_ms.saturating_sub(start_ms),
            "render_frames": render.frames,
            "render_cpu_ms_last": render.last_cpu_ms,
            "render_cpu_ms_total": cpu_metrics.render_cpu_ms_total(),
            "desktop_render_cpu_ms_total": cpu_metrics.desktop_render_cpu_ms_total,
            "overlay_render_cpu_ms_total": cpu_metrics.overlay_render_cpu_ms_total,
            "dock_render_cpu_ms_total": cpu_metrics.dock_render_cpu_ms_total,
            "ui_cpu_ms_total": cpu_metrics.ui_cpu_ms_total,
            "capture_frames": capture.frame_arrivals,
            "capture_presents": capture.presents,
            "capture_unchanged_skipped": capture.unchanged_skipped,
            "capture_throttled_polls": capture.throttled_polls,
            "max_capture_fps": capture.max_fps,
            "capture_max_fps_limit": capture.max_fps_limit,
            "capture_worker_state": capture.worker_state,
            "capture_fallback_reason": capture.fallback_reason,
            "capture_rebuild_count": capture.rebuild_count,
            "capture_worker_thread_id": capture.worker_thread_id,
            "capture_fallback": capture.fallback_used,
            "taskbar_mutated": false,
            "sysmon_cpu": state.sysmon.cpu,
            "sysmon_mem_used": state.sysmon.mem_used,
            "sysmon_mem_total": state.sysmon.mem_total,
            "sysmon_net_down": state.sysmon.net_down,
            "sysmon_net_up": state.sysmon.net_up,
            "sysmon_cores": state.sysmon.cores.len(),
            "route": format!("{:?}", state.ui.route),
            "search_query": state.ui.search_query,
            "search_results": state.ui.search_results.len(),
            "text_buffer": state.ui.text_buffer,
        });
        let _ = std::fs::write(path, serde_json::to_vec_pretty(&json).unwrap_or_default());
    }
    Ok(())
}

fn resize_target_renderer(
    target: crate::messages::WindowTarget,
    width: u32,
    height: u32,
    desktop_scale: f32,
    overlay_scale: f32,
    dock_scale: f32,
    renderer: &mut Renderer,
    overlay_renderer: &mut Renderer,
    dock_renderer: &mut Renderer,
) -> Result<(), String> {
    match target {
        crate::messages::WindowTarget::Desktop => renderer.resize(width, height, desktop_scale),
        crate::messages::WindowTarget::Overlay => {
            overlay_renderer.resize(width, height, overlay_scale)
        }
        crate::messages::WindowTarget::Dock => dock_renderer.resize(width, height, dock_scale),
    }
}

#[allow(clippy::too_many_arguments)]
fn process_event(
    state: &mut AppState,
    core: &CoreService,
    store: &Store,
    host: &mut WindowHost,
    event: Event,
    now_ms: u64,
    renderer: &mut Renderer,
    overlay_renderer: &mut Renderer,
    dock_renderer: &mut Renderer,
    backdrop: &mut BackdropCapture,
    cpu_metrics: &mut CompositionCpuMetrics,
    placement: WindowPlacement,
    desktop_scale: f32,
    overlay_scale: f32,
    dock_scale: f32,
    first_frame: &mut bool,
    first_frame_ms: &mut u64,
) {
    let event_for_reduce = event.clone();
    let mut placement = placement;
    if let Event::Window(WindowEvent::Moved {
        target: crate::messages::WindowTarget::Desktop,
        placement: moved,
    }) = &event_for_reduce
    {
        placement = *moved;
        backdrop.set_region(ScreenRect {
            x: placement.x,
            y: placement.y,
            width: placement.width,
            height: placement.height,
        });
    }
    let rr = state.reduce(event, now_ms);
    for effect in rr.effects {
        match effect {
            Effect::Submit(cmd) => {
                let _ = core.submit(cmd);
            }
            Effect::PersistSettings(s) => {
                let _ = store.save_settings(&s);
            }
            Effect::PersistNativeSettings(s) => {
                let _ = store.save_native_settings(&s);
            }
            Effect::PersistNativeLayout(l) => {
                let _ = store.save_native_layout(&l);
            }
            Effect::PersistTheme(theme) => {
                let _ = store.update_config_json(
                    "theme",
                    serde_json::Value::String(theme.as_config().into()),
                );
            }
            Effect::PickWallpaper => {
                if let Some(path) = crate::shell::wallpaper_picker::pick_image() {
                    let _ = core.submit(crate::messages::Command {
                        request_id: state.allocate_request_id(),
                        payload: crate::messages::CommandPayload::SetCustomWallpaper {
                            path: path.to_string_lossy().to_string(),
                        },
                    });
                }
            }
            Effect::ReloadWallpaper => {
                backdrop.set_wallpaper(&state.native.wallpaper);
            }
            Effect::SaveNote(t) => {
                let _ = store.save_note(&t);
            }
            Effect::SaveTodos(t) => {
                let _ = store.save_todos(&t);
            }
            Effect::WriteTextFile { path, text } => {
                if let Err(error) = write_text_atomic(&path, &text) {
                    eprintln!("write text file failed ({}): {}", path.display(), error);
                }
            }
            Effect::OpenPath(p) => open_path(&p, false),
            Effect::RevealPath(p) => open_path(&p, true),
            Effect::LaunchApp(spec) => launch_app(&spec),
            Effect::SetVolume(value) => crate::shell::system_controls::set_volume(value),
            Effect::SetBrightness(value) => crate::shell::system_controls::set_brightness(value),
            Effect::SetPowerMode(mode) => crate::shell::system_controls::set_power_mode(mode),
            Effect::MediaCommand(command) => crate::shell::system_controls::media_command(command),
            Effect::FocusOverlay => {
                let _ = host.focus_overlay();
            }
            Effect::CloseOverlay => {
                let _ = host.close_overlay();
            }
            Effect::LaunchLegacy => launch_legacy(),
            Effect::Quit => {
                let _ = host.request_close();
            }
        }
    }

    if let Event::Window(WindowEvent::Resized {
        target,
        width,
        height,
    }) = &event_for_reduce
    {
        if *width > 0 && *height > 0 {
            let _ = resize_target_renderer(
                *target,
                *width,
                *height,
                desktop_scale,
                overlay_scale,
                dock_scale,
                renderer,
                overlay_renderer,
                dock_renderer,
            );
            if *target == crate::messages::WindowTarget::Desktop {
                backdrop.set_region(ScreenRect {
                    x: placement.x,
                    y: placement.y,
                    width: *width,
                    height: *height,
                });
            }
        }
    }

    let paused = state.ui.paused || state.ui.auto_paused;
    let captured = if paused { None } else { backdrop.poll(now_ms) };
    if !paused && (rr.redraw || captured.is_some() || *first_frame) {
        let input = RenderInput {
            state,
            target: crate::messages::WindowTarget::Desktop,
            backdrop: captured.as_ref(),
            pointer: None,
            now_ms,
        };
        if let Ok(out) = renderer.render(input) {
            let mut presented_ok = false;
            if out.damage.width > 0 && out.damage.height > 0 {
                cpu_metrics.desktop_render_cpu_ms_total += renderer.stats().last_cpu_ms as f64;
                presented_ok = host
                    .present(
                        crate::messages::WindowTarget::Desktop,
                        PresentedFrame {
                            pixels: renderer.pixels(),
                            width: placement.width,
                            height: placement.height,
                            damage: out.damage,
                            x: placement.x,
                            y: placement.y,
                            alpha: *state.settings.alpha.get("shelf").unwrap_or(&254) as u8,
                        },
                    )
                    .is_ok();
            }
            if *first_frame && presented_ok {
                *first_frame = false;
                *first_frame_ms = crate::fs_core::now_ms();
            }
        }
    }

    if state.ui.route != crate::app::Route::Desktop {
        let input = RenderInput {
            state,
            target: crate::messages::WindowTarget::Overlay,
            backdrop: None,
            pointer: None,
            now_ms,
        };
        if let Ok(out) = overlay_renderer.render(input) {
            if out.damage.width > 0 && out.damage.height > 0 {
                cpu_metrics.overlay_render_cpu_ms_total +=
                    overlay_renderer.stats().last_cpu_ms as f64;
                if let Err(e) = host.present(
                    crate::messages::WindowTarget::Overlay,
                    PresentedFrame {
                        pixels: overlay_renderer.pixels(),
                        width: overlay_renderer.width(),
                        height: overlay_renderer.height(),
                        damage: out.damage,
                        x: 320,
                        y: 180,
                        alpha: 255,
                    },
                ) {
                    eprintln!("overlay present failed: {}", e);
                }
            }
        }
    }
    if !paused && state.native.dock.visible {
        let input = RenderInput {
            state,
            target: crate::messages::WindowTarget::Dock,
            backdrop: None,
            pointer: None,
            now_ms,
        };
        if let Ok(out) = dock_renderer.render(input) {
            if out.damage.width > 0 && out.damage.height > 0 {
                cpu_metrics.dock_render_cpu_ms_total += dock_renderer.stats().last_cpu_ms as f64;
                let _ = host.present(
                    crate::messages::WindowTarget::Dock,
                    PresentedFrame {
                        pixels: dock_renderer.pixels(),
                        width: dock_renderer.width(),
                        height: dock_renderer.height(),
                        damage: out.damage,
                        x: state.layout.dock.x,
                        y: state.layout.dock.y,
                        alpha: 238,
                    },
                );
            }
        }
    }

    let capture = backdrop.stats();
    state.metrics.render_frames =
        renderer.stats().frames + overlay_renderer.stats().frames + dock_renderer.stats().frames;
    state.metrics.render_cpu_ms_total = cpu_metrics.render_cpu_ms_total() as f32;
    state.metrics.capture_frames = capture.frame_arrivals;
    state.metrics.capture_presents = capture.presents;
    state.metrics.capture_unchanged_skipped = capture.unchanged_skipped;
    state.metrics.max_capture_fps = capture.max_fps;
}

fn refresh_dock_items(state: &mut AppState) {
    let apps = crate::shell::app_catalog::cached();
    let windows = crate::shell::app_catalog::app_windows();
    let selected = if state.native.dock.pinned.is_empty() {
        apps.iter().take(8).collect::<Vec<_>>()
    } else {
        state
            .native
            .dock
            .pinned
            .iter()
            .filter_map(|key| apps.iter().find(|app| &app.spec == key || &app.name == key))
            .take(10)
            .collect::<Vec<_>>()
    };
    state.dock_items = selected
        .into_iter()
        .map(|app| {
            let needle = app.name.to_lowercase();
            let running = windows.iter().any(|window| {
                let title = window.title.to_lowercase();
                title.contains(&needle)
                    || title
                        .split(|ch: char| !ch.is_alphanumeric())
                        .any(|part| part == needle)
            });
            crate::app::DockItem {
                name: app.name.clone(),
                launch: app.spec.clone(),
                running,
            }
        })
        .collect();
}

fn write_text_atomic(path: &Path, text: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "target path has no valid file name".to_string())?;
    let temporary = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let result = (|| -> Result<(), String> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        file.write_all(text.as_bytes())
            .map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        drop(file);
        std::fs::rename(&temporary, path).map_err(|error| error.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str())
}

fn submit(core: &CoreService, state: &mut AppState, payload: crate::messages::CommandPayload) {
    let id = state.allocate_request_id();
    let _ = core.submit(crate::messages::Command {
        request_id: id,
        payload,
    });
}

fn open_path(path: &str, select: bool) {
    if path.starts_with("http://") || path.starts_with("https://") {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
        return;
    }
    if !std::path::Path::new(path).exists() {
        return;
    }
    if select {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .spawn();
    } else {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
}

fn launch_app(spec: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(spec).spawn();
}

fn launch_legacy() {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("nestdesk-app.exe")));
    if let Some(exe) = exe {
        let _ = std::process::Command::new(exe).spawn();
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetSystemMetrics(index: i32) -> i32;
}

fn primary_screen_size() -> (u32, u32) {
    unsafe {
        (
            GetSystemMetrics(0).max(320) as u32,
            GetSystemMetrics(1).max(240) as u32,
        )
    }
}

fn save_bgra_png(bgra: &[u8], width: u32, height: u32, path: &str) -> Result<(), String> {
    let mut rgba = bgra.to_vec();
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let pm = tiny_skia::Pixmap::from_vec(
        rgba,
        tiny_skia::IntSize::from_wh(width, height).ok_or("bad size")?,
    )
    .ok_or("Pixmap::from_vec")?;
    pm.save_png(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_capture_runs_only_for_visible_playing_control_center() {
        use crate::app::Route;

        assert!(should_capture_audio(
            Route::ControlCenter,
            false,
            false,
            true
        ));
        assert!(!should_capture_audio(Route::Desktop, false, false, true));
        assert!(!should_capture_audio(
            Route::ControlCenter,
            true,
            false,
            true
        ));
        assert!(!should_capture_audio(
            Route::ControlCenter,
            false,
            true,
            true
        ));
        assert!(!should_capture_audio(
            Route::ControlCenter,
            false,
            false,
            false
        ));
    }

    #[test]
    fn resized_events_route_to_the_matching_renderer() {
        let mut desktop = Renderer::new(100, 100, 1.0).unwrap();
        let mut overlay = Renderer::new(760, 560, 1.0).unwrap();
        let mut dock = Renderer::new(720, 72, 1.0).unwrap();

        resize_target_renderer(
            crate::messages::WindowTarget::Overlay,
            800,
            600,
            1.0,
            1.0,
            1.0,
            &mut desktop,
            &mut overlay,
            &mut dock,
        )
        .unwrap();
        assert_eq!((desktop.width(), desktop.height()), (100, 100));
        assert_eq!((overlay.width(), overlay.height()), (800, 600));
        assert_eq!((dock.width(), dock.height()), (720, 72));

        resize_target_renderer(
            crate::messages::WindowTarget::Dock,
            900,
            90,
            1.0,
            1.0,
            1.0,
            &mut desktop,
            &mut overlay,
            &mut dock,
        )
        .unwrap();
        assert_eq!((desktop.width(), desktop.height()), (100, 100));
        assert_eq!((overlay.width(), overlay.height()), (800, 600));
        assert_eq!((dock.width(), dock.height()), (900, 90));
    }

    #[test]
    fn write_text_atomic_creates_parents_and_replaces_existing_file() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "nestdesk-composition-test-{}-{nonce}",
            std::process::id()
        ));
        let path = root.join("nested").join("report.md");
        write_text_atomic(&path, "first").expect("first atomic write");
        write_text_atomic(&path, "second").expect("replacement atomic write");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        let leftovers: Vec<_> = std::fs::read_dir(root.join("nested"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(leftovers, vec![std::ffi::OsString::from("report.md")]);
        let _ = std::fs::remove_dir_all(root);
    }
}
