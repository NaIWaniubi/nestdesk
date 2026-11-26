// layer.rs — Win32 桌面层与系统信息原语（零第三方依赖，S0 spike 实测结论的正式化）
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;

pub type HWND = *mut c_void;

const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SW_SHOWNOACTIVATE: i32 = 4; // 恢复最小化但不激活（SW_RESTORE=9 会抢焦点）

#[repr(C)]
#[derive(Default, Clone, Copy)]
#[allow(dead_code)] // FFI 结构体：字段必须完整布局，部分字段不参与计算
pub struct MemoryStatusEx {
    pub dw_length: u32,
    pub dw_memory_load: u32,
    pub ull_total_phys: u64,
    pub ull_avail_phys: u64,
    pub ull_total_pagefile: u64,
    pub ull_avail_pagefile: u64,
    pub ull_total_virtual: u64,
    pub ull_avail_virtual: u64,
    pub ull_avail_extended_virtual: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SystemPowerStatus {
    pub ac_line_status: u8,
    pub battery_flag: u8,
    pub battery_life_percent: u8,
    pub system_status_flag: u8,
    pub battery_life_time: u32,
    pub battery_full_life_time: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct FileTimeT {
    pub lo: u32,
    pub hi: u32,
}
impl FileTimeT {
    fn u64(&self) -> u64 { ((self.hi as u64) << 32) | self.lo as u64 }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
    fn IsWindow(hwnd: HWND) -> i32;
    fn IsIconic(hwnd: HWND) -> i32;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn GetWindowLongPtrW(hwnd: HWND, idx: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, idx: i32, value: isize) -> isize;
    fn SetLayeredWindowAttributes(hwnd: HWND, color_key: u32, alpha: u8, flags: u32) -> i32;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemTimes(idle: *mut FileTimeT, kernel: *mut FileTimeT, user: *mut FileTimeT) -> i32;
    fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
    fn GetSystemPowerStatus(sps: *mut SystemPowerStatus) -> i32;
    fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    fn GetActiveProcessorCount(group_number: u16) -> u32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, buffer: *mut c_void, length: u32, return_length: *mut u32) -> i32;
}

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetNumberOfInterfaces(count: *mut u32) -> u32;
    fn GetIfEntry(row: *mut c_void) -> u32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, pv: *const u32, cb: u32) -> i32;
}

/// 按控制台设置实时刷新窗口不透明度（30..=255）。只改 LWA_ALPHA，
/// 不碰扩展样式——扩展样式的反复改写会把窗口踢出桌面合成（实测教训）。
pub unsafe fn set_alpha(h: HWND, alpha: u8) {
    unsafe {
        if h.is_null() || IsWindow(h) == 0 {
            return;
        }
        let a = alpha.clamp(30, 255);
        SetLayeredWindowAttributes(h, 0, a, 0x2 /* LWA_ALPHA */);
    }
}

/// Win11 DWM 圆角。注意：ACRYLIC backdrop 与 WS_EX_LAYERED+LWA_ALPHA 互斥，
/// 曾导致窗口整体不进桌面合成（A/B 实测），故只设圆角、不设 backdrop。
pub unsafe fn style_surface(h: HWND) {
    unsafe {
        if h.is_null() {
            return;
        }
        let corner: u32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(h, 33, &corner, 4);
    }
}

/// 窗口扩展样式定型（仅应每窗执行一次；反复改写会破坏桌面合成，实测教训）。
/// tauri transparent 窗口带 WS_EX_NOREDIRECTIONBITMAP(0x40000)，该样式窗口沉底后
/// 不参与桌面合成（A/B 实测）。去掉它并补 WS_EX_LAYERED+LWA_ALPHA：
/// 走分层合成路径，既保留 CSS 半透明，也能沉到桌面层。
pub unsafe fn ensure_layered(h: HWND) {
    unsafe {
        if h.is_null() || IsWindow(h) == 0 {
            return;
        }
        const EX_LAYERED: isize = 0x0008_0000;
        const EX_NO_REDIR: isize = 0x0004_0000;
        let ex = GetWindowLongPtrW(h, -20);
        if (ex & EX_NO_REDIR) != 0 || (ex & EX_LAYERED) == 0 {
            SetWindowLongPtrW(h, -20, (ex & !EX_NO_REDIR) | EX_LAYERED);
            SetLayeredWindowAttributes(h, 0, 254, 0x2 /* LWA_ALPHA */);
        }
    }
}

/// 显示原生消息框（右键菜单 CLI 在 release 无控制台时用它反馈结果）。
pub fn message_box(text: &str, caption: &str) {
    unsafe {
        let t: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let c: Vec<u16> = caption.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x40 /* MB_ICONINFORMATION */);
    }
}

/// 安全包装：判断 HWND 是否仍存活（用于清理 STYLED 死条目）。
pub fn is_window(h: HWND) -> bool {
    unsafe { !h.is_null() && IsWindow(h) != 0 }
}

/// 只在真的需要时重钉：被 Win+D 最小化，或已经不在最底。Z 序稳定时零系统调用代价。
pub unsafe fn repin_if_needed(h: HWND) {
    unsafe {
        if h.is_null() || IsWindow(h) == 0 {
            return;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_SHOWNOACTIVATE);
            SetWindowPos(h, 1 as HWND, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            return;
        }
        if GetWindow(h, 1 /* GW_HWNDLAST */) != h {
            SetWindowPos(h, 1 as HWND, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

static CPU_PREV: Mutex<Option<(u64, u64, u64)>> = Mutex::new(None);

/// SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION（NtQuerySystemInformation class 8）
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct ProcessorPerf {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupt_count: u32,
    _reserved: u32, // 结构体总长 48 字节；少了它会触发 STATUS_INFO_LENGTH_MISMATCH
}

static CORE_PREV: Mutex<Option<Vec<(u64, u64, u64)>>> = Mutex::new(None);

/// 每逻辑核占用率 0.0–1.0。首次调用返回全 0（建立基线）。
pub fn cpu_cores() -> Vec<f32> {
    unsafe {
        let n = GetActiveProcessorCount(0xFFFF).max(1) as usize;
        let mut buf = vec![ProcessorPerf::default(); n];
        let mut ret = 0u32;
        let status = NtQuerySystemInformation(
            8,
            buf.as_mut_ptr() as *mut c_void,
            (n * std::mem::size_of::<ProcessorPerf>()) as u32,
            &mut ret,
        );
        if status != 0 {
            return Vec::new();
        }
        let mut prev = CORE_PREV.lock().unwrap_or_else(|e| e.into_inner());
        let out = match prev.as_ref() {
            Some(p) if p.len() == n => {
                let mut v = Vec::with_capacity(n);
                for (i, cur) in buf.iter().enumerate() {
                    let (pi, pk, pu) = p[i];
                    let di = (cur.idle as u64).saturating_sub(pi);
                    let dt = ((cur.kernel as u64).saturating_add(cur.user as u64))
                        .saturating_sub(pk.saturating_add(pu));
                    let usage = if dt == 0 { 0.0 } else { 1.0 - (di as f64 / dt as f64) };
                    v.push(usage.clamp(0.0, 1.0) as f32);
                }
                v
            }
            _ => vec![0.0; n],
        };
        *prev = Some(buf.iter().map(|x| (x.idle as u64, x.kernel as u64, x.user as u64)).collect());
        out
    }
}

static NET_PREV: Mutex<Option<(std::time::Instant, HashMap<u32, (u32, u32)>)>> = Mutex::new(None);

/// 按 MIB_IFROW 的 DWORD 偏移读字段，避免 Rust 结构体对齐与实际 Windows 布局不一致。
fn dword_at(buf: &[u8], off: usize) -> u32 {
    u32::from_ne_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

/// 网络速率（下载 B/s, 上传 B/s）。过滤 loopback 与未启用网卡；首次调用返回 0。
/// 用 GetIfEntry 逐接口读取，避开 GetIfTable 在 Windows 11 上返回扩展行布局的兼容问题。
pub fn net_rates() -> (u64, u64) {
    unsafe {
        let mut count = 0u32;
        if GetNumberOfInterfaces(&mut count) != 0 || count == 0 || count > 4096 {
            return (0, 0);
        }
        let mut cur: HashMap<u32, (u32, u32)> = HashMap::new();
        for index in 1..=count {
            // MIB_IFROW 当前布局含 bDescr[256]，给足 2048 字节；API 按 dwIndex 选择接口
            let mut row = vec![0u8; 2048];
            row[512..516].copy_from_slice(&index.to_ne_bytes());
            let rc = GetIfEntry(row.as_mut_ptr() as *mut c_void);
            if rc != 0 {
                continue;
            }
            let if_type = dword_at(&row, 516);
            // GetIfEntry 返回 INTERNAL_IF_OPER_STATUS，枚举值与公开 IF_OPER_STATUS 不同；
            // 未启用接口计数不变，无需过滤 oper_status，只排除软件 loopback。
            if if_type != 24 {
                cur.insert(index, (dword_at(&row, 552), dword_at(&row, 576)));
            }
        }
        let now = std::time::Instant::now();
        let mut prev = NET_PREV.lock().unwrap_or_else(|e| e.into_inner());
        let (down, up) = match prev.as_ref() {
            Some((t, p)) => {
                let secs = now.duration_since(*t).as_secs_f64().max(0.001);
                let mut d = 0u64;
                let mut u = 0u64;
                for (idx, &(ci, co)) in &cur {
                    if let Some(&(pi, po)) = p.get(idx) {
                        // 32 位计数器回绕：用 wrapping_sub 还原正增量
                        d += ci.wrapping_sub(pi) as u64;
                        u += co.wrapping_sub(po) as u64;
                    }
                }
                ((d as f64 / secs) as u64, (u as f64 / secs) as u64)
            }
            None => (0, 0),
        };
        *prev = Some((now, cur));
        (down, up)
    }
}

/// CPU 占用率 0.0–1.0（GetSystemTimes 双采样差值）
pub fn cpu_usage() -> f64 {
    unsafe {
        let mut idle = FileTimeT::default();
        let mut kern = FileTimeT::default();
        let mut user = FileTimeT::default();
        if GetSystemTimes(&mut idle, &mut kern, &mut user) == 0 {
            return -1.0;
        }
        let (i, k, u) = (idle.u64(), kern.u64(), user.u64());
        let mut g = CPU_PREV.lock().unwrap_or_else(|e| e.into_inner());
        let r = match *g {
            Some((pi, pk, pu)) => {
                let di = i.saturating_sub(pi);
                let dt = (k.saturating_add(u)).saturating_sub(pk + pu);
                if dt == 0 { 0.0 } else { 1.0 - (di as f64 / dt as f64) }
            }
            None => 0.0,
        };
        *g = Some((i, k, u));
        r.clamp(0.0, 1.0)
    }
}

/// 路径所在卷的容量：(总容量, 可用容量) 字节。
/// 用 GetDiskFreeSpaceExW 而不是 GetDiskFreeSpaceW：前者返回 64 位、支持 >2TB 卷与 UNC。
pub fn disk_free(path: &std::path::Path) -> Option<(u64, u64)> {
    unsafe {
        // 取盘符根（"E:\\"）：API 要求目录路径，子目录同样接受，用根更稳
        let root = path.components().next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .filter(|s| s.len() >= 2)
            .unwrap_or_else(|| "C:\\".to_string());
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let mut free_to_caller: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        if GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_to_caller, &mut total, &mut total_free) == 0 {
            return None;
        }
        Some((total, free_to_caller))
    }
}

/// (总内存, 可用内存) 字节
pub fn memory() -> Option<(u64, u64)> {
    unsafe {
        let mut m = MemoryStatusEx { dw_length: std::mem::size_of::<MemoryStatusEx>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m) == 0 { return None; }
        Some((m.ull_total_phys, m.ull_avail_phys))
    }
}

/// (百分比, 是否插电, 是否充电中)；台式机无电池返回 None
pub fn battery() -> Option<(u8, bool, bool)> {
    unsafe {
        let mut s = SystemPowerStatus::default();
        if GetSystemPowerStatus(&mut s) == 0 { return None; }
        if s.battery_life_percent == 255 { return None; }
        Some((
            s.battery_life_percent,
            s.ac_line_status == 1,
            (s.battery_flag & 0x08) == 0x08, // bit3 = charging
        ))
    }
}
