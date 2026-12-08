// capture/backdrop.rs — 真背景采集接口与 wallpaper/gradient 降级路径。
// S2.3: WGC 全部 D3D/Map/readback 在独立 worker；UI 只投递 poll 并取最新帧。
use crate::app::WallpaperSettings;
use crate::messages::ScreenRect;
use std::path::Path;
use std::sync::Arc;
use tiny_skia::{Color, GradientStop, LinearGradient, Pixmap, SpreadMode, Transform};
use windows::Win32::Foundation::HWND;

#[path = "wgc.rs"]
mod wgc;

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(
        action: u32,
        param: u32,
        value: *mut std::ffi::c_void,
        flags: u32,
    ) -> i32;
}

#[repr(C)]
struct ThreadEntry32 {
    size: u32,
    usage: u32,
    thread_id: u32,
    owner_pid: u32,
    base_priority: i32,
    delta_priority: i32,
    flags: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut std::ffi::c_void;
    fn Thread32First(snapshot: *mut std::ffi::c_void, entry: *mut ThreadEntry32) -> i32;
    fn Thread32Next(snapshot: *mut std::ffi::c_void, entry: *mut ThreadEntry32) -> i32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
}

fn process_thread_count() -> u32 {
    const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot.is_null() || snapshot == usize::MAX as *mut std::ffi::c_void {
            return 0;
        }
        let pid = GetCurrentProcessId();
        let mut entry = ThreadEntry32 {
            size: std::mem::size_of::<ThreadEntry32>() as u32,
            usage: 0,
            thread_id: 0,
            owner_pid: 0,
            base_priority: 0,
            delta_priority: 0,
            flags: 0,
        };
        let mut count = 0u32;
        if Thread32First(snapshot, &mut entry) != 0 {
            loop {
                if entry.owner_pid == pid {
                    count += 1;
                }
                entry.size = std::mem::size_of::<ThreadEntry32>() as u32;
                if Thread32Next(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        count
    }
}

#[derive(Clone, Debug)]
pub struct BackdropFrame {
    pub screen_rect: ScreenRect,
    pub pixels: Arc<Pixmap>,
    pub generation: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CaptureStats {
    pub frame_arrivals: u64,
    pub polls: u64,
    pub presents: u64,
    pub unchanged_skipped: u64,
    pub throttled_polls: u64,
    pub max_fps: f32,
    pub max_fps_limit: f32,
    pub fallback_used: bool,
    pub worker_state: String,
    pub fallback_reason: Option<String>,
    pub rebuild_count: u8,
    pub worker_thread_id: u32,
}

trait CaptureWorker: Send {
    fn request_poll(&self, now_ms: u64);
    fn snapshot(&self) -> wgc::WorkerSnapshot;
    fn invalidate(&self);
    fn set_region(&self, region: ScreenRect, wallpaper: Arc<Pixmap>);
}

impl CaptureWorker for wgc::WgcWorker {
    fn request_poll(&self, now_ms: u64) {
        self.request_poll(now_ms);
    }

    fn snapshot(&self) -> wgc::WorkerSnapshot {
        self.snapshot()
    }

    fn invalidate(&self) {
        self.invalidate();
    }

    fn set_region(&self, region: ScreenRect, wallpaper: Arc<Pixmap>) {
        self.set_region(region, wallpaper);
    }
}

pub struct BackdropCapture {
    region: ScreenRect,
    max_fps: u32,
    generation: u64,
    last_present_ms: Option<u64>,
    stats: CaptureStats,
    fallback: Option<Arc<Pixmap>>,
    wallpaper: Option<Arc<Pixmap>>,
    wallpaper_settings: WallpaperSettings,
    worker: Option<Box<dyn CaptureWorker>>,
    live_seen: bool,
    fallback_pending: bool,
    last_sequence: u64,
    last_worker_state: wgc::WorkerState,
    local_throttled_polls: u64,
    last_budget_check_ms: u64,
    budget_fallback_done: bool,
    _notify_hwnd: HWND,
}

impl BackdropCapture {
    pub fn new(
        notify_hwnd: HWND,
        region: ScreenRect,
        max_fps: u32,
        wallpaper_settings: &WallpaperSettings,
    ) -> Result<Self, String> {
        let max_fps = max_fps.clamp(1, 5);
        let enable = std::env::var("NESTDESK_ENABLE_WGC").ok();
        let disable = std::env::var("NESTDESK_DISABLE_WGC").ok();
        let enabled = wgc_enabled(enable.as_deref(), disable.as_deref());
        let disabled = !enabled;
        let fallback_reason = disabled.then(|| {
            if enable.is_none() {
                "WGC opt-in via NESTDESK_ENABLE_WGC=1; wallpaper frost default".to_string()
            } else {
                "NESTDESK_DISABLE_WGC=1".to_string()
            }
        });
        let mut this = Self {
            region,
            max_fps,
            generation: 0,
            last_present_ms: None,
            stats: CaptureStats {
                max_fps_limit: max_fps as f32,
                fallback_used: true,
                worker_state: if disabled { "disabled" } else { "starting" }.into(),
                fallback_reason: fallback_reason.clone(),
                ..Default::default()
            },
            fallback: None,
            wallpaper: None,
            wallpaper_settings: wallpaper_settings.clone(),
            worker: None,
            live_seen: false,
            fallback_pending: true,
            last_sequence: 0,
            last_worker_state: if disabled {
                wgc::WorkerState::Disabled
            } else {
                wgc::WorkerState::Starting
            },
            local_throttled_polls: 0,
            last_budget_check_ms: 0,
            budget_fallback_done: false,
            _notify_hwnd: notify_hwnd,
        };
        this.rebuild_fallback();
        if !disabled {
            let wallpaper = this
                .fallback
                .clone()
                .ok_or_else(|| "failed to allocate wallpaper fallback".to_string())?;
            match wgc::WgcWorker::spawn(region, max_fps, wallpaper) {
                Ok(worker) => this.worker = Some(Box::new(worker)),
                Err(error) => {
                    this.stats.worker_state = "fallback".into();
                    this.stats.fallback_reason = Some(error);
                }
            }
        }
        Ok(this)
    }

    pub fn set_region(&mut self, region: ScreenRect) -> bool {
        if region == self.region {
            return false;
        }
        self.region = region;
        self.rebuild_fallback();
        if let (Some(worker), Some(wallpaper)) = (&self.worker, &self.fallback) {
            worker.set_region(region, wallpaper.clone());
        }
        if !self.live_seen || self.stats.worker_state != "running" {
            self.fallback_pending = true;
        }
        true
    }

    pub fn set_wallpaper(&mut self, settings: &WallpaperSettings) {
        self.wallpaper_settings = settings.clamped();
        self.wallpaper = None;
        self.fallback = None;
        self.rebuild_fallback();
        if let (Some(worker), Some(wallpaper)) = (&self.worker, &self.fallback) {
            worker.set_region(self.region, wallpaper.clone());
        }
        self.fallback_pending = true;
        self.generation = self.generation.saturating_add(1);
        self.stats.rebuild_count = self.stats.rebuild_count.saturating_add(1);
    }

    pub fn invalidate(&mut self) {
        if let Some(worker) = &self.worker {
            worker.invalidate();
        }
        if !self.live_seen || self.stats.worker_state != "running" {
            self.fallback_pending = true;
        }
    }

    /// Non-blocking UI poll. The worker performs EnumWindows, D3D copy, Map and
    /// pixel readback; this method only tries to enqueue work and clones an Arc.
    pub fn poll(&mut self, now_ms: u64) -> Option<BackdropFrame> {
        self.stats.polls += 1;
        if self.worker.is_some()
            && !self.budget_fallback_done
            && now_ms.saturating_sub(self.last_budget_check_ms) >= 2_000
        {
            self.last_budget_check_ms = now_ms;
            let threads = process_thread_count();
            if threads > 12 {
                self.worker.take();
                self.live_seen = false;
                self.fallback_pending = true;
                self.budget_fallback_done = true;
                self.stats.worker_state = "fallback".into();
                self.stats.fallback_reason = Some(format!(
                    "WGC thread budget exceeded ({threads} > 12); using wallpaper frost"
                ));
                self.stats.fallback_used = true;
            }
        }
        if let Some(worker) = &self.worker {
            worker.request_poll(now_ms);
        }
        let snapshot = match self.worker.as_ref() {
            Some(worker) => worker.snapshot(),
            None => wgc::WorkerSnapshot {
                state: if self.stats.worker_state == "disabled" {
                    wgc::WorkerState::Disabled
                } else {
                    wgc::WorkerState::Fallback
                },
                fallback_reason: self.stats.fallback_reason.clone(),
                ..Default::default()
            },
        };

        if snapshot.state != self.last_worker_state {
            if snapshot.state != wgc::WorkerState::Running {
                self.fallback_pending = true;
            }
            self.last_worker_state = snapshot.state;
        }

        if let Some(latest) = snapshot.latest.as_ref() {
            if latest.sequence != self.last_sequence {
                if !self.can_present(now_ms) {
                    self.local_throttled_polls += 1;
                    self.absorb_stats(&snapshot);
                    return None;
                }
                self.last_sequence = latest.sequence;
                self.live_seen = true;
                self.fallback_pending = false;
                return Some(self.make_frame(now_ms, latest.pixels.clone(), false, &snapshot));
            }
        }

        if self.fallback_pending && (!self.live_seen || snapshot.state != wgc::WorkerState::Running)
        {
            if !self.can_present(now_ms) {
                self.local_throttled_polls += 1;
                self.absorb_stats(&snapshot);
                return None;
            }
            let pixels = self.fallback.clone()?;
            self.fallback_pending = false;
            return Some(self.make_frame(now_ms, pixels, true, &snapshot));
        }

        self.absorb_stats(&snapshot);
        None
    }

    pub fn stats(&self) -> CaptureStats {
        self.stats.clone()
    }

    pub fn shutdown(&mut self) {
        self.worker.take();
        self.stats.worker_state = "stopped".into();
        self.stats.fallback_reason = Some("worker stopped".into());
        self.stats.fallback_used = true;
        self.fallback_pending = false;
    }

    fn can_present(&self, now_ms: u64) -> bool {
        let minimum_interval_ms = (1000 / self.max_fps).max(200) as u64;
        self.last_present_ms
            .map(|last| now_ms.saturating_sub(last) >= minimum_interval_ms)
            .unwrap_or(true)
    }

    fn make_frame(
        &mut self,
        now_ms: u64,
        pixels: Arc<Pixmap>,
        fallback: bool,
        snapshot: &wgc::WorkerSnapshot,
    ) -> BackdropFrame {
        self.generation += 1;
        self.last_present_ms = Some(now_ms);
        self.stats.presents += 1;
        self.absorb_stats(snapshot);
        self.stats.fallback_used = fallback;
        BackdropFrame {
            screen_rect: self.region,
            pixels,
            generation: self.generation,
        }
    }

    fn absorb_stats(&mut self, snapshot: &wgc::WorkerSnapshot) {
        self.stats.frame_arrivals = snapshot.frame_arrivals;
        self.stats.unchanged_skipped = snapshot.unchanged_skipped;
        self.stats.throttled_polls = self.local_throttled_polls + snapshot.throttled_polls;
        self.stats.max_fps = snapshot.max_fps;
        self.stats.max_fps_limit = self.max_fps as f32;
        self.stats.worker_state = snapshot.state.as_str().into();
        self.stats.fallback_reason = snapshot.fallback_reason.clone().or_else(|| {
            self.worker
                .is_none()
                .then(|| "NESTDESK_DISABLE_WGC=1".into())
        });
        self.stats.rebuild_count = snapshot.rebuild_count;
        self.stats.worker_thread_id = snapshot.thread_id;
        self.stats.fallback_used = !self.live_seen || snapshot.state != wgc::WorkerState::Running;
    }

    fn rebuild_fallback(&mut self) {
        if self.wallpaper.is_none() {
            self.wallpaper = load_wallpaper(&self.wallpaper_settings).map(Arc::new);
        }
        let width = self.region.width.clamp(16, 1280);
        let height = self.region.height.clamp(16, 720);
        let mut pixels = Pixmap::new(width, height)
            .unwrap_or_else(|| Pixmap::new(16, 16).expect("16x16 Pixmap allocation"));
        if let Some(wallpaper) = self.wallpaper.as_ref() {
            let scale_x = width as f32 / wallpaper.width() as f32;
            let scale_y = height as f32 / wallpaper.height() as f32;
            let scale = scale_x.max(scale_y);
            let scaled_width = wallpaper.width() as f32 * scale;
            let scaled_height = wallpaper.height() as f32 * scale;
            let offset_x = (width as f32 - scaled_width) * 0.5;
            let offset_y = (height as f32 - scaled_height) * 0.5;
            let transform = Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
            pixels.draw_pixmap(
                0,
                0,
                wallpaper.as_ref().as_ref(),
                &tiny_skia::PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                },
                transform,
                None,
            );
        } else {
            let shader = LinearGradient::new(
                tiny_skia::Point::from_xy(0.0, 0.0),
                tiny_skia::Point::from_xy(width as f32, height as f32),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(24, 42, 70, 255)),
                    GradientStop::new(0.55, Color::from_rgba8(12, 22, 42, 255)),
                    GradientStop::new(1.0, Color::from_rgba8(6, 10, 22, 255)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap();
            let mut paint = tiny_skia::Paint::default();
            paint.shader = shader;
            pixels.fill_rect(
                tiny_skia::Rect::from_xywh(0.0, 0.0, width as f32, height as f32).unwrap(),
                &paint,
                Transform::identity(),
                None,
            );
        }
        self.fallback = Some(Arc::new(pixels));
    }

    #[cfg(test)]
    fn test_capture(worker: Option<Box<dyn CaptureWorker>>) -> Self {
        let has_worker = worker.is_some();
        let mut fallback = Pixmap::new(64, 64).unwrap();
        fallback.fill(Color::from_rgba8(9, 18, 36, 255));
        let fallback = Arc::new(fallback);
        Self {
            region: ScreenRect {
                x: 0,
                y: 0,
                width: 64,
                height: 64,
            },
            max_fps: 5,
            generation: 0,
            last_present_ms: None,
            stats: CaptureStats {
                max_fps_limit: 5.0,
                fallback_used: true,
                worker_state: if has_worker { "starting" } else { "disabled" }.into(),
                fallback_reason: (!has_worker).then(|| "NESTDESK_DISABLE_WGC=1".into()),
                ..Default::default()
            },
            fallback: Some(fallback),
            wallpaper: None,
            wallpaper_settings: WallpaperSettings::default(),
            worker,
            live_seen: false,
            fallback_pending: true,
            last_sequence: 0,
            last_worker_state: if has_worker {
                wgc::WorkerState::Starting
            } else {
                wgc::WorkerState::Disabled
            },
            local_throttled_polls: 0,
            last_budget_check_ms: 0,
            budget_fallback_done: false,
            _notify_hwnd: HWND::default(),
        }
    }
}

fn wgc_enabled(enable: Option<&str>, disable: Option<&str>) -> bool {
    enable.is_some() && disable != Some("1")
}

/// Resolve the configured wallpaper source. Missing/corrupt custom files fall
/// back to the original gradient so the desktop never disappears.
fn load_wallpaper(settings: &WallpaperSettings) -> Option<Pixmap> {
    match settings.preset.as_str() {
        "system" => system_wallpaper_path().and_then(|path| load_wallpaper_file(&path)),
        "custom" => settings
            .custom_path
            .as_deref()
            .and_then(|path| load_wallpaper_file(Path::new(path))),
        name => crate::capture::wallpaper::render_preset(name),
    }
}

fn system_wallpaper_path() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    unsafe {
        let mut path = vec![0u16; 32_768];
        const SPI_GETDESKWALLPAPER: u32 = 0x0073;
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            path.as_mut_ptr() as *mut std::ffi::c_void,
            0,
        ) == 0
        {
            return None;
        }
        let length = path
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(path.len());
        Some(std::path::PathBuf::from(std::ffi::OsString::from_wide(
            &path[..length],
        )))
    }
}

/// Decode an arbitrary wallpaper image through WIC. Failure returns None and
/// the caller keeps its gradient fallback.
fn load_wallpaper_file(path: &std::path::Path) -> Option<Pixmap> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapScaler, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    unsafe {
        // Match the shell's STA apartment so WIC does not create a persistent
        // MTA decode worker pool in the UI process.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut source_width, mut source_height) = (0u32, 0u32);
        frame.GetSize(&mut source_width, &mut source_height).ok()?;
        let scale = (1280.0 / source_width.max(1) as f32)
            .min(720.0 / source_height.max(1) as f32)
            .min(1.0);
        let scaled = if scale < 1.0 {
            let scaler: IWICBitmapScaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(
                    &frame,
                    (source_width as f32 * scale).round().max(1.0) as u32,
                    (source_height as f32 * scale).round().max(1.0) as u32,
                    WICBitmapInterpolationModeFant,
                )
                .ok()?;
            Some(scaler)
        } else {
            None
        };
        let source: IWICBitmapSource = match scaled {
            Some(scaler) => scaler.cast().ok()?,
            None => frame.cast().ok()?,
        };
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        converter.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return None;
        }
        let stride = width.checked_mul(4)?;
        let mut bytes = vec![0u8; stride as usize * height as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut bytes)
            .ok()?;
        // WIC PBGRA → tiny-skia premultiplied RGBA
        for pixel in bytes.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Pixmap::from_vec(bytes, tiny_skia::IntSize::from_wh(width, height)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    struct MockWorker {
        snapshot: Arc<Mutex<wgc::WorkerSnapshot>>,
        polls: AtomicU64,
        regions: Mutex<Vec<ScreenRect>>,
    }

    impl MockWorker {
        fn new(snapshot: wgc::WorkerSnapshot) -> Self {
            Self {
                snapshot: Arc::new(Mutex::new(snapshot)),
                polls: AtomicU64::new(0),
                regions: Mutex::new(Vec::new()),
            }
        }
    }

    impl CaptureWorker for MockWorker {
        fn request_poll(&self, _now_ms: u64) {
            self.polls.fetch_add(1, Ordering::Relaxed);
        }

        fn snapshot(&self) -> wgc::WorkerSnapshot {
            self.snapshot.lock().unwrap().clone()
        }

        fn invalidate(&self) {}

        fn set_region(&self, region: ScreenRect, _wallpaper: Arc<Pixmap>) {
            self.regions.lock().unwrap().push(region);
        }
    }

    fn running_snapshot() -> wgc::WorkerSnapshot {
        wgc::WorkerSnapshot {
            state: wgc::WorkerState::Running,
            fallback_reason: None,
            ..Default::default()
        }
    }

    fn live_snapshot(sequence: u64, pixels: Vec<u8>) -> wgc::WorkerSnapshot {
        let mut snapshot = running_snapshot();
        snapshot.latest = Some(wgc::LatestFrame {
            sequence,
            pixels: Arc::new(
                Pixmap::from_vec(pixels, tiny_skia::IntSize::from_wh(2, 2).unwrap()).unwrap(),
            ),
        });
        snapshot
    }

    #[test]
    fn process_thread_count_is_available_for_budget_fallback() {
        assert!(process_thread_count() > 0);
    }

    #[test]
    fn wgc_is_opt_in_and_explicit_disable_wins() {
        assert!(!wgc_enabled(None, None));
        assert!(wgc_enabled(Some("1"), None));
        assert!(wgc_enabled(Some("1"), Some("0")));
        assert!(!wgc_enabled(Some("1"), Some("1")));
        assert!(!wgc_enabled(None, Some("1")));
    }

    #[test]
    fn disabled_capture_emits_one_fallback_then_stays_idle() {
        let mut capture = BackdropCapture::test_capture(None);
        let first = capture.poll(0).expect("initial wallpaper fallback");
        assert_eq!(first.generation, 1);
        assert!(capture.poll(5_000).is_none());
        let stats = capture.stats();
        assert_eq!(stats.presents, 1);
        assert!(stats.fallback_used);
        assert_eq!(stats.worker_state, "disabled");
        assert!(stats
            .fallback_reason
            .as_deref()
            .unwrap_or_default()
            .contains("NESTDESK_DISABLE_WGC=1"));
    }

    #[test]
    fn live_frame_replaces_fallback_and_fps_gate_does_not_lose_next_frame() {
        let worker = MockWorker::new(live_snapshot(1, [10, 20, 30, 255].repeat(4)));
        let shared = worker.snapshot.clone();
        let mut capture = BackdropCapture::test_capture(Some(Box::new(worker)));

        let first = capture
            .poll(0)
            .expect("live frame should be preferred over fallback");
        assert_eq!(first.generation, 1);
        assert!(!capture.stats().fallback_used);

        *shared.lock().unwrap() = live_snapshot(2, [40, 50, 60, 255].repeat(4));
        assert!(
            capture.poll(100).is_none(),
            "199ms floor must reject early frame"
        );
        assert!(capture.poll(199).is_none());
        let second = capture
            .poll(200)
            .expect("frame must remain pending until 200ms");
        assert_eq!(second.generation, 2);
        assert!(
            capture.poll(400).is_none(),
            "same worker sequence must not be re-presented"
        );
        assert_eq!(capture.stats().presents, 2);
        assert_eq!(capture.stats().throttled_polls, 2);
    }

    #[test]
    fn region_change_requests_worker_update_and_reemits_fallback_when_unavailable() {
        let worker = MockWorker::new(running_snapshot());
        let shared = worker.snapshot.clone();
        let mut capture = BackdropCapture::test_capture(Some(Box::new(worker)));
        assert!(
            capture.poll(0).is_some(),
            "starting worker gets one fallback frame"
        );

        *shared.lock().unwrap() = wgc::WorkerSnapshot {
            state: wgc::WorkerState::Fallback,
            fallback_reason: Some("device removed".into()),
            rebuild_count: 1,
            ..Default::default()
        };
        let moved = ScreenRect {
            x: 10,
            y: 20,
            width: 32,
            height: 32,
        };
        assert!(capture.set_region(moved));
        let frame = capture
            .poll(200)
            .expect("fallback must cover the new region");
        assert_eq!(frame.screen_rect, moved);
        let stats = capture.stats();
        assert_eq!(stats.worker_state, "fallback");
        assert_eq!(stats.rebuild_count, 1);
        assert_eq!(stats.fallback_reason.as_deref(), Some("device removed"));
    }

    #[test]
    fn texture_handoff_does_not_require_shared_context_protection() {
        assert!(wgc::ThreadingPolicy::default().permits(false));
        assert!(!wgc::ThreadingPolicy {
            callback_uses_d3d_context: true,
        }
        .permits(false));
    }

    #[test]
    fn identical_published_pixels_do_not_advance_sequence() {
        let mut publisher = wgc::FramePublisher::default();
        assert!(publisher.publish(Pixmap::new(2, 2).unwrap()).is_some());
        assert!(publisher.publish(Pixmap::new(2, 2).unwrap()).is_none());
    }

    #[test]
    fn device_removed_rebuild_is_limited_to_one() {
        let mut recovery = wgc::RecoveryPolicy::default();
        assert!(
            recovery.on_device_removed(),
            "first removal may rebuild once"
        );
        assert!(
            !recovery.on_device_removed(),
            "second removal must stay on wallpaper"
        );
        assert_eq!(recovery.rebuild_count(), 1);
    }

    #[test]
    fn shell_and_self_capture_filters_cover_taskbar_and_cloaked_windows() {
        for class in [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ] {
            assert!(wgc::is_excluded_window_class(class));
        }
        assert!(!wgc::is_excluded_window_class("Explorer"));
    }
}
