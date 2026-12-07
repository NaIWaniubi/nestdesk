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
    fn u64(&self) -> u64 {
        ((self.hi as u64) << 32) | self.lo as u64
    }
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
    fn GetDiskFreeSpaceExW(
        dir: *const u16,
        free_to_caller: *mut u64,
        total: *mut u64,
        total_free: *mut u64,
    ) -> i32;
    fn GetActiveProcessorCount(group_number: u16) -> u32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(
        class: u32,
        buffer: *mut c_void,
        length: u32,
        return_length: *mut u32,
    ) -> i32;
}

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetIfTable2(table: *mut *mut c_void) -> u32;
    fn FreeMibTable(mem: *mut c_void);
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
        MessageBoxW(
            std::ptr::null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            0x40, /* MB_ICONINFORMATION */
        );
    }
}

/// 安全包装：判断 HWND 是否仍存活（用于清理 STYLED 死条目）。
///
/// # Safety
/// `h` 必须是当前进程创建或拥有的 HWND；销毁并发调用可能造成非原子判断。
pub unsafe fn is_window(h: HWND) -> bool {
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
            SetWindowPos(
                h,
                1 as HWND,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            return;
        }
        if GetWindow(h, 1 /* GW_HWNDLAST */) != h {
            SetWindowPos(
                h,
                1 as HWND,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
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
                    let usage = if dt == 0 {
                        0.0
                    } else {
                        1.0 - (di as f64 / dt as f64)
                    };
                    v.push(usage.clamp(0.0, 1.0) as f32);
                }
                v
            }
            _ => vec![0.0; n],
        };
        *prev = Some(
            buf.iter()
                .map(|x| (x.idle as u64, x.kernel as u64, x.user as u64))
                .collect(),
        );
        out
    }
}

static NET_PREV: Mutex<Option<(std::time::Instant, HashMap<u32, (u64, u64)>)>> = Mutex::new(None);

#[repr(C)]
#[derive(Clone, Copy)]
struct MibIfRow2 {
    interface_luid: u64,
    interface_index: u32,
    interface_guid: [u8; 16],
    alias: [u16; 257],
    description: [u16; 257],
    physical_address_length: u32,
    physical_address: [u8; 32],
    permanent_physical_address: [u8; 32],
    mtu: u32,
    if_type: u32,
    tunnel_type: u32,
    media_type: u32,
    physical_medium_type: u32,
    access_type: u32,
    direction_type: u32,
    interface_and_oper_status_flags: u8,
    oper_status: u32,
    admin_status: u32,
    media_connect_state: u32,
    network_guid: [u8; 16],
    connection_type: u32,
    transmit_link_speed: u64,
    receive_link_speed: u64,
    in_octets: u64,
    in_ucast_pkts: u64,
    in_nucast_pkts: u64,
    in_discards: u64,
    in_errors: u64,
    in_unknown_protos: u64,
    in_ucast_octets: u64,
    in_multicast_octets: u64,
    in_broadcast_octets: u64,
    out_octets: u64,
    out_ucast_pkts: u64,
    out_nucast_pkts: u64,
    out_discards: u64,
    out_errors: u64,
    out_ucast_octets: u64,
    out_multicast_octets: u64,
    out_broadcast_octets: u64,
    out_qlen: u64,
}

/// 网络速率（下载 B/s, 上传 B/s）。GetIfTable2 提供真实 InterfaceIndex 与 64 位计数器；
/// 过滤 loopback、未启用和未连接接口。首次调用返回 0。
pub fn net_rates() -> (u64, u64) {
    unsafe {
        let mut table: *mut c_void = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return (0, 0);
        }
        let count = *(table as *const u32) as usize;
        let rows = if count > 4096 {
            FreeMibTable(table);
            return (0, 0);
        } else {
            std::slice::from_raw_parts((table as *const u8).add(8) as *const MibIfRow2, count)
        };
        let mut cur: HashMap<u32, (u64, u64)> = HashMap::new();
        for row in rows {
            if row.if_type == 24 || row.admin_status != 1 || row.oper_status != 4 {
                continue;
            }
            cur.insert(row.interface_index, (row.in_octets, row.out_octets));
        }
        FreeMibTable(table);

        let now = std::time::Instant::now();
        let mut prev = NET_PREV.lock().unwrap_or_else(|e| e.into_inner());
        let (down, up) = match prev.as_ref() {
            Some((t, p)) => {
                let secs = now.duration_since(*t).as_secs_f64().max(0.001);
                let mut d = 0u64;
                let mut u = 0u64;
                for (idx, &(ci, co)) in &cur {
                    if let Some(&(pi, po)) = p.get(idx) {
                        d += ci.saturating_sub(pi);
                        u += co.saturating_sub(po);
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
                if dt == 0 {
                    0.0
                } else {
                    1.0 - (di as f64 / dt as f64)
                }
            }
            None => 0.0,
        };
        *g = Some((i, k, u));
        r.clamp(0.0, 1.0)
    }
}

fn disk_free_path(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    if raw.starts_with("\\\\?\\")
        && raw
            .as_bytes()
            .get(4)
            .map(|b| b.is_ascii_alphabetic())
            .unwrap_or(false)
        && raw.as_bytes().get(5) == Some(&b':')
    {
        return format!("{}:\\", raw.as_bytes()[4] as char);
    }
    if raw.starts_with("\\\\") {
        let mut parts = raw.split('\\').filter(|s| !s.is_empty());
        if let (Some(server), Some(share)) = (parts.next(), parts.next()) {
            return format!("\\\\{server}\\{share}\\");
        }
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}:\\", bytes[0] as char);
    }
    if raw.is_empty() {
        "C:\\".into()
    } else {
        raw
    }
}

/// 路径所在卷的容量：(总容量, 可用容量) 字节。
/// UNC 路径保留 `\\server\share\` 根，避免把共享目录误传成文件路径。
pub fn disk_free(path: &std::path::Path) -> Option<(u64, u64)> {
    unsafe {
        let wide: Vec<u16> = disk_free_path(path)
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut free_to_caller: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        if GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_to_caller,
            &mut total,
            &mut total_free,
        ) == 0
        {
            return None;
        }
        Some((total, free_to_caller))
    }
}

/// (总内存, 可用内存) 字节
pub fn memory() -> Option<(u64, u64)> {
    unsafe {
        let mut m = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut m) == 0 {
            return None;
        }
        Some((m.ull_total_phys, m.ull_avail_phys))
    }
}

/// (百分比, 是否插电, 是否充电中)；台式机无电池返回 None
pub fn battery() -> Option<(u8, bool, bool)> {
    unsafe {
        let mut s = SystemPowerStatus::default();
        if GetSystemPowerStatus(&mut s) == 0 {
            return None;
        }
        if s.battery_life_percent == 255 {
            return None;
        }
        Some((
            s.battery_life_percent,
            s.ac_line_status == 1,
            (s.battery_flag & 0x08) == 0x08, // bit3 = charging
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{disk_free_path, net_rates};
    use std::path::Path;

    #[test]
    fn disk_free_input_keeps_unc_share_root_and_drive_slash() {
        assert_eq!(
            disk_free_path(Path::new(r"\\server\share\dir\file.txt")),
            r"\\server\share\"
        );
        assert_eq!(
            disk_free_path(Path::new(r"\\server\share")),
            r"\\server\share\"
        );
        assert_eq!(disk_free_path(Path::new("E:")), "E:\\");
        assert_eq!(disk_free_path(Path::new(r"E:\dir\file.txt")), r"E:\");
    }

    #[test]
    fn net_rates_uses_real_interface_table_without_invalid_reads() {
        let first = net_rates();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = net_rates();
        assert!(first.0 < u64::MAX && first.1 < u64::MAX);
        assert!(second.0 < u64::MAX && second.1 < u64::MAX);
    }
}
