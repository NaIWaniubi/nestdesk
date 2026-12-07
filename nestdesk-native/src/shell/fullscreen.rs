//! Fullscreen foreground detection for automatic surface pause.

use std::ffi::c_void;

type HWND = *mut c_void;
type BOOL = i32;

const MONITOR_DEFAULTTONEAREST: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MONITORINFO {
    cb_size: u32,
    rc_monitor: RECT,
    rc_work: RECT,
    dw_flags: u32,
}

#[allow(clashing_extern_declarations)]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> HWND;
    fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    fn GetWindowThreadProcessId(hwnd: HWND, process_id: *mut u32) -> u32;
    fn GetClassNameW(hwnd: HWND, class_name: *mut u16, max_count: i32) -> i32;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn MonitorFromWindow(hwnd: HWND, flags: u32) -> *mut c_void;
    fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MONITORINFO) -> BOOL;
}

/// Returns true when a visible, non-shell foreground window covers its monitor.
/// Screenshot tools and NestDesk's own layered windows are excluded.
pub fn is_fullscreen_app(exclude_pid: u32) -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == exclude_pid {
            return false;
        }
        let mut class = [0u16; 256];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if len > 0 {
            let class = String::from_utf16_lossy(&class[..len as usize]);
            let class = class.to_ascii_lowercase();
            const EXCLUDED: [&str; 12] = [
                "shell_traywnd",
                "shell_secondarytraywnd",
                "progman",
                "workerw",
                "nestdeskwindowhostv2",
                "snipper",
                "screenclippinghost",
                "xboxgamebar",
                "wpscenter",
                "shadowplay",
                "sharex",
                "obs",
            ];
            if EXCLUDED.iter().any(|needle| class.contains(needle)) {
                return false;
            }
        }

        let mut window = RECT::default();
        if GetWindowRect(hwnd, &mut window) == 0 {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return false;
        }
        let mut info = MONITORINFO {
            cb_size: std::mem::size_of::<MONITORINFO>() as u32,
            rc_monitor: RECT::default(),
            rc_work: RECT::default(),
            dw_flags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        let monitor = info.rc_monitor;
        window.left <= monitor.left + 4
            && window.top <= monitor.top + 4
            && window.right >= monitor.right - 4
            && window.bottom >= monitor.bottom - 4
    }
}
