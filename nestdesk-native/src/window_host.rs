//! Win32 host for the three NestDesk surfaces.
//!
//! Invariants:
//! - Each HWND owns a stable heap-allocated `WindowState`; only that address is
//!   stored in `GWLP_USERDATA`. `WM_NCDESTROY` reclaims it and `Drop` is an
//!   idempotent fallback for windows that were never destroyed.
//! - Desktop/Dock are `WS_EX_NOACTIVATE`; they are not an exit path for Esc or
//!   other keyboard input. `WindowHost::request_close` remains the explicit
//!   close path, with tray/Overlay integration added by later slices.
//! - `CreateDIBSection` receives a real `ppvBits` out-parameter and the
//!   returned pointer is validated before use.

use crate::messages::{DamageRect, Event, MouseButton, WindowEvent, WindowPlacement, WindowTarget};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type BOOL = i32;
type HRESULT = i32;
type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HGDIOBJ = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_HIDEWINDOW: u32 = 0x0080;
const SWP_NOOWNERZORDER: u32 = 0x0200;

const HWND_BOTTOM: HWND = 1usize as HWND;
const HWND_TOPMOST: HWND = -1isize as HWND;
const HWND_NOTOPMOST: HWND = -2isize as HWND;

const GWLP_USERDATA: i32 = -21;
const GW_HWNDLAST: u32 = 1;
const WM_NCCREATE: u32 = 0x0081;
const WM_NCDESTROY: u32 = 0x0082;
const WM_DESTROY: u32 = 0x0002;
const WM_MOVE: u32 = 0x0003;
const WM_SIZE: u32 = 0x0005;
const WM_SETFOCUS: u32 = 0x0007;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_CLOSE: u32 = 0x0010;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_PAINT: u32 = 0x000F;
const WM_DISPLAYCHANGE: u32 = 0x007E;
const WM_NCHITTEST: u32 = 0x0084;
const WM_KEYDOWN: u32 = 0x0100;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_CHAR: u32 = 0x0102;
const WM_HOTKEY: u32 = 0x0312;
const WM_TIMER: u32 = 0x0113;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MBUTTONDOWN: u32 = 0x0207;
const WM_MBUTTONUP: u32 = 0x0208;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_DPICHANGED: u32 = 0x02E0;
const WM_QUIT: u32 = 0x0012;

const HTTRANSPARENT: isize = -1;
const HTCLIENT: isize = 1;
const PM_REMOVE: u32 = 0x0001;
const ULW_ALPHA: u32 = 0x0000_0002;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const DIB_RGB_COLORS: u32 = 0;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;
const CF_HDROP: u32 = 15;
const TYMED_HGLOBAL: u32 = 0x0000_0001;
const DVASPECT_CONTENT: u32 = 1;
const DROPEFFECT_NONE: u32 = 0;
const DROPEFFECT_COPY: u32 = 1;
const S_OK: HRESULT = 0;
const E_NOINTERFACE: HRESULT = 0x8000_0402u32 as i32;

const TIMER_TICK: usize = 1;
const TIMER_REPIN: usize = 2;
const TIMER_TICK_MS: u32 = 500;
const TIMER_REPIN_MS: u32 = 2000;
const ANIMATION_INTERVAL_MS: u64 = 16;
const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const VK_N: u32 = 0x4E;
const VK_H: u32 = 0x48;
const VK_Z: u32 = 0x5A;
const VK_F: u32 = 0x46;

#[repr(C)]
#[derive(Clone, Copy)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SIZE {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: POINT,
    l_private: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BLENDFUNCTION {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFOHEADER {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RGBQUAD {
    rgb_blue: u8,
    rgb_green: u8,
    rgb_red: u8,
    rgb_reserved: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFO {
    bmi_header: BITMAPINFOHEADER,
    bmi_colors: [RGBQUAD; 1],
}

#[repr(C)]
struct WNDCLASSW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: HCURSOR,
    h_cursor: HCURSOR,
    hbr_background: HBRUSH,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[repr(C)]
struct CREATESTRUCTW {
    lp_create_params: *mut c_void,
    h_instance: HINSTANCE,
    h_menu: HMENU,
    hwnd_parent: HWND,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: u32,
    lpsz_name: *const u16,
    lpsz_class: *const u16,
    dw_ex_style: u32,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct GUID {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FORMATETC {
    cf_format: u32,
    ptd: *mut c_void,
    dw_aspect: u32,
    lindex: i32,
    tymed: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct STGMEDIUM {
    tymed: u32,
    hglobal: *mut c_void,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetModuleHandleW(module: *const u16) -> HINSTANCE;
    fn SetProcessDpiAwarenessContext(context: *mut c_void) -> BOOL;
    fn GetDpiForSystem() -> u32;
    fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: HMENU,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> BOOL;
    fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32, remove: u32) -> BOOL;
    fn TranslateMessage(msg: *const MSG) -> BOOL;
    fn DispatchMessageW(msg: *const MSG) -> isize;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> BOOL;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    fn SetWindowPos(
        hwnd: HWND,
        insert_after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> BOOL;
    fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    fn SetTimer(
        hwnd: HWND,
        id: usize,
        elapse_ms: u32,
        timer_proc: Option<unsafe extern "system" fn(HWND, u32, usize, u32)>,
    ) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> BOOL;
    fn LoadCursorW(instance: HINSTANCE, id: *const u16) -> HCURSOR;
    fn UpdateLayeredWindow(
        hwnd: HWND,
        hdc_dst: HDC,
        dst_point: *const POINT,
        size: *const SIZE,
        hdc_src: HDC,
        src_point: *const POINT,
        color_key: u32,
        blend: *const BLENDFUNCTION,
        flags: u32,
    ) -> BOOL;
    fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
    fn ScreenToClient(hwnd: HWND, point: *mut POINT) -> BOOL;
    fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    fn RegisterClipboardFormatW(format: *const u16) -> u32;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn IsWindow(hwnd: HWND) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn ValidateRect(hwnd: HWND, rect: *const RECT) -> BOOL;
    fn RegisterHotKey(hwnd: HWND, id: i32, modifiers: u32, vk: u32) -> BOOL;
    fn UnregisterHotKey(hwnd: HWND, id: i32) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> BOOL;
    fn CreateDIBSection(
        hdc: HDC,
        bitmap_info: *const BITMAPINFO,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> HBITMAP;
    fn SelectObject(hdc: HDC, object: HGDIOBJ) -> HGDIOBJ;
    fn DeleteObject(object: HGDIOBJ) -> BOOL;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn OleInitialize(reserved: *mut c_void) -> HRESULT;
    fn OleUninitialize();
    fn RegisterDragDrop(hwnd: HWND, drop_target: *mut c_void) -> HRESULT;
    fn RevokeDragDrop(hwnd: HWND) -> HRESULT;
    fn ReleaseStgMedium(medium: *mut STGMEDIUM);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalLock(handle: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(handle: *mut c_void) -> BOOL;
    fn GlobalSize(handle: *mut c_void) -> usize;
    fn GetTickCount64() -> u64;
    fn GetLastError() -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn DragQueryFileW(drop: *mut c_void, file_index: u32, file: *mut u16, length: u32) -> u32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> HRESULT;
}

const IID_IUNKNOWN: GUID = GUID {
    data1: 0,
    data2: 0,
    data3: 0,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

const IID_IDROPTARGET: GUID = GUID {
    data1: 0x0000_0122,
    data2: 0,
    data3: 0,
    data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
};

#[repr(C)]
struct IDropTargetVTable {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    drag_enter:
        unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINT, *mut u32) -> HRESULT,
    drag_over: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINT, *mut u32) -> HRESULT,
    drag_leave: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    drop: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, POINT, *mut u32) -> HRESULT,
}

#[repr(C)]
struct IDataObjectVTable {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_data: unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
    get_data_here:
        unsafe extern "system" fn(*mut c_void, *const FORMATETC, *mut STGMEDIUM) -> HRESULT,
    query_get_data: unsafe extern "system" fn(*mut c_void, *const FORMATETC) -> HRESULT,
}

static DROP_TARGET_VTABLE: IDropTargetVTable = IDropTargetVTable {
    query_interface: drop_target_query_interface,
    add_ref: drop_target_add_ref,
    release: drop_target_release,
    drag_enter: drop_target_drag_enter,
    drag_over: drop_target_drag_over,
    drag_leave: drop_target_drag_leave,
    drop: drop_target_drop,
};

#[repr(C)]
struct DropTarget {
    vtable: *const IDropTargetVTable,
    refcount: AtomicU32,
    target: WindowTarget,
    event_tx: Sender<Event>,
    msg_tx: Sender<HostMessage>,
    cf_url: u32,
    cf_uri_list: u32,
}

struct HitState {
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

impl HitState {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            alpha: vec![0; width.saturating_mul(height)],
        }
    }

    fn reset(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.alpha.clear();
        self.alpha.resize(width.saturating_mul(height), 0);
    }

    fn alpha_at(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0;
        }
        self.alpha
            .get(y as usize * self.width + x as usize)
            .copied()
            .unwrap_or(0)
    }

    fn set_alpha(&mut self, x: usize, y: usize, alpha: u8) {
        if x < self.width && y < self.height {
            if let Some(slot) = self.alpha.get_mut(y * self.width + x) {
                *slot = alpha;
            }
        }
    }
}

struct WindowState {
    owner: Arc<AtomicPtr<WindowState>>,
    target: WindowTarget,
    hit: Arc<Mutex<HitState>>,
    event_ready: Arc<AtomicBool>,
    event_tx: Sender<Event>,
    msg_tx: Sender<HostMessage>,
}

struct Surface {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    width: i32,
    height: i32,
    hit: Arc<Mutex<HitState>>,
    default_alpha: u8,
    last_alpha: u8,
}

enum HostMessage {
    Event(Event),
    Pump,
    Repin(WindowTarget),
    DpiChanged {
        target: WindowTarget,
        suggested: RECT,
        dpi: u32,
    },
    Quit,
}

#[derive(Clone, Copy, Debug)]
pub struct WindowHostConfig {
    pub desktop: WindowPlacement,
    pub dock: WindowPlacement,
    pub overlay: WindowPlacement,
    pub desktop_alpha: u8,
    pub dock_alpha: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct PresentedFrame<'a> {
    pub pixels: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub damage: DamageRect,
    pub x: i32,
    pub y: i32,
    pub alpha: u8,
}

pub struct WindowHost {
    desktop: HWND,
    dock: HWND,
    overlay: HWND,
    event_tx: Sender<Event>,
    animating: bool,
    instance: HINSTANCE,
    msg_tx: Sender<HostMessage>,
    msg_rx: Receiver<HostMessage>,
    states: Vec<Arc<AtomicPtr<WindowState>>>,
    surfaces: Vec<Surface>,
    placements: [WindowPlacement; 3],
    drop_targets: Vec<*mut DropTarget>,
    ole_initialized: bool,
    event_ready: Arc<AtomicBool>,
    cf_url: u32,
    cf_uri_list: u32,
    first_frame_sent: bool,
}

impl WindowHost {
    pub fn new(config: WindowHostConfig, event_tx: Sender<Event>) -> Result<Self, String> {
        for placement in [config.desktop, config.dock, config.overlay] {
            validate_placement(placement)?;
        }

        let (msg_tx, msg_rx) = mpsc::channel::<HostMessage>();
        let event_ready = Arc::new(AtomicBool::new(false));
        let ole_initialize_result = unsafe { OleInitialize(std::ptr::null_mut()) };
        let ole_initialized = ole_initialize_result >= 0;

        let mut host = Self {
            desktop: std::ptr::null_mut(),
            dock: std::ptr::null_mut(),
            overlay: std::ptr::null_mut(),
            event_tx,
            animating: false,
            instance: std::ptr::null_mut(),
            msg_tx,
            msg_rx,
            states: Vec::new(),
            surfaces: Vec::new(),
            placements: [config.desktop, config.dock, config.overlay],
            drop_targets: Vec::new(),
            ole_initialized,
            event_ready,
            cf_url: 0,
            cf_uri_list: 0,
            first_frame_sent: false,
        };

        unsafe {
            // PER_MONITOR_AWARE_V2. Failure usually means the process was
            // already configured; window creation must still be attempted.
            ensure_dpi_awareness();

            host.instance = GetModuleHandleW(std::ptr::null());
            if host.instance.is_null() {
                return Err(format!(
                    "GetModuleHandleW failed: {}",
                    std::io::Error::last_os_error()
                ));
            }

            let class_name = wide("NestDeskWindowHostV2");
            let wc = WNDCLASSW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: host.instance,
                h_icon: std::ptr::null_mut(),
                h_cursor: LoadCursorW(std::ptr::null_mut(), 32512usize as *const u16),
                hbr_background: std::ptr::null_mut(),
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            if RegisterClassW(&wc) == 0 {
                let error = GetLastError();
                if error != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(format!(
                        "RegisterClassW failed: {}",
                        std::io::Error::last_os_error()
                    ));
                }
            }

            host.cf_url = RegisterClipboardFormatW(wide("UniformResourceLocatorW").as_ptr());
            host.cf_uri_list = RegisterClipboardFormatW(wide("text/uri-list").as_ptr());

            host.create_target(
                WindowTarget::Desktop,
                config.desktop,
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                true,
                config.desktop_alpha,
                &class_name,
            )?;
            host.create_target(
                WindowTarget::Dock,
                config.dock,
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                true,
                config.dock_alpha,
                &class_name,
            )?;
            host.create_target(
                WindowTarget::Overlay,
                config.overlay,
                WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                false,
                255,
                &class_name,
            )?;

            // Conflicts are non-fatal: another instance may own the hotkey.
            let _ = RegisterHotKey(host.desktop, 1, MOD_CONTROL | MOD_ALT, VK_N);
            let _ = RegisterHotKey(host.desktop, 2, MOD_CONTROL | MOD_ALT, VK_H);
            let _ = RegisterHotKey(host.desktop, 3, MOD_CONTROL | MOD_ALT, VK_Z);
            let _ = RegisterHotKey(host.desktop, 4, MOD_CONTROL | MOD_ALT, VK_F);
            let _ = RegisterHotKey(host.desktop, 5, MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_F);
        }

        while host.msg_rx.try_recv().is_ok() {}
        host.event_ready.store(true, Ordering::Release);
        let _ = host.event_tx.send(Event::Window(WindowEvent::Ready));
        let _ = host.msg_tx.send(HostMessage::Pump);
        Ok(host)
    }

    pub fn run<F>(mut self, mut on_event: F) -> Result<(), String>
    where
        F: FnMut(&mut WindowHost, Event) -> bool,
    {
        let result = self.run_loop(&mut on_event);
        unsafe {
            self.cleanup();
        }
        result
    }

    pub fn present(
        &mut self,
        target: WindowTarget,
        frame: PresentedFrame<'_>,
    ) -> Result<(), String> {
        validate_frame(&frame)?;
        let index = target_index(target);
        let surface = self
            .surfaces
            .get_mut(index)
            .ok_or_else(|| "present called before the target surface was created".to_string())?;

        // `x`/`y` are retained in the frozen frame contract for renderer/host
        // coordination. Placement remains explicit through `set_placement`;
        // partial presents must never move a window implicitly.
        let _ = (frame.x, frame.y);

        let resized = surface.width != frame.width as i32 || surface.height != frame.height as i32;
        if resized {
            unsafe {
                surface.resize(frame.width as i32, frame.height as i32)?;
            }
        }

        // The configured surface opacity caps the frame opacity; both feed
        // the single SourceConstantAlpha value used by UpdateLayeredWindow.
        let constant_alpha = frame.alpha.min(surface.default_alpha);
        let full_damage = DamageRect {
            x: 0,
            y: 0,
            width: frame.width,
            height: frame.height,
        };
        let damage = if resized || surface.last_alpha != constant_alpha {
            full_damage
        } else {
            clamp_damage(&frame)
        };

        if damage.width > 0 && damage.height > 0 {
            let row_bytes = damage.width as usize * 4;
            for row in 0..damage.height as usize {
                let src_x = damage.x as usize;
                let src_y = damage.y as usize + row;
                let src = (src_y * frame.width as usize + src_x) * 4;
                let dst = (src_y * surface.width as usize + src_x) * 4;
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        frame.pixels.as_ptr().add(src),
                        surface.bits.add(dst),
                        row_bytes,
                    );
                }
            }
        }

        {
            let mut hit = surface.hit.lock().unwrap_or_else(|e| e.into_inner());
            if hit.width != frame.width as usize || hit.height != frame.height as usize {
                hit.reset(frame.width as usize, frame.height as usize);
            }
            for row in 0..damage.height as usize {
                for column in 0..damage.width as usize {
                    let x = damage.x as usize + column;
                    let y = damage.y as usize + row;
                    let pixel = (y * frame.width as usize + x) * 4;
                    let pixel_alpha = frame.pixels[pixel + 3] as u16;
                    let effective_alpha = ((pixel_alpha * constant_alpha as u16 + 127) / 255) as u8;
                    hit.set_alpha(x, y, effective_alpha);
                }
            }
        }
        surface.last_alpha = constant_alpha;

        let size = SIZE {
            cx: frame.width as i32,
            cy: frame.height as i32,
        };
        let src_point = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: constant_alpha,
            alpha_format: AC_SRC_ALPHA,
        };
        let updated = unsafe {
            UpdateLayeredWindow(
                surface.hwnd,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size,
                surface.mem_dc,
                &src_point,
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if updated == 0 {
            return Err(format!(
                "UpdateLayeredWindow failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        if !self.first_frame_sent {
            self.first_frame_sent = true;
            let _ = self.msg_tx.send(HostMessage::Event(Event::FirstFrame));
        }
        self.refresh_placement(target);
        Ok(())
    }

    pub fn set_visible(&mut self, target: WindowTarget, visible: bool) -> Result<(), String> {
        match target {
            WindowTarget::Overlay => {
                if visible {
                    self.focus_overlay()
                } else {
                    self.close_overlay()
                }
            }
            _ => {
                let hwnd = self.hwnd(target);
                if hwnd.is_null() {
                    return Err("target HWND is not available".to_string());
                }
                unsafe {
                    ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                }
                if visible {
                    self.repin(target);
                }
                Ok(())
            }
        }
    }

    pub fn set_placement(
        &mut self,
        target: WindowTarget,
        placement: WindowPlacement,
    ) -> Result<(), String> {
        validate_placement(placement)?;
        let hwnd = self.hwnd(target);
        if hwnd.is_null() {
            return Err("target HWND is not available".to_string());
        }
        let moved = unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                placement.x,
                placement.y,
                placement.width as i32,
                placement.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if moved == 0 {
            return Err(format!(
                "SetWindowPos failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        self.placements[target_index(target)] = placement;
        Ok(())
    }

    pub fn placement(&self, target: WindowTarget) -> WindowPlacement {
        let hwnd = self.hwnd(target);
        if !hwnd.is_null() {
            let mut rect: RECT = unsafe { std::mem::zeroed() };
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                return WindowPlacement {
                    x: rect.left,
                    y: rect.top,
                    width: (rect.right - rect.left).max(0) as u32,
                    height: (rect.bottom - rect.top).max(0) as u32,
                };
            }
        }
        self.placements[target_index(target)]
    }

    pub fn focus_overlay(&mut self) -> Result<(), String> {
        let hwnd = self.overlay;
        if hwnd.is_null() {
            return Err("Overlay HWND is not available".to_string());
        }
        let positioned = unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
        };
        if positioned == 0 {
            return Err(format!(
                "SetWindowPos(Overlay, TOPMOST) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        unsafe {
            // Windows may deny foreground activation; the topmost visible
            // Overlay is still correct when the foreground request is refused.
            SetForegroundWindow(hwnd);
        }
        Ok(())
    }

    pub fn close_overlay(&mut self) -> Result<(), String> {
        let hwnd = self.overlay;
        if hwnd.is_null() {
            return Err("Overlay HWND is not available".to_string());
        }
        let hidden = unsafe {
            SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            )
        };
        if hidden == 0 {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            return Err(format!(
                "SetWindowPos(Overlay, NOTOPMOST) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn set_animating(&mut self, on: bool) {
        self.animating = on;
    }

    pub fn apply_layout(
        &mut self,
        desktop: WindowPlacement,
        dock: WindowPlacement,
    ) -> Result<(), String> {
        validate_placement(desktop)?;
        validate_placement(dock)?;
        for (target, placement) in [(WindowTarget::Desktop, desktop), (WindowTarget::Dock, dock)] {
            let hwnd = self.hwnd(target);
            if hwnd.is_null() {
                continue;
            }
            let (x, y, width, height) = placement_xywh(placement)?;
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.refresh_placement(target);
            unsafe {
                emit_geometry(hwnd, target, &self.event_tx, &self.msg_tx);
            }
        }
        Ok(())
    }

    pub fn request_close(&self) -> Result<(), String> {
        if self.msg_tx.send(HostMessage::Quit).is_ok() {
            return Ok(());
        }

        if !self.desktop.is_null() {
            let _ = unsafe { PostMessageW(self.desktop, WM_CLOSE, 0, 0) };
        }
        unsafe {
            PostQuitMessage(0);
        }
        Ok(())
    }

    unsafe fn create_target(
        &mut self,
        target: WindowTarget,
        placement: WindowPlacement,
        ex_style: u32,
        show: bool,
        alpha: u8,
        class_name: &[u16],
    ) -> Result<(), String> {
        let (x, y, width, height) = placement_xywh(placement)?;
        let hit = Arc::new(Mutex::new(HitState::new(
            placement.width as usize,
            placement.height as usize,
        )));
        let (hwnd, owner) = create_host_window(
            self.instance,
            class_name,
            target,
            ex_style,
            x,
            y,
            width,
            height,
            self.msg_tx.clone(),
            self.event_tx.clone(),
            self.event_ready.clone(),
            hit.clone(),
        )?;
        self.states.push(owner);
        match target {
            WindowTarget::Desktop => self.desktop = hwnd,
            WindowTarget::Dock => self.dock = hwnd,
            WindowTarget::Overlay => self.overlay = hwnd,
        }

        if show {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            self.repin(target);
        }

        let surface = Surface::new(hwnd, width, height, hit, alpha)?;
        self.surfaces.push(surface);

        if target == WindowTarget::Desktop && SetTimer(hwnd, TIMER_TICK, TIMER_TICK_MS, None) == 0 {
            return Err(format!(
                "SetTimer(Tick) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        if target != WindowTarget::Overlay && SetTimer(hwnd, TIMER_REPIN, TIMER_REPIN_MS, None) == 0
        {
            return Err(format!(
                "SetTimer(Repin) failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        if self.ole_initialized {
            let drop_target = DropTarget::new(
                target,
                self.event_tx.clone(),
                self.msg_tx.clone(),
                self.cf_url,
                self.cf_uri_list,
            );
            let registered = RegisterDragDrop(hwnd, drop_target as *mut c_void);
            if registered >= 0 {
                self.drop_targets.push(drop_target);
            } else {
                DropTarget::release(drop_target as *mut c_void);
            }
        }
        Ok(())
    }

    fn run_loop<F>(&mut self, on_event: &mut F) -> Result<(), String>
    where
        F: FnMut(&mut WindowHost, Event) -> bool,
    {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            let mut last_animation_ms = GetTickCount64();
            loop {
                if self.animating {
                    loop {
                        let peeked = PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE);
                        if peeked == 0 {
                            break;
                        }
                        if peeked < 0 {
                            return Err(format!(
                                "PeekMessageW failed: {}",
                                std::io::Error::last_os_error()
                            ));
                        }
                        if msg.message == WM_QUIT {
                            let _ = on_event(self, Event::Quit);
                            return Ok(());
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                } else {
                    let received = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                    if received < 0 {
                        return Err(format!(
                            "GetMessageW failed: {}",
                            std::io::Error::last_os_error()
                        ));
                    }
                    if received == 0 {
                        let _ = on_event(self, Event::Quit);
                        break;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let mut pending = Vec::new();
                while let Ok(message) = self.msg_rx.try_recv() {
                    pending.push(message);
                }
                for message in pending {
                    if !self.handle_host_message(message, on_event)? {
                        return Ok(());
                    }
                }

                if self.animating {
                    let now_ms = GetTickCount64();
                    if now_ms.saturating_sub(last_animation_ms) >= ANIMATION_INTERVAL_MS {
                        if !self.handle_host_message(
                            HostMessage::Event(Event::AnimationTick { now_ms }),
                            on_event,
                        )? {
                            return Ok(());
                        }
                        last_animation_ms = now_ms;
                    }
                    if DwmFlush() < 0 {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                } else {
                    last_animation_ms = GetTickCount64();
                }
            }
        }
        Ok(())
    }

    fn handle_host_message<F>(
        &mut self,
        message: HostMessage,
        on_event: &mut F,
    ) -> Result<bool, String>
    where
        F: FnMut(&mut WindowHost, Event) -> bool,
    {
        match message {
            HostMessage::Event(event) => {
                if let Event::Window(WindowEvent::Moved { target, placement }) = &event {
                    self.placements[target_index(*target)] = *placement;
                }
                Ok(on_event(self, event))
            }
            HostMessage::Pump => {
                let now_ms = unsafe { GetTickCount64() };
                Ok(on_event(self, Event::Tick { now_ms }))
            }
            HostMessage::Repin(target) => {
                self.repin(target);
                Ok(true)
            }
            HostMessage::DpiChanged {
                target,
                suggested,
                dpi,
            } => {
                self.apply_dpi_change(target, suggested);
                let _ = self
                    .event_tx
                    .send(Event::Window(WindowEvent::DpiChanged { target, dpi }));
                Ok(true)
            }
            HostMessage::Quit => {
                let _ = on_event(self, Event::Quit);
                Ok(false)
            }
        }
    }

    fn apply_dpi_change(&mut self, target: WindowTarget, suggested: RECT) {
        let hwnd = self.hwnd(target);
        if hwnd.is_null() {
            return;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.refresh_placement(target);
        unsafe {
            emit_geometry(hwnd, target, &self.event_tx, &self.msg_tx);
        }
    }

    fn refresh_placement(&mut self, target: WindowTarget) {
        let hwnd = self.hwnd(target);
        if hwnd.is_null() {
            return;
        }
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
            self.placements[target_index(target)] = WindowPlacement {
                x: rect.left,
                y: rect.top,
                width: (rect.right - rect.left).max(0) as u32,
                height: (rect.bottom - rect.top).max(0) as u32,
            };
        }
    }

    fn repin(&self, target: WindowTarget) {
        if target == WindowTarget::Overlay {
            return;
        }
        let hwnd = self.hwnd(target);
        if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
            return;
        }
        unsafe {
            // Avoid a needless SetWindowPos when the surface is already the
            // bottom-most window in the current Z order.
            if GetWindow(hwnd, GW_HWNDLAST) != hwnd {
                SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    fn hwnd(&self, target: WindowTarget) -> HWND {
        match target {
            WindowTarget::Desktop => self.desktop,
            WindowTarget::Dock => self.dock,
            WindowTarget::Overlay => self.overlay,
        }
    }

    unsafe fn cleanup(&mut self) {
        self.event_ready.store(false, Ordering::Release);
        let hwnds = [self.desktop, self.dock, self.overlay];
        for hwnd in hwnds {
            if !hwnd.is_null() {
                KillTimer(hwnd, TIMER_TICK);
                KillTimer(hwnd, TIMER_REPIN);
            }
        }
        for hwnd in hwnds {
            if !hwnd.is_null() {
                RevokeDragDrop(hwnd);
            }
        }
        if !self.desktop.is_null() {
            for id in 1..=5 {
                let _ = UnregisterHotKey(self.desktop, id);
            }
        }
        for drop_target in self.drop_targets.drain(..) {
            DropTarget::release(drop_target as *mut c_void);
        }
        for hwnd in hwnds {
            if !hwnd.is_null() {
                DestroyWindow(hwnd);
            }
        }
        self.desktop = std::ptr::null_mut();
        self.dock = std::ptr::null_mut();
        self.overlay = std::ptr::null_mut();

        for surface in &mut self.surfaces {
            surface.free();
        }
        self.surfaces.clear();

        for (index, owner) in self.states.iter().enumerate() {
            let state = owner.load(Ordering::Acquire);
            if state.is_null() {
                continue;
            }
            let hwnd = hwnds.get(index).copied().unwrap_or(std::ptr::null_mut());
            if hwnd.is_null() || IsWindow(hwnd) == 0 {
                owner.store(std::ptr::null_mut(), Ordering::Release);
                drop(Box::from_raw(state));
            }
        }
        self.states.clear();

        if self.ole_initialized {
            OleUninitialize();
            self.ole_initialized = false;
        }
    }
}

impl Drop for WindowHost {
    fn drop(&mut self) {
        unsafe {
            self.cleanup();
        }
    }
}

impl Surface {
    unsafe fn new(
        hwnd: HWND,
        width: i32,
        height: i32,
        hit: Arc<Mutex<HitState>>,
        default_alpha: u8,
    ) -> Result<Self, String> {
        if width <= 0 || height <= 0 {
            return Err("surface dimensions must be positive".to_string());
        }
        let mut surface = Self {
            hwnd,
            mem_dc: std::ptr::null_mut(),
            bitmap: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            width,
            height,
            hit,
            default_alpha,
            last_alpha: 0,
        };
        surface.allocate()?;
        Ok(surface)
    }

    unsafe fn allocate(&mut self) -> Result<(), String> {
        let bitmap_info = BITMAPINFO {
            bmi_header: BITMAPINFOHEADER {
                bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                bi_width: self.width,
                bi_height: -self.height,
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0,
                bi_size_image: (self.width as u32)
                    .checked_mul(self.height as u32)
                    .and_then(|pixels| pixels.checked_mul(4))
                    .ok_or_else(|| "DIB byte size overflow".to_string())?,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [RGBQUAD {
                rgb_blue: 0,
                rgb_green: 0,
                rgb_red: 0,
                rgb_reserved: 0,
            }],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            std::ptr::null_mut(),
            &bitmap_info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bitmap.is_null() {
            return Err(format!(
                "CreateDIBSection failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        if bits.is_null() {
            DeleteObject(bitmap);
            return Err("CreateDIBSection returned a null ppvBits pointer".to_string());
        }
        let mem_dc = CreateCompatibleDC(std::ptr::null_mut());
        if mem_dc.is_null() {
            DeleteObject(bitmap);
            return Err(format!(
                "CreateCompatibleDC failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        if SelectObject(mem_dc, bitmap as HGDIOBJ).is_null() {
            DeleteDC(mem_dc);
            DeleteObject(bitmap);
            return Err(format!(
                "SelectObject(DIB) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        self.bitmap = bitmap;
        self.mem_dc = mem_dc;
        self.bits = bits as *mut u8;
        Ok(())
    }

    unsafe fn resize(&mut self, width: i32, height: i32) -> Result<(), String> {
        if width == self.width && height == self.height {
            return Ok(());
        }
        let mut replacement = Self::new(
            self.hwnd,
            width,
            height,
            self.hit.clone(),
            self.default_alpha,
        )?;
        replacement.last_alpha = self.last_alpha;
        self.free();
        self.mem_dc = replacement.mem_dc;
        self.bitmap = replacement.bitmap;
        self.bits = replacement.bits;
        self.width = replacement.width;
        self.height = replacement.height;
        Ok(())
    }

    unsafe fn free(&mut self) {
        if !self.mem_dc.is_null() {
            DeleteDC(self.mem_dc);
            self.mem_dc = std::ptr::null_mut();
        }
        if !self.bitmap.is_null() {
            DeleteObject(self.bitmap);
            self.bitmap = std::ptr::null_mut();
        }
        self.bits = std::ptr::null_mut();
    }
}

unsafe fn create_host_window(
    instance: HINSTANCE,
    class_name: &[u16],
    target: WindowTarget,
    ex_style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    msg_tx: Sender<HostMessage>,
    event_tx: Sender<Event>,
    event_ready: Arc<AtomicBool>,
    hit: Arc<Mutex<HitState>>,
) -> Result<(HWND, Arc<AtomicPtr<WindowState>>), String> {
    let owner = Arc::new(AtomicPtr::new(std::ptr::null_mut()));
    let state = Box::new(WindowState {
        owner: owner.clone(),
        target,
        hit,
        event_ready,
        event_tx,
        msg_tx,
    });
    let state_ptr = Box::into_raw(state);
    owner.store(state_ptr, Ordering::Release);

    let title = wide("NestDesk");
    let hwnd = CreateWindowExW(
        ex_style,
        class_name.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        x,
        y,
        width,
        height,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        instance,
        state_ptr as *mut c_void,
    );
    if hwnd.is_null() {
        let error = std::io::Error::last_os_error();
        let remaining = owner.load(Ordering::Acquire);
        if !remaining.is_null() {
            owner.store(std::ptr::null_mut(), Ordering::Release);
            drop(Box::from_raw(remaining));
        }
        return Err(format!("CreateWindowExW failed: {}", error));
    }
    Ok((hwnd, owner))
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_NCCREATE => {
            let create_struct = &*(lparam as *const CREATESTRUCTW);
            if create_struct.lp_create_params.is_null() {
                return 0;
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create_struct.lp_create_params as isize);
            1
        }
        WM_NCHITTEST => {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
            if state_ptr.is_null() {
                return HTTRANSPARENT;
            }
            let state = &*state_ptr;
            let mut point = point_from_lparam(lparam);
            if ScreenToClient(hwnd, &mut point) == 0 {
                return HTTRANSPARENT;
            }
            let alpha = state
                .hit
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .alpha_at(point.x, point.y);
            if alpha == 0 {
                HTTRANSPARENT
            } else {
                HTCLIENT
            }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            ValidateRect(hwnd, std::ptr::null());
            0
        }
        WM_TIMER => {
            if let Some(state) = window_state(hwnd) {
                if !state.event_ready.load(Ordering::Acquire) {
                    return 0;
                }
                match wparam {
                    TIMER_TICK => {
                        let _ = state.msg_tx.send(HostMessage::Event(Event::Tick {
                            now_ms: GetTickCount64(),
                        }));
                    }
                    TIMER_REPIN => {
                        let _ = state.msg_tx.send(HostMessage::Repin(state.target));
                    }
                    _ => {}
                }
            }
            0
        }
        WM_DPICHANGED => {
            if let Some(state) = window_state(hwnd) {
                if state.event_ready.load(Ordering::Acquire) {
                    let suggested = *(lparam as *const RECT);
                    let dpi = (wparam & 0xFFFF) as u32;
                    let _ = state.msg_tx.send(HostMessage::DpiChanged {
                        target: state.target,
                        suggested,
                        dpi,
                    });
                }
            }
            0
        }
        WM_DISPLAYCHANGE => {
            if let Some(state) = window_state(hwnd) {
                post_event(state, Event::Window(WindowEvent::DisplayChanged));
            }
            0
        }
        WM_MOVE | WM_SIZE => {
            if let Some(state) = window_state(hwnd) {
                if state.event_ready.load(Ordering::Acquire) {
                    emit_geometry(hwnd, state.target, &state.event_tx, &state.msg_tx);
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(state) = window_state(hwnd) {
                if let Some((x, y)) = client_point(hwnd, lparam) {
                    post_event(
                        state,
                        Event::Window(WindowEvent::PointerMove {
                            target: state.target,
                            x: x as f32,
                            y: y as f32,
                        }),
                    );
                }
            }
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            if let Some(state) = window_state(hwnd) {
                if let Some((x, y)) = client_point(hwnd, lparam) {
                    let button = match msg {
                        WM_LBUTTONDOWN => MouseButton::Left,
                        WM_RBUTTONDOWN => MouseButton::Right,
                        _ => MouseButton::Middle,
                    };
                    post_event(
                        state,
                        Event::Window(WindowEvent::PointerDown {
                            target: state.target,
                            x: x as f32,
                            y: y as f32,
                            button,
                        }),
                    );
                }
            }
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            if let Some(state) = window_state(hwnd) {
                if let Some((x, y)) = client_point(hwnd, lparam) {
                    let button = match msg {
                        WM_LBUTTONUP => MouseButton::Left,
                        WM_RBUTTONUP => MouseButton::Right,
                        _ => MouseButton::Middle,
                    };
                    post_event(
                        state,
                        Event::Window(WindowEvent::PointerUp {
                            target: state.target,
                            x: x as f32,
                            y: y as f32,
                            button,
                        }),
                    );
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(state) = window_state(hwnd) {
                let delta = ((wparam >> 16) & 0xFFFF) as i16 as i32;
                post_event(
                    state,
                    Event::Window(WindowEvent::Wheel {
                        target: state.target,
                        delta,
                    }),
                );
            }
            0
        }
        WM_CHAR => {
            if let Some(state) = window_state(hwnd) {
                if let Some(ch) = char::from_u32(wparam as u32) {
                    post_event(
                        state,
                        Event::Window(WindowEvent::Char {
                            target: state.target,
                            ch,
                        }),
                    );
                }
            }
            0
        }
        WM_HOTKEY => {
            if let Some(state) = window_state(hwnd) {
                if let Some(hotkey) = hotkey_from_id(wparam) {
                    post_event(state, Event::Hotkey(hotkey));
                }
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if let Some(state) = window_state(hwnd) {
                post_event(
                    state,
                    Event::Window(WindowEvent::Key {
                        target: state.target,
                        vk: wparam as u32,
                    }),
                );
            }
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if let Some(state) = window_state(hwnd) {
                post_event(
                    state,
                    Event::Window(WindowEvent::FocusChanged {
                        target: state.target,
                        focused: msg == WM_SETFOCUS,
                    }),
                );
            }
            0
        }
        WM_CLOSE => {
            if let Some(state) = window_state(hwnd) {
                post_event(
                    state,
                    Event::Window(WindowEvent::CloseRequested {
                        target: state.target,
                    }),
                );
            }
            0
        }
        WM_DESTROY => {
            if let Some(state) = window_state(hwnd) {
                let _ = state.msg_tx.send(HostMessage::Quit);
            }
            0
        }
        WM_NCDESTROY => {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
            if !state_ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let state = Box::from_raw(state_ptr);
                state.owner.store(std::ptr::null_mut(), Ordering::Release);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn window_state(hwnd: HWND) -> Option<&'static WindowState> {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
    if state_ptr.is_null() {
        None
    } else {
        Some(&*state_ptr)
    }
}

unsafe fn post_event(state: &WindowState, event: Event) {
    if !state.event_ready.load(Ordering::Acquire) {
        return;
    }
    post_external_event(&state.event_tx, &state.msg_tx, event);
}

unsafe fn post_external_event(
    event_tx: &Sender<Event>,
    msg_tx: &Sender<HostMessage>,
    event: Event,
) {
    let _ = event_tx.send(event);
    let _ = msg_tx.send(HostMessage::Pump);
}

unsafe fn emit_geometry(
    hwnd: HWND,
    target: WindowTarget,
    event_tx: &Sender<Event>,
    msg_tx: &Sender<HostMessage>,
) {
    let mut window_rect: RECT = std::mem::zeroed();
    let mut client_rect: RECT = std::mem::zeroed();
    let mut sent = false;
    if GetWindowRect(hwnd, &mut window_rect) != 0 {
        let placement = WindowPlacement {
            x: window_rect.left,
            y: window_rect.top,
            width: (window_rect.right - window_rect.left).max(0) as u32,
            height: (window_rect.bottom - window_rect.top).max(0) as u32,
        };
        let _ = event_tx.send(Event::Window(WindowEvent::Moved { target, placement }));
        sent = true;
    }
    if GetClientRect(hwnd, &mut client_rect) != 0 {
        let _ = event_tx.send(Event::Window(WindowEvent::Resized {
            target,
            width: (client_rect.right - client_rect.left).max(0) as u32,
            height: (client_rect.bottom - client_rect.top).max(0) as u32,
        }));
        sent = true;
    }
    if sent {
        let _ = msg_tx.send(HostMessage::Pump);
    }
}

fn client_point(_hwnd: HWND, lparam: isize) -> Option<(i32, i32)> {
    // WM_MOUSE* lparam already contains client coordinates. Running
    // ScreenToClient here a second time offsets every hit-test by the window
    // position, which breaks overlays that are not at (0, 0).
    let point = point_from_lparam(lparam);
    Some((point.x, point.y))
}

fn point_from_lparam(lparam: isize) -> POINT {
    let value = lparam as u32;
    POINT {
        x: (value & 0xFFFF) as i16 as i32,
        y: ((value >> 16) & 0xFFFF) as i16 as i32,
    }
}

impl DropTarget {
    unsafe fn new(
        target: WindowTarget,
        event_tx: Sender<Event>,
        msg_tx: Sender<HostMessage>,
        cf_url: u32,
        cf_uri_list: u32,
    ) -> *mut DropTarget {
        Box::into_raw(Box::new(DropTarget {
            vtable: &DROP_TARGET_VTABLE,
            refcount: AtomicU32::new(1),
            target,
            event_tx,
            msg_tx,
            cf_url,
            cf_uri_list,
        }))
    }

    unsafe fn add_ref(this: *mut c_void) -> u32 {
        let target = &*(this as *mut DropTarget);
        target.refcount.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe fn release(this: *mut c_void) {
        if this.is_null() {
            return;
        }
        let target = this as *mut DropTarget;
        if (*target).refcount.fetch_sub(1, Ordering::AcqRel) == 1 {
            drop(Box::from_raw(target));
        }
    }
}

unsafe extern "system" fn drop_target_query_interface(
    this: *mut c_void,
    iid: *const GUID,
    result: *mut *mut c_void,
) -> HRESULT {
    if result.is_null() {
        return E_NOINTERFACE;
    }
    *result = std::ptr::null_mut();
    if iid.is_null() {
        return E_NOINTERFACE;
    }
    let iid = &*iid;
    if *iid == IID_IUNKNOWN || *iid == IID_IDROPTARGET {
        DropTarget::add_ref(this);
        *result = this;
        S_OK
    } else {
        E_NOINTERFACE
    }
}

unsafe extern "system" fn drop_target_add_ref(this: *mut c_void) -> u32 {
    DropTarget::add_ref(this)
}

unsafe extern "system" fn drop_target_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    let target = this as *mut DropTarget;
    let previous = (*target).refcount.fetch_sub(1, Ordering::AcqRel);
    if previous == 1 {
        drop(Box::from_raw(target));
        0
    } else {
        previous - 1
    }
}

unsafe extern "system" fn drop_target_drag_enter(
    this: *mut c_void,
    data_object: *mut c_void,
    _key_state: u32,
    _point: POINT,
    effect: *mut u32,
) -> HRESULT {
    let target = &*(this as *mut DropTarget);
    if !effect.is_null() {
        *effect = if data_supported(data_object, target.cf_url, target.cf_uri_list) {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
    }
    S_OK
}

unsafe extern "system" fn drop_target_drag_over(
    this: *mut c_void,
    data_object: *mut c_void,
    _key_state: u32,
    _point: POINT,
    effect: *mut u32,
) -> HRESULT {
    let target = &*(this as *mut DropTarget);
    if !effect.is_null() {
        *effect = if data_supported(data_object, target.cf_url, target.cf_uri_list) {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
    }
    S_OK
}

unsafe extern "system" fn drop_target_drag_leave(_this: *mut c_void) -> HRESULT {
    S_OK
}

unsafe extern "system" fn drop_target_drop(
    this: *mut c_void,
    data_object: *mut c_void,
    _key_state: u32,
    _point: POINT,
    effect: *mut u32,
) -> HRESULT {
    let target = &*(this as *mut DropTarget);
    let supported = data_supported(data_object, target.cf_url, target.cf_uri_list);
    if !effect.is_null() {
        *effect = if supported {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
    }
    if !supported {
        return S_OK;
    }

    let files = extract_hdrop(data_object);
    if !files.is_empty() {
        post_external_event(
            &target.event_tx,
            &target.msg_tx,
            Event::Window(WindowEvent::DropFiles {
                target: target.target,
                paths: files,
            }),
        );
    }
    let uris = extract_uri_list(data_object, target.cf_url, target.cf_uri_list);
    if !uris.is_empty() {
        post_external_event(
            &target.event_tx,
            &target.msg_tx,
            Event::Window(WindowEvent::DropUriList {
                target: target.target,
                uris,
            }),
        );
    }
    S_OK
}

unsafe fn format_etc(format: u32) -> FORMATETC {
    FORMATETC {
        cf_format: format,
        ptd: std::ptr::null_mut(),
        dw_aspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL,
    }
}

unsafe fn data_supported(data_object: *mut c_void, cf_url: u32, cf_uri_list: u32) -> bool {
    if data_object.is_null() {
        return false;
    }
    let vtable = *(data_object as *mut *mut IDataObjectVTable);
    if vtable.is_null() {
        return false;
    }
    for format in [CF_HDROP, cf_url, cf_uri_list] {
        if format == 0 {
            continue;
        }
        let format = format_etc(format);
        if ((*vtable).query_get_data)(data_object, &format) >= 0 {
            return true;
        }
    }
    false
}

unsafe fn get_hglobal(data_object: *mut c_void, format: u32) -> Option<STGMEDIUM> {
    if data_object.is_null() || format == 0 {
        return None;
    }
    let vtable = *(data_object as *mut *mut IDataObjectVTable);
    if vtable.is_null() {
        return None;
    }
    let format = format_etc(format);
    let mut medium: STGMEDIUM = std::mem::zeroed();
    let result = ((*vtable).get_data)(data_object, &format, &mut medium);
    if result < 0 {
        return None;
    }
    if medium.tymed & TYMED_HGLOBAL == 0 || medium.hglobal.is_null() {
        ReleaseStgMedium(&mut medium);
        return None;
    }
    Some(medium)
}

unsafe fn extract_hdrop(data_object: *mut c_void) -> Vec<String> {
    let Some(mut medium) = get_hglobal(data_object, CF_HDROP) else {
        return Vec::new();
    };
    let drop = medium.hglobal;
    let count = DragQueryFileW(drop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
    let mut paths = Vec::with_capacity(count as usize);
    for index in 0..count {
        let required = DragQueryFileW(drop, index, std::ptr::null_mut(), 0);
        if required == 0 {
            continue;
        }
        let mut buffer = vec![0u16; required as usize + 1];
        let copied = DragQueryFileW(drop, index, buffer.as_mut_ptr(), buffer.len() as u32);
        if copied > 0 {
            paths.push(String::from_utf16_lossy(&buffer[..copied as usize]));
        }
    }
    ReleaseStgMedium(&mut medium);
    paths
}

fn decode_uri_payload(format: u32, cf_url: u32, bytes: &[u8]) -> String {
    if format == cf_url {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn parse_uri_lines(text: &str) -> Vec<String> {
    text.split(['\0', '\n', '\r'])
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.starts_with('#'))
        .map(ToOwned::to_owned)
        .collect()
}

unsafe fn extract_uri_list(data_object: *mut c_void, cf_url: u32, cf_uri_list: u32) -> Vec<String> {
    for format in [cf_url, cf_uri_list] {
        if format == 0 {
            continue;
        }
        let Some(mut medium) = get_hglobal(data_object, format) else {
            continue;
        };
        let size = GlobalSize(medium.hglobal);
        let locked = GlobalLock(medium.hglobal) as *const u8;
        if locked.is_null() || size == 0 {
            if !locked.is_null() {
                GlobalUnlock(medium.hglobal);
            }
            ReleaseStgMedium(&mut medium);
            continue;
        }
        let bytes = std::slice::from_raw_parts(locked, size);
        let text = decode_uri_payload(format, cf_url, bytes);
        GlobalUnlock(medium.hglobal);
        ReleaseStgMedium(&mut medium);
        let uris = parse_uri_lines(&text);
        if !uris.is_empty() {
            return uris;
        }
    }
    Vec::new()
}

fn validate_frame(frame: &PresentedFrame<'_>) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Err("frame dimensions must be greater than zero".to_string());
    }
    if frame.width > i32::MAX as u32 || frame.height > i32::MAX as u32 {
        return Err("frame dimensions exceed i32::MAX".to_string());
    }
    let expected = frame
        .width
        .checked_mul(frame.height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "frame byte size overflow".to_string())?;
    if frame.pixels.len() != expected as usize {
        return Err(format!(
            "frame pixel length mismatch: expected {} bytes, got {}",
            expected,
            frame.pixels.len()
        ));
    }
    Ok(())
}

fn clamp_damage(frame: &PresentedFrame<'_>) -> DamageRect {
    if frame.damage.x >= frame.width || frame.damage.y >= frame.height {
        return DamageRect {
            x: frame.damage.x.min(frame.width),
            y: frame.damage.y.min(frame.height),
            width: 0,
            height: 0,
        };
    }
    DamageRect {
        x: frame.damage.x,
        y: frame.damage.y,
        width: frame.damage.width.min(frame.width - frame.damage.x),
        height: frame.damage.height.min(frame.height - frame.damage.y),
    }
}

fn validate_placement(placement: WindowPlacement) -> Result<(), String> {
    if placement.width == 0 || placement.height == 0 {
        return Err("window placement dimensions must be greater than zero".to_string());
    }
    if placement.width > i32::MAX as u32 || placement.height > i32::MAX as u32 {
        return Err("window placement dimensions exceed i32::MAX".to_string());
    }
    Ok(())
}

fn placement_xywh(placement: WindowPlacement) -> Result<(i32, i32, i32, i32), String> {
    validate_placement(placement)?;
    Ok((
        placement.x,
        placement.y,
        placement.width as i32,
        placement.height as i32,
    ))
}

fn hotkey_from_id(id: usize) -> Option<crate::messages::Hotkey> {
    match id {
        1 => Some(crate::messages::Hotkey::CollectDesktop),
        2 => Some(crate::messages::Hotkey::ToggleSurfaces),
        3 => Some(crate::messages::Hotkey::UndoLast),
        4 => Some(crate::messages::Hotkey::OpenSearch),
        5 => Some(crate::messages::Hotkey::ToggleFocus),
        _ => None,
    }
}

fn target_index(target: WindowTarget) -> usize {
    match target {
        WindowTarget::Desktop => 0,
        WindowTarget::Dock => 1,
        WindowTarget::Overlay => 2,
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Put the process in Per-Monitor V2 mode before any DPI query or HWND creation.
///
/// This is idempotent: Windows returns false when the process was already
/// configured, which is fine because the existing awareness mode remains set.
pub fn ensure_dpi_awareness() {
    unsafe {
        SetProcessDpiAwarenessContext(-4isize as *mut c_void);
    }
}

/// Current system DPI expressed as a multiplier from 96 DPI.
///
/// This is intended for Renderer initialization before any HWND exists. The
/// clamp keeps malformed or unexpected DPI values inside a sane range.
pub fn current_scale() -> f32 {
    scale_from_dpi(unsafe { GetDpiForSystem() })
}

fn scale_from_dpi(dpi: u32) -> f32 {
    (dpi.max(1) as f32 / 96.0).clamp(0.25, 8.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_hotkey_ids_match_the_documented_shortcuts() {
        assert_eq!(
            hotkey_from_id(1),
            Some(crate::messages::Hotkey::CollectDesktop)
        );
        assert_eq!(
            hotkey_from_id(2),
            Some(crate::messages::Hotkey::ToggleSurfaces)
        );
        assert_eq!(hotkey_from_id(3), Some(crate::messages::Hotkey::UndoLast));
        assert_eq!(hotkey_from_id(4), Some(crate::messages::Hotkey::OpenSearch));
        assert_eq!(hotkey_from_id(99), None);
    }

    #[test]
    fn presented_frame_requires_exact_bgra_length() {
        let pixels = [0u8; 3];
        let frame = PresentedFrame {
            pixels: &pixels,
            width: 1,
            height: 1,
            damage: DamageRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            },
            x: 0,
            y: 0,
            alpha: 255,
        };
        assert!(validate_frame(&frame).is_err());
    }

    #[test]
    fn damage_is_clamped_to_frame_bounds() {
        let pixels = [0u8; 16];
        let frame = PresentedFrame {
            pixels: &pixels,
            width: 2,
            height: 2,
            damage: DamageRect {
                x: 1,
                y: 1,
                width: 8,
                height: 8,
            },
            x: 0,
            y: 0,
            alpha: 255,
        };
        assert_eq!(
            clamp_damage(&frame),
            DamageRect {
                x: 1,
                y: 1,
                width: 1,
                height: 1
            }
        );
    }

    #[test]
    fn damage_outside_frame_is_empty() {
        let pixels = [0u8; 16];
        let frame = PresentedFrame {
            pixels: &pixels,
            width: 2,
            height: 2,
            damage: DamageRect {
                x: 9,
                y: 9,
                width: 4,
                height: 4,
            },
            x: 0,
            y: 0,
            alpha: 255,
        };
        assert_eq!(clamp_damage(&frame).width, 0);
        assert_eq!(clamp_damage(&frame).height, 0);
    }

    #[test]
    fn system_scale_is_clamped() {
        assert_eq!(scale_from_dpi(0), 0.25);
        assert_eq!(scale_from_dpi(96), 1.0);
        assert_eq!(scale_from_dpi(192), 2.0);
        assert_eq!(scale_from_dpi(u32::MAX), 8.0);
    }

    #[test]
    fn mouse_lparam_is_already_client_relative() {
        let lparam = ((81i32 << 16) | 378i32) as isize;
        assert_eq!(client_point(std::ptr::null_mut(), lparam), Some((378, 81)));
    }

    #[test]
    fn uri_list_uses_utf8_and_filters_comments_and_blank_lines() {
        const CF_URL: u32 = 1;
        const CF_URI_LIST: u32 = 2;
        let payload = "# comment\r\nhttps://example.com/文件.txt\r\n\r\n";
        let decoded = decode_uri_payload(CF_URI_LIST, CF_URL, payload.as_bytes());
        assert_eq!(
            parse_uri_lines(&decoded),
            vec!["https://example.com/文件.txt".to_string()]
        );
    }

    #[test]
    fn uniform_url_uses_utf16() {
        const CF_URL: u32 = 1;
        let wide: Vec<u16> = "https://example.com/文件.txt\0".encode_utf16().collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let decoded = decode_uri_payload(CF_URL, CF_URL, &bytes);
        assert_eq!(
            parse_uri_lines(&decoded),
            vec!["https://example.com/文件.txt"]
        );
    }
}
