// capture/wgc.rs — per-window Windows Graphics Capture worker.
// Derived from WinMac (MIT, Copyright (c) 2026 Jayson Christopher Lim).
// Full license: THIRD_PARTY_LICENSES/WinMac-MIT.txt
// Modifications: dedicated worker thread, dirty-only FrameArrived callback,
// non-blocking UI snapshot channel, 5fps gate, static-frame deduplication,
// self/shell/cloaked/transparent window exclusion, one-shot device recovery.
use crate::messages::ScreenRect;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use windows::core::{IInspectable, Interface};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{BOOL, HMODULE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_WINDOWS: usize = 1;
const MAX_REBUILDS: u8 = 1;
const COMMAND_QUEUE_CAPACITY: usize = 8;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetLayeredWindowAttributes(
        hwnd: HWND,
        color_key: *mut u32,
        alpha: *mut u8,
        flags: *mut u32,
    ) -> BOOL;
}

const LWA_ALPHA: u32 = 0x0000_0002;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum WorkerState {
    Starting,
    Running,
    Fallback,
    Rebuilding,
    #[default]
    Disabled,
    Stopped,
}

impl WorkerState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Fallback => "fallback",
            Self::Rebuilding => "rebuilding",
            Self::Disabled => "disabled",
            Self::Stopped => "stopped",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LatestFrame {
    pub sequence: u64,
    pub pixels: Arc<Pixmap>,
}

#[derive(Clone, Debug)]
pub(crate) struct WorkerSnapshot {
    pub state: WorkerState,
    pub fallback_reason: Option<String>,
    pub rebuild_count: u8,
    pub device_removed: bool,
    pub thread_id: u32,
    pub latest: Option<LatestFrame>,
    pub frame_arrivals: u64,
    pub polls: u64,
    pub presents: u64,
    pub unchanged_skipped: u64,
    pub throttled_polls: u64,
    pub max_fps: f32,
}

impl Default for WorkerSnapshot {
    fn default() -> Self {
        Self {
            state: WorkerState::Disabled,
            fallback_reason: Some("NESTDESK_DISABLE_WGC=1".into()),
            rebuild_count: 0,
            device_removed: false,
            thread_id: 0,
            latest: None,
            frame_arrivals: 0,
            polls: 0,
            presents: 0,
            unchanged_skipped: 0,
            throttled_polls: 0,
            max_fps: 0.0,
        }
    }
}

/// Deduplicates composed pixels before a new sequence is published to the UI.
#[derive(Default)]
pub(crate) struct FramePublisher {
    last: Option<Arc<Pixmap>>,
}

impl FramePublisher {
    pub(crate) fn is_empty(&self) -> bool {
        self.last.is_none()
    }

    pub(crate) fn publish(&mut self, pixels: Pixmap) -> Option<Pixmap> {
        if let Some(last) = &self.last {
            if last.data() == pixels.data() {
                return None;
            }
        }
        self.last = Some(Arc::new(pixels.clone()));
        Some(pixels)
    }
}

/// Device-removed recovery is deliberately bounded to one rebuild per run.
#[derive(Default)]
pub(crate) struct RecoveryPolicy {
    rebuild_count: u8,
}

impl RecoveryPolicy {
    pub(crate) fn on_device_removed(&mut self) -> bool {
        if self.rebuild_count >= MAX_REBUILDS {
            return false;
        }
        self.rebuild_count += 1;
        true
    }

    pub(crate) fn rebuild_count(&self) -> u8 {
        self.rebuild_count
    }
}

/// The FrameArrived callback only hands a COM texture to the worker. It never
/// touches the D3D immediate context, so context protection is not required
/// unless that architectural invariant changes.
#[derive(Clone, Copy, Default)]
pub(crate) struct ThreadingPolicy {
    pub callback_uses_d3d_context: bool,
}

impl ThreadingPolicy {
    pub(crate) fn permits(&self, context_protection_available: bool) -> bool {
        !self.callback_uses_d3d_context || context_protection_available
    }
}

#[derive(Debug)]
pub(crate) enum WgcFailure {
    DeviceRemoved(String),
    Unavailable(String),
}

impl WgcFailure {
    fn is_device_removed(&self) -> bool {
        matches!(self, Self::DeviceRemoved(_))
    }
}

impl std::fmt::Display for WgcFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DeviceRemoved(message) | Self::Unavailable(message) => {
                formatter.write_str(message)
            }
        }
    }
}

struct Sendable<T>(T);
// The free-threaded WGC callback only hands a D3D11 texture to the worker.
// The immediate context is created with SetMultithreadProtected(true).
unsafe impl<T> Send for Sendable<T> {}
unsafe impl<T> Sync for Sendable<T> {}
impl<T> Sendable<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

#[derive(Default)]
struct Latest {
    tex: Option<ID3D11Texture2D>,
    w: u32,
    h: u32,
}

struct Cap {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    latest: Arc<Sendable<Mutex<Latest>>>,
    rect: RECT,
    crop: Option<(RECT, Pixmap)>,
}

impl Drop for Cap {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

pub(crate) struct WgcCapture {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    rt: IDirect3DDevice,
    caps: HashMap<isize, Cap>,
    order: Vec<isize>,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    region: RECT,
    frame_dirty: Arc<AtomicBool>,
    frame_arrivals: Arc<AtomicU64>,
    last_list: Vec<(isize, RECT)>,
    publisher: FramePublisher,
    min_update_interval: Duration,
}

impl WgcCapture {
    pub(crate) fn new(min_update_interval: Duration) -> Result<Self, WgcFailure> {
        unsafe {
            if !GraphicsCaptureSession::IsSupported().map_err(|error| {
                WgcFailure::Unavailable(format!("GraphicsCaptureSession::IsSupported: {error}"))
            })? {
                return Err(WgcFailure::Unavailable(
                    "Windows Graphics Capture is not supported".into(),
                ));
            }
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1]),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .map_err(|error| WgcFailure::Unavailable(format!("D3D11CreateDevice: {error}")))?;
            let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (
                dev.ok_or_else(|| WgcFailure::Unavailable("D3D11 device is null".into()))?,
                ctx.ok_or_else(|| {
                    WgcFailure::Unavailable("D3D11 immediate context is null".into())
                })?,
            );
            let context_protection_available = ctx
                .cast::<ID3D11Multithread>()
                .ok()
                .map(|multithread| multithread.SetMultithreadProtected(true).as_bool())
                .unwrap_or(false);
            if !ThreadingPolicy::default().permits(context_protection_available) {
                return Err(WgcFailure::Unavailable(
                    "D3D context is shared with the capture callback without multithread protection"
                        .into(),
                ));
            }
            let rt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(
                &dev.cast::<IDXGIDevice>().map_err(|error| {
                    WgcFailure::Unavailable(format!("IDXGIDevice cast: {error}"))
                })?,
            )
            .map_err(|error| {
                WgcFailure::Unavailable(format!("CreateDirect3D11DeviceFromDXGIDevice: {error}"))
            })?
            .cast()
            .map_err(|error| WgcFailure::Unavailable(format!("IDirect3DDevice cast: {error}")))?;
            Ok(Self {
                dev,
                ctx,
                rt,
                caps: HashMap::new(),
                order: Vec::new(),
                staging: None,
                region: RECT::default(),
                frame_dirty: Arc::new(AtomicBool::new(false)),
                frame_arrivals: Arc::new(AtomicU64::new(0)),
                last_list: Vec::new(),
                publisher: FramePublisher::default(),
                min_update_interval,
            })
        }
    }

    pub(crate) fn frame_arrivals(&self) -> u64 {
        self.frame_arrivals.load(Ordering::Acquire)
    }

    pub(crate) fn invalidate(&mut self) {
        self.frame_dirty.store(true, Ordering::Release);
    }

    fn check_device(&self) -> Result<(), WgcFailure> {
        unsafe {
            self.dev.GetDeviceRemovedReason().map_err(|error| {
                WgcFailure::DeviceRemoved(format!("GetDeviceRemovedReason: {error}"))
            })
        }
    }

    fn start(&self, hwnd: isize) -> Result<Cap, WgcFailure> {
        unsafe {
            let interop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                    .map_err(|error| {
                        WgcFailure::Unavailable(format!("IGraphicsCaptureItemInterop: {error}"))
                    })?;
            let item: GraphicsCaptureItem =
                interop
                    .CreateForWindow(HWND(hwnd as *mut _))
                    .map_err(|error| {
                        WgcFailure::Unavailable(format!("CreateForWindow({hwnd}): {error}"))
                    })?;
            let size = item.Size().map_err(|error| {
                WgcFailure::Unavailable(format!("GraphicsCaptureItem::Size: {error}"))
            })?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &self.rt,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                size,
            )
            .map_err(|error| WgcFailure::Unavailable(format!("CreateFreeThreaded: {error}")))?;
            let latest = Arc::new(Sendable(Mutex::new(Latest::default())));
            let callback_latest = latest.clone();
            let dirty = self.frame_dirty.clone();
            let arrivals = self.frame_arrivals.clone();
            let handler = TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                move |pool, _| {
                    let Some(pool) = pool.as_ref() else {
                        return Ok(());
                    };
                    let frame = pool.TryGetNextFrame()?;
                    let size = frame.ContentSize()?;
                    let texture: ID3D11Texture2D = frame
                        .Surface()?
                        .cast::<IDirect3DDxgiInterfaceAccess>()?
                        .GetInterface()?;
                    {
                        let mut latest = callback_latest
                            .get()
                            .lock()
                            .unwrap_or_else(|error| error.into_inner());
                        latest.tex = Some(texture);
                        latest.w = size.Width.max(1) as u32;
                        latest.h = size.Height.max(1) as u32;
                    }
                    drop(frame);
                    arrivals.fetch_add(1, Ordering::AcqRel);
                    dirty.store(true, Ordering::Release);
                    Ok(())
                },
            );
            pool.FrameArrived(&handler)
                .map_err(|error| WgcFailure::Unavailable(format!("FrameArrived: {error}")))?;
            let session = pool.CreateCaptureSession(&item).map_err(|error| {
                WgcFailure::Unavailable(format!("CreateCaptureSession: {error}"))
            })?;
            let interval = TimeSpan {
                Duration: (self.min_update_interval.as_secs_f64() * 10_000_000.0) as i64,
            };
            let _ = session.SetMinUpdateInterval(interval);
            if session.SetIsBorderRequired(false).is_err() {
                return Err(WgcFailure::Unavailable(
                    "SetIsBorderRequired(false) is unavailable".into(),
                ));
            }
            let _ = session.SetIsCursorCaptureEnabled(false);
            session
                .StartCapture()
                .map_err(|error| WgcFailure::Unavailable(format!("StartCapture: {error}")))?;
            Ok(Cap {
                session,
                pool,
                latest,
                rect: RECT::default(),
                crop: None,
            })
        }
    }

    fn read(&mut self, texture: &ID3D11Texture2D, rect: RECT) -> Result<Pixmap, WgcFailure> {
        self.check_device()?;
        let width = (rect.right - rect.left) as u32;
        let height = (rect.bottom - rect.top) as u32;
        let mut pixels = Pixmap::new(width, height).ok_or_else(|| {
            WgcFailure::Unavailable(format!("Pixmap::new({width}, {height}) failed"))
        })?;
        unsafe {
            if self.staging.as_ref().map(|staging| (staging.1, staging.2)) != Some((width, height))
            {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                };
                let mut staging = None;
                self.dev
                    .CreateTexture2D(&desc, None, Some(&mut staging))
                    .map_err(|error| {
                        WgcFailure::Unavailable(format!("CreateTexture2D(staging): {error}"))
                    })?;
                self.staging = Some((
                    staging
                        .ok_or_else(|| WgcFailure::Unavailable("staging texture is null".into()))?,
                    width,
                    height,
                ));
            }
            let staging = &self.staging.as_ref().unwrap().0;
            let source_box = D3D11_BOX {
                left: rect.left as u32,
                top: rect.top as u32,
                front: 0,
                right: rect.right as u32,
                bottom: rect.bottom as u32,
                back: 1,
            };
            self.ctx
                .CopySubresourceRegion(staging, 0, 0, 0, 0, texture, 0, Some(&source_box));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|error| {
                    if error.code() == windows::core::HRESULT(0x887A0006u32 as i32)
                        || error.code() == windows::core::HRESULT(0x887A0007u32 as i32)
                    {
                        WgcFailure::DeviceRemoved(format!("Map: {error}"))
                    } else {
                        WgcFailure::Unavailable(format!("Map: {error}"))
                    }
                })?;
            let row_bytes = width as usize * 4;
            let source = std::slice::from_raw_parts(
                mapped.pData as *const u8,
                mapped.RowPitch as usize * height as usize,
            );
            let destination = pixels.data_mut();
            let mut any_alpha = false;
            for row in 0..height as usize {
                let source_row = &source[row * mapped.RowPitch as usize..][..row_bytes];
                destination[row * row_bytes..][..row_bytes].copy_from_slice(source_row);
                any_alpha |= source_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0);
            }
            self.ctx.Unmap(staging, 0);
            if !any_alpha {
                for pixel in destination.as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
            }
            for pixel in destination.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Ok(pixels)
    }

    /// Composite all captured windows over `wallpaper`; returns None when the
    /// composed pixels are identical to the previous published frame.
    pub(crate) fn update(
        &mut self,
        region: RECT,
        wallpaper: &Pixmap,
    ) -> Result<Option<Pixmap>, WgcFailure> {
        self.check_device()?;
        let list = windows_under(&region);
        let region_moved = region != self.region;
        self.region = region;
        let before = self.caps.len();
        self.caps
            .retain(|hwnd, _| list.iter().any(|(candidate, _)| candidate == hwnd));
        let mut changed = self.caps.len() != before
            || self.frame_dirty.swap(false, Ordering::AcqRel)
            || self.publisher.is_empty();
        let caps_before_start = self.caps.len();
        for (hwnd, _) in &list {
            if !self.caps.contains_key(hwnd) {
                match self.start(*hwnd) {
                    Ok(capture) => {
                        self.caps.insert(*hwnd, capture);
                    }
                    Err(error) => {
                        if error.is_device_removed() {
                            return Err(error);
                        }
                        // A single non-capturable top-level window must not
                        // disable capture for every other window.
                    }
                }
            }
        }
        if !list.is_empty() && caps_before_start == 0 && self.caps.is_empty() {
            return Err(WgcFailure::Unavailable(
                "no capturable windows under the backdrop region".into(),
            ));
        }
        let order: Vec<isize> = list.iter().map(|(hwnd, _)| *hwnd).collect();
        changed |= order != self.order || list != self.last_list;
        self.order = order;
        self.last_list = list.clone();
        for (hwnd, window_rect) in &list {
            let Some(capture) = self.caps.get(hwnd) else {
                continue;
            };
            let latest = capture.latest.clone();
            let (texture, texture_width, texture_height) = {
                let latest = latest
                    .get()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                if latest.tex.is_none() {
                    continue;
                }
                if !(changed || region_moved || capture.rect != *window_rect) {
                    continue;
                }
                (latest.tex.clone().unwrap(), latest.w, latest.h)
            };
            let crop = if let Some(visible) = intersect(window_rect, &region) {
                let texture_rect = RECT {
                    left: (visible.left - window_rect.left).clamp(0, texture_width as i32),
                    top: (visible.top - window_rect.top).clamp(0, texture_height as i32),
                    right: (visible.right - window_rect.left).clamp(0, texture_width as i32),
                    bottom: (visible.bottom - window_rect.top).clamp(0, texture_height as i32),
                };
                if texture_rect.right <= texture_rect.left
                    || texture_rect.bottom <= texture_rect.top
                {
                    None
                } else {
                    Some((
                        RECT {
                            left: window_rect.left + texture_rect.left,
                            top: window_rect.top + texture_rect.top,
                            right: window_rect.left + texture_rect.right,
                            bottom: window_rect.top + texture_rect.bottom,
                        },
                        self.read(&texture, texture_rect)?,
                    ))
                }
            } else {
                None
            };
            let capture = self.caps.get_mut(hwnd).unwrap();
            let same = match (&capture.crop, &crop) {
                (Some((left_rect, left)), Some((right_rect, right))) => {
                    left_rect == right_rect && left.data() == right.data()
                }
                (None, None) => true,
                _ => false,
            };
            changed |= !same;
            capture.rect = *window_rect;
            capture.crop = crop;
        }
        if !changed {
            return Ok(None);
        }
        let mut output = wallpaper.clone();
        for hwnd in self.order.iter().rev() {
            if let Some((rect, pixels)) = self
                .caps
                .get(hwnd)
                .and_then(|capture| capture.crop.as_ref())
            {
                output.draw_pixmap(
                    rect.left - region.left,
                    rect.top - region.top,
                    pixels.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
        Ok(self.publisher.publish(output))
    }
}

fn rect_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?
    };
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}

fn intersect(left: &RECT, right: &RECT) -> Option<RECT> {
    let rect = RECT {
        left: left.left.max(right.left),
        top: left.top.max(right.top),
        right: left.right.min(right.right),
        bottom: left.bottom.min(right.bottom),
    };
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}

pub(crate) fn is_excluded_window_class(class: &str) -> bool {
    matches!(
        class,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

fn windows_under(region: &RECT) -> Vec<(isize, RECT)> {
    struct State {
        region: RECT,
        own_pid: u32,
        windows: Vec<(isize, RECT)>,
    }
    unsafe extern "system" fn each(hwnd: HWND, parameter: LPARAM) -> BOOL {
        let state = &mut *(parameter.0 as *mut State);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return true.into();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == state.own_pid {
            return true.into();
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex_style & WS_EX_TRANSPARENT.0 != 0 {
            return true.into();
        }
        if ex_style & WS_EX_LAYERED.0 != 0 {
            let mut alpha = 0u8;
            let mut flags = 0u32;
            if GetLayeredWindowAttributes(hwnd, std::ptr::null_mut(), &mut alpha, &mut flags)
                .as_bool()
                && flags & LWA_ALPHA != 0
                && alpha == 0
            {
                return true.into();
            }
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return true.into();
        }
        let mut class_buffer = [0u16; 64];
        let class_length = GetClassNameW(hwnd, &mut class_buffer) as usize;
        let class = String::from_utf16_lossy(&class_buffer[..class_length]);
        if is_excluded_window_class(&class) {
            return true.into();
        }
        let Some(rect) = rect_of(hwnd) else {
            return true.into();
        };
        if intersect(&rect, &state.region).is_none() {
            return true.into();
        }
        state.windows.push((hwnd.0 as isize, rect));
        let covers_region = rect.left <= state.region.left
            && rect.top <= state.region.top
            && rect.right >= state.region.right
            && rect.bottom >= state.region.bottom;
        (!(covers_region && ex_style & WS_EX_LAYERED.0 == 0) && state.windows.len() < MAX_WINDOWS)
            .into()
    }
    let mut state = State {
        region: *region,
        own_pid: unsafe { GetCurrentProcessId() },
        windows: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut state as *mut State as isize));
    }
    state.windows
}

enum Command {
    Poll,
    SetRegion {
        region: ScreenRect,
        wallpaper: Arc<Pixmap>,
    },
    Invalidate,
    Shutdown,
}

pub(crate) struct WgcWorker {
    commands: SyncSender<Command>,
    shared: Arc<Mutex<WorkerSnapshot>>,
    stop: Arc<AtomicBool>,
}

impl WgcWorker {
    pub(crate) fn spawn(
        region: ScreenRect,
        max_fps: u32,
        wallpaper: Arc<Pixmap>,
    ) -> Result<Self, String> {
        let (commands, receiver) = mpsc::sync_channel(COMMAND_QUEUE_CAPACITY);
        let shared = Arc::new(Mutex::new(WorkerSnapshot {
            state: WorkerState::Starting,
            fallback_reason: None,
            ..Default::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_shared = shared.clone();
        let worker_stop = stop.clone();
        std::thread::Builder::new()
            .name("nestdesk-wgc-worker".into())
            .spawn(move || {
                run_worker(
                    receiver,
                    worker_shared,
                    worker_stop,
                    region,
                    max_fps,
                    wallpaper,
                )
            })
            .map_err(|error| format!("spawn WGC worker: {error}"))?;
        Ok(Self {
            commands,
            shared,
            stop,
        })
    }

    pub(crate) fn request_poll(&self, _now_ms: u64) {
        match self.commands.try_send(Command::Poll) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }

    pub(crate) fn snapshot(&self) -> WorkerSnapshot {
        self.shared
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub(crate) fn invalidate(&self) {
        let _ = self.commands.try_send(Command::Invalidate);
    }

    pub(crate) fn set_region(&self, region: ScreenRect, wallpaper: Arc<Pixmap>) {
        let _ = self
            .commands
            .try_send(Command::SetRegion { region, wallpaper });
    }
}

impl Drop for WgcWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.commands.try_send(Command::Shutdown);
    }
}

fn run_worker(
    commands: Receiver<Command>,
    shared: Arc<Mutex<WorkerSnapshot>>,
    stop: Arc<AtomicBool>,
    mut region: ScreenRect,
    max_fps: u32,
    mut wallpaper: Arc<Pixmap>,
) {
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let max_fps = max_fps.clamp(1, 5);
    let minimum_interval = Duration::from_millis((1000 / max_fps).max(200) as u64);
    let mut capture = match WgcCapture::new(minimum_interval) {
        Ok(capture) => {
            publish_state(&shared, WorkerState::Running, None, 0, unsafe {
                GetCurrentThreadId()
            });
            Some(capture)
        }
        Err(error) => {
            publish_state(
                &shared,
                WorkerState::Fallback,
                Some(format!("WGC init failed: {error:?}")),
                0,
                unsafe { GetCurrentThreadId() },
            );
            None
        }
    };
    let mut recovery = RecoveryPolicy::default();
    let mut sequence = 0u64;
    let mut last_present: Option<Instant> = None;
    let mut max_observed_fps = 0.0f32;

    while !stop.load(Ordering::Acquire) {
        let command = match commands.recv_timeout(Duration::from_millis(200)) {
            Ok(command) => command,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match command {
            Command::Poll => {
                let mut snapshot = shared
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone();
                snapshot.polls += 1;
                if capture.is_none() {
                    if snapshot.state == WorkerState::Fallback
                        && snapshot.device_removed
                        && recovery.on_device_removed()
                    {
                        snapshot.state = WorkerState::Rebuilding;
                        snapshot.rebuild_count = recovery.rebuild_count();
                        *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
                        capture = match WgcCapture::new(minimum_interval) {
                            Ok(capture) => {
                                publish_state(
                                    &shared,
                                    WorkerState::Running,
                                    None,
                                    recovery.rebuild_count(),
                                    unsafe { GetCurrentThreadId() },
                                );
                                Some(capture)
                            }
                            Err(error) => {
                                publish_state(
                                    &shared,
                                    WorkerState::Fallback,
                                    Some(format!("WGC rebuild failed: {error:?}")),
                                    recovery.rebuild_count(),
                                    unsafe { GetCurrentThreadId() },
                                );
                                None
                            }
                        };
                    } else {
                        *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
                    }
                    continue;
                }
                if let Some(last) = last_present {
                    if last.elapsed() < minimum_interval {
                        snapshot.throttled_polls += 1;
                        *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
                        continue;
                    }
                }
                let rect = screen_rect(region);
                match capture.as_mut().unwrap().update(rect, wallpaper.as_ref()) {
                    Ok(Some(pixels)) => {
                        let now = Instant::now();
                        if let Some(last) = last_present {
                            let fps = 1.0 / now.duration_since(last).as_secs_f64().max(0.001);
                            max_observed_fps = max_observed_fps.max(fps.min(max_fps as f64) as f32);
                        }
                        last_present = Some(now);
                        sequence += 1;
                        snapshot.state = WorkerState::Running;
                        snapshot.fallback_reason = None;
                        snapshot.device_removed = false;
                        snapshot.rebuild_count = recovery.rebuild_count();
                        snapshot.latest = Some(LatestFrame {
                            sequence,
                            pixels: Arc::new(pixels),
                        });
                        snapshot.presents += 1;
                        snapshot.frame_arrivals = capture.as_ref().unwrap().frame_arrivals();
                        snapshot.max_fps = max_observed_fps;
                        *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
                    }
                    Ok(None) => {
                        snapshot.unchanged_skipped += 1;
                        snapshot.frame_arrivals = capture.as_ref().unwrap().frame_arrivals();
                        *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
                    }
                    Err(error) => {
                        let reason = format!("WGC update failed: {error:?}");
                        let device_removed = error.is_device_removed();
                        capture = None;
                        snapshot.state = WorkerState::Fallback;
                        snapshot.fallback_reason = Some(reason);
                        snapshot.device_removed = device_removed;
                        snapshot.rebuild_count = recovery.rebuild_count();
                        *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
                        if recovery.on_device_removed() {
                            publish_state(
                                &shared,
                                WorkerState::Rebuilding,
                                Some("capture failed; rebuilding once".into()),
                                recovery.rebuild_count(),
                                unsafe { GetCurrentThreadId() },
                            );
                            capture = match WgcCapture::new(minimum_interval) {
                                Ok(capture) => {
                                    publish_state(
                                        &shared,
                                        WorkerState::Running,
                                        None,
                                        recovery.rebuild_count(),
                                        unsafe { GetCurrentThreadId() },
                                    );
                                    Some(capture)
                                }
                                Err(rebuild_error) => {
                                    publish_state(
                                        &shared,
                                        WorkerState::Fallback,
                                        Some(format!("WGC rebuild failed: {rebuild_error:?}")),
                                        recovery.rebuild_count(),
                                        unsafe { GetCurrentThreadId() },
                                    );
                                    None
                                }
                            };
                        }
                    }
                }
            }
            Command::SetRegion {
                region: new_region,
                wallpaper: new_wallpaper,
            } => {
                region = new_region;
                wallpaper = new_wallpaper;
                if let Some(capture) = capture.as_mut() {
                    capture.invalidate();
                }
            }
            Command::Invalidate => {
                if let Some(capture) = capture.as_mut() {
                    capture.invalidate();
                }
            }
            Command::Shutdown => break,
        }
    }
    publish_state(
        &shared,
        WorkerState::Stopped,
        Some("worker stopped".into()),
        recovery.rebuild_count(),
        unsafe { GetCurrentThreadId() },
    );
    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }
}

fn publish_state(
    shared: &Mutex<WorkerSnapshot>,
    state: WorkerState,
    fallback_reason: Option<String>,
    rebuild_count: u8,
    thread_id: u32,
) {
    let mut snapshot = shared
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    snapshot.state = state;
    snapshot.fallback_reason = fallback_reason;
    snapshot.device_removed = state == WorkerState::Fallback && snapshot.device_removed;
    snapshot.rebuild_count = rebuild_count;
    snapshot.thread_id = thread_id;
    *shared.lock().unwrap_or_else(|error| error.into_inner()) = snapshot;
}

fn screen_rect(region: ScreenRect) -> RECT {
    RECT {
        left: region.x,
        top: region.y,
        right: region.x.saturating_add(region.width as i32),
        bottom: region.y.saturating_add(region.height as i32),
    }
}
