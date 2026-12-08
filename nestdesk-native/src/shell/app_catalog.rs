// shell/app_catalog.rs — AppsFolder 应用目录、图标与运行窗口。
use std::ffi::c_void;
use std::sync::Arc;
use tiny_skia::Pixmap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW,
    ReleaseDC, SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    FOLDERID_AppsFolder, IShellFolder, SHGetDesktopFolder, SHGetKnownFolderPath,
    SHGetNameFromIDList, SHParseDisplayName, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GetIconInfo, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, ICONINFO,
};

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub name: String,
    pub spec: String,
    pub icon: Option<Arc<Pixmap>>,
}

#[derive(Clone, Debug)]
pub struct AppWindow {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
}

pub fn refresh() -> Result<Vec<AppEntry>, String> {
    unsafe {
        // Shell AppsFolder APIs require MTA. cached() runs this on a short-lived
        // worker so the UI thread stays STA for WIC wallpaper decoding.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let desktop = SHGetDesktopFolder().map_err(|e| e.to_string())?;
        let path = SHGetKnownFolderPath(&FOLDERID_AppsFolder, Default::default(), None)
            .map_err(|e| format!("SHGetKnownFolderPath: {}", e))?;
        let mut pidl = std::ptr::null_mut();
        let hr = SHParseDisplayName(path, None, &mut pidl, 0, None);
        CoTaskMemFree(Some(path.0 as *const c_void));
        if hr.is_err() {
            return Err(format!("SHParseDisplayName: {:?}", hr));
        }
        let folder: IShellFolder = match desktop.BindToObject(pidl, None) {
            Ok(f) => f,
            Err(e) => {
                CoTaskMemFree(Some(pidl as *const c_void));
                return Err(e.to_string());
            }
        };
        CoTaskMemFree(Some(pidl as *const c_void));
        let mut enum_id = None;
        if folder
            .EnumObjects(
                None,
                (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32,
                &mut enum_id,
            )
            .is_err()
        {
            return Err("EnumObjects failed".into());
        }
        let enum_id = enum_id.ok_or("EnumObjects returned null")?;
        let mut out = Vec::new();
        loop {
            let mut item = [std::ptr::null_mut()];
            let mut fetched = 0u32;
            if enum_id.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let id = item[0];
            let name = idl_to_string(id, SIGDN_NORMALDISPLAY).unwrap_or_default();
            let spec = idl_to_string(id, SIGDN_DESKTOPABSOLUTEPARSING).unwrap_or_default();
            let icon = idl_to_icon(id);
            if !name.is_empty() && !spec.is_empty() {
                out.push(AppEntry {
                    name,
                    spec,
                    icon: icon.map(Arc::new),
                });
            }
            CoTaskMemFree(Some(id as *const c_void));
            if out.len() >= 4096 {
                break;
            }
        }
        Ok(out)
    }
}

unsafe fn idl_to_string(
    id: *mut windows::Win32::UI::Shell::Common::ITEMIDLIST,
    sigdn: windows::Win32::UI::Shell::SIGDN,
) -> Option<String> {
    let p = SHGetNameFromIDList(id as *const _, sigdn).ok()?;
    if p.is_null() {
        return None;
    }
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}

unsafe fn idl_to_icon(id: *mut windows::Win32::UI::Shell::Common::ITEMIDLIST) -> Option<Pixmap> {
    let mut info = windows::Win32::UI::Shell::SHFILEINFOW::default();
    let ok = windows::Win32::UI::Shell::SHGetFileInfoW(
        PCWSTR(id as *const u16),
        Default::default(),
        Some(&mut info),
        std::mem::size_of::<windows::Win32::UI::Shell::SHFILEINFOW>() as u32,
        windows::Win32::UI::Shell::SHGFI_PIDL
            | windows::Win32::UI::Shell::SHGFI_ICON
            | windows::Win32::UI::Shell::SHGFI_SMALLICON,
    );
    if ok == 0 || info.hIcon.0.is_null() {
        return None;
    }
    let pm = hicon_to_pixmap(info.hIcon);
    let _ = DestroyIcon(info.hIcon);
    pm
}

unsafe fn hicon_to_pixmap(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Pixmap> {
    let mut ii = ICONINFO::default();
    GetIconInfo(icon, &mut ii).ok()?;
    let mut bm = BITMAP::default();
    if GetObjectW(
        ii.hbmColor,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    ) == 0
    {
        let _ = DeleteObject(ii.hbmColor);
        let _ = DeleteObject(ii.hbmMask);
        return None;
    }
    let w = bm.bmWidth.max(1);
    let h = bm.bmHeight.max(1);
    let dc = GetDC(None);
    let mem = CreateCompatibleDC(dc);
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let dib = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    let old = SelectObject(mem, dib);
    let src = CreateCompatibleDC(dc);
    let old_src = SelectObject(src, ii.hbmColor);
    let _ = windows::Win32::Graphics::Gdi::BitBlt(
        mem,
        0,
        0,
        w,
        h,
        src,
        0,
        0,
        windows::Win32::Graphics::Gdi::SRCCOPY,
    );
    SelectObject(src, old_src);
    let _ = DeleteDC(src);
    let mut out = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        mem,
        dib,
        0,
        h as u32,
        Some(out.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    SelectObject(mem, old);
    let _ = DeleteObject(dib);
    let _ = DeleteDC(mem);
    ReleaseDC(None, dc);
    let _ = DeleteObject(ii.hbmColor);
    let _ = DeleteObject(ii.hbmMask);
    if lines == 0 {
        return None;
    }
    for px in out.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Pixmap::from_vec(out, tiny_skia::IntSize::from_wh(w as u32, h as u32)?)
}

pub fn app_windows() -> Vec<AppWindow> {
    let mut out = Vec::new();
    unsafe extern "system" fn cb(hwnd: HWND, l: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let len = GetWindowTextLengthW(hwnd);
                if len > 0 {
                    let mut buf = vec![0u16; len as usize + 1];
                    let n = GetWindowTextW(hwnd, &mut buf);
                    if n > 0 {
                        let title = String::from_utf16_lossy(&buf[..n as usize]);
                        let list = &mut *(l.0 as *mut Vec<AppWindow>);
                        list.push(AppWindow {
                            hwnd: hwnd.0 as isize,
                            title,
                            pid,
                        });
                    }
                }
            }
            BOOL(1)
        }
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

pub fn cached() -> Vec<AppEntry> {
    thread_local! {
        static APPS: std::cell::RefCell<Option<Vec<AppEntry>>> = const { std::cell::RefCell::new(None) };
    }
    APPS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.is_none() {
            let apps = std::thread::Builder::new()
                .name("apps-folder-enum".into())
                .spawn(refresh)
                .ok()
                .and_then(|handle| handle.join().ok())
                .and_then(|result| result.ok())
                .unwrap_or_default();
            *cache = Some(apps);
        }
        cache.clone().unwrap_or_default()
    })
}
