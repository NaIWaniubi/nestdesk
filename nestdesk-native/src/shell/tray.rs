// shell/tray.rs — 系统托盘图标与菜单；独立隐藏窗口线程，不依赖桌面窗口焦点。
use crate::messages::{Event, TrayCommand};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HMENU = *mut c_void;
type HICON = *mut c_void;
const WM_APP: u32 = 0x8000;
const WM_TRAY: u32 = WM_APP + 1;
const WM_CLOSE: u32 = 0x0010;
const WM_DESTROY: u32 = 0x0002;
const WM_COMMAND: u32 = 0x0111;
const WS_POPUP: u32 = 0x8000_0000;
const HWND_MESSAGE: HWND = -3isize as HWND;
const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const MF_STRING: u32 = 0;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const IDI_APPLICATION: *const u16 = 32512usize as *const u16;
const CMD_COLLECT: u16 = 1001;
const CMD_UNDO: u16 = 1002;
const CMD_PAUSE: u16 = 1003;
const CMD_SETTINGS: u16 = 1004;
const CMD_QUIT: u16 = 1005;
const CMD_SEARCH: u16 = 1006;
const CMD_CC: u16 = 1007;

#[repr(C)]
struct NOTIFYICONDATAW {
    cb_size: u32,
    hwnd: HWND,
    uid: u32,
    flags: u32,
    callback_message: u32,
    h_icon: HICON,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid_item: [u8; 16],
    balloon_icon: HICON,
}
#[repr(C)]
struct WNDCLASSW {
    style: u32,
    proc_: Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>,
    cls_extra: i32,
    wnd_extra: i32,
    instance: HINSTANCE,
    icon: HICON,
    cursor: HICON,
    background: *mut c_void,
    menu: *const u16,
    name: *const u16,
}
#[repr(C)]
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
#[derive(Clone, Copy, Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: *mut c_void,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: HWND, msg: u32, w: usize, l: isize) -> i32;
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn LoadIconW(instance: HINSTANCE, id: *const u16) -> HICON;
    fn Shell_NotifyIconW(message: u32, data: *mut NOTIFYICONDATAW) -> i32;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(menu: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
    fn DestroyMenu(menu: HMENU) -> i32;
    fn GetCursorPos(pt: *mut POINT) -> i32;
    fn SetForegroundWindow(hwnd: HWND) -> i32;
    fn TrackPopupMenu(
        menu: HMENU,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const c_void,
    ) -> u32;
}

thread_local! {
    static TX: std::cell::RefCell<Option<Sender<Event>>> = const { std::cell::RefCell::new(None) };
    static PAUSED: std::cell::RefCell<Option<Arc<AtomicBool>>> = const { std::cell::RefCell::new(None) };
}

pub struct Tray {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
    paused: Arc<AtomicBool>,
}

impl Tray {
    pub fn create(event_tx: Sender<Event>) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<isize>();
        let paused = Arc::new(AtomicBool::new(false));
        let paused_thread = paused.clone();
        let thread = std::thread::spawn(move || unsafe {
            PAUSED.with(|value| *value.borrow_mut() = Some(paused_thread));
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("NestDeskTrayWindow");
            let wc = WNDCLASSW {
                style: 0,
                proc_: Some(tray_proc),
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: std::ptr::null_mut(),
                cursor: std::ptr::null_mut(),
                background: std::ptr::null_mut(),
                menu: std::ptr::null(),
                name: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                wide("NestDesk").as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                instance,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                let _ = ready_tx.send(0);
                return;
            }
            TX.with(|tx| *tx.borrow_mut() = Some(event_tx));
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hwnd = hwnd;
            nid.uid = 1;
            nid.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.callback_message = WM_TRAY;
            nid.h_icon = LoadIconW(instance, IDI_APPLICATION);
            let tip = wide("NestDesk 归巢");
            nid.tip[..tip.len()].copy_from_slice(&tip);
            if Shell_NotifyIconW(NIM_ADD, &mut nid) == 0 {
                let _ = ready_tx.send(0);
                return;
            }
            let _ = ready_tx.send(hwnd as isize);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            Shell_NotifyIconW(NIM_DELETE, &mut nid);
        });
        let hwnd = ready_rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|_| "tray ready timeout")?;
        if hwnd == 0 {
            return Err("tray create failed".into());
        }
        Ok(Self {
            hwnd,
            thread: Some(thread),
            paused,
        })
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: usize, _lparam: isize) -> isize {
    match msg {
        WM_TRAY => {
            if wparam as u32 == 1 {
                show_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let command = match wparam as u16 {
                CMD_COLLECT => Some(TrayCommand::CollectDesktop),
                CMD_UNDO => Some(TrayCommand::UndoLast),
                CMD_PAUSE => Some(TrayCommand::TogglePause),
                CMD_SETTINGS => Some(TrayCommand::OpenSettings),
                CMD_SEARCH => Some(TrayCommand::OpenSearch),
                CMD_CC => Some(TrayCommand::OpenControlCenter),
                CMD_QUIT => Some(TrayCommand::Quit),
                _ => None,
            };
            if let Some(command) = command {
                TX.with(|tx| {
                    if let Some(tx) = tx.borrow().as_ref() {
                        let _ = tx.send(Event::Tray(command));
                    }
                });
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, _lparam),
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let paused = PAUSED.with(|value| {
        value
            .borrow()
            .as_ref()
            .map(|paused| paused.load(Ordering::Acquire))
            .unwrap_or(false)
    });
    AppendMenuW(
        menu,
        MF_STRING,
        CMD_COLLECT as usize,
        wide("收取桌面").as_ptr(),
    );
    AppendMenuW(
        menu,
        MF_STRING,
        CMD_UNDO as usize,
        wide("复原上批").as_ptr(),
    );
    AppendMenuW(
        menu,
        MF_STRING,
        CMD_PAUSE as usize,
        wide(if paused {
            "恢复面板"
        } else {
            "暂停面板"
        })
        .as_ptr(),
    );
    AppendMenuW(
        menu,
        MF_STRING,
        CMD_SETTINGS as usize,
        wide("打开设置").as_ptr(),
    );
    AppendMenuW(menu, MF_STRING, CMD_SEARCH as usize, wide("搜索…").as_ptr());
    AppendMenuW(menu, MF_STRING, CMD_CC as usize, wide("控制中心").as_ptr());
    AppendMenuW(
        menu,
        MF_STRING,
        CMD_QUIT as usize,
        wide("退出归巢").as_ptr(),
    );
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
    DestroyMenu(menu);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
