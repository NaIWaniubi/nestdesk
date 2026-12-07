// native_window.rs — S2.0 Win32 layered window + tiny-skia software renderer.
// 不隐藏任务栏、不接管 Explorer；WS_EX_NOACTIVATE + HWND_BOTTOM，只在内容变化时重绘。
use std::ffi::c_void;
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, PixmapMut, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform};
use crate::text::{TextRenderer, TextStyle};

macro_rules! L {
    ($s:literal) => {{
        let mut v: Vec<u16> = $s.encode_utf16().collect();
        v.push(0);
        v
    }};
}

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HBRUSH = *mut c_void;
type HCURSOR = *mut c_void;

const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SW_SHOWNOACTIVATE: i32 = 4;
const HWND_BOTTOM: HWND = 1usize as HWND;
const GWLP_USERDATA: i32 = -21;
const WM_NCCREATE: u32 = 0x0081;
const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_KEYDOWN: u32 = 0x0100;
const WM_TIMER: u32 = 0x0113;
const WM_DPICHANGED: u32 = 0x02E0;
const VK_ESCAPE: usize = 0x1B;
const ULW_ALPHA: u32 = 2;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;
const DIB_RGB_COLORS: u32 = 0;
const TIMER_REPIN: usize = 1;
const TIMER_MS: u32 = 2000;

#[repr(C)]
#[derive(Clone, Copy)]
struct POINT { x: i32, y: i32 }
#[repr(C)]
#[derive(Clone, Copy)]
struct SIZE { cx: i32, cy: i32 }
#[repr(C)]
#[derive(Clone, Copy)]
struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
#[derive(Clone, Copy)]
struct MSG {
    hwnd: HWND, message: u32, wparam: usize, lparam: isize,
    time: u32, pt: POINT, l_private: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct BLENDFUNCTION { blend_op: u8, blend_flags: u8, source_constant_alpha: u8, alpha_format: u8 }
#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFOHEADER {
    bi_size: u32, bi_width: i32, bi_height: i32, bi_planes: u16, bi_bit_count: u16,
    bi_compression: u32, bi_size_image: u32, bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32, bi_clr_used: u32, bi_clr_important: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct RGBQUAD { rgb_blue: u8, rgb_green: u8, rgb_red: u8, rgb_reserved: u8 }
#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFO { bmi_header: BITMAPINFOHEADER, bmi_colors: [RGBQUAD; 1] }
#[repr(C)]
struct WNDCLASSW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>,
    cb_cls_extra: i32, cb_wnd_extra: i32, h_instance: HINSTANCE,
    h_icon: HCURSOR, h_cursor: HCURSOR, hbr_background: HBRUSH,
    lpsz_menu_name: *const u16, lpsz_class_name: *const u16,
}
#[repr(C)]
struct CREATESTRUCTW {
    lp_create_params: *mut c_void, h_instance: HINSTANCE, h_menu: *mut c_void,
    hwnd_parent: HWND, cy: i32, cx: i32, y: i32, x: i32, style: u32,
    lpsz_name: *const u16, lpsz_class: *const u16, dw_ex_style: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetModuleHandleW(module: *const u16) -> HINSTANCE;
    fn SetProcessDpiAwarenessContext(ctx: *mut c_void) -> i32;
    fn GetDpiForSystem() -> u32;
    fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: *mut c_void,
        instance: HINSTANCE, param: *mut c_void) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> isize;
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn PostQuitMessage(code: i32);
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetWindowLongPtrW(hwnd: HWND, idx: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, idx: i32, value: isize) -> isize;
    fn SetTimer(hwnd: HWND, id: usize, ms: u32, cb: Option<unsafe extern "system" fn(HWND, u32, usize, u32)>) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> i32;
    fn LoadCursorW(instance: HINSTANCE, id: *const u16) -> HCURSOR;
    fn UpdateLayeredWindow(hwnd: HWND, dst: HDC, dst_pt: *const POINT, size: *const SIZE,
        src: HDC, src_pt: *const POINT, color_key: u32, blend: *const BLENDFUNCTION, flags: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn CreateDIBSection(hdc: HDC, bmi: *const BITMAPINFO, usage: u32, bits: *mut *mut c_void,
        section: *mut c_void, offset: u32) -> HBITMAP;
    fn SelectObject(hdc: HDC, obj: *mut c_void) -> *mut c_void;
    fn DeleteObject(obj: *mut c_void) -> i32;
}

pub struct NativeWindow {
    hwnd: HWND,
    instance: HINSTANCE,
    mem_dc: HDC,
    bitmap: HBITMAP,
    text: TextRenderer,
    bits: *mut u8,
    width: i32,
    height: i32,
    scale: f32,
}

impl NativeWindow {
    /// 离屏渲染验收：不创建窗口，输出 renderer 的精确 RGBA 像素
    pub fn render_preview_png(path: &str, scale: f32) -> Result<(), String> {
        let w = (860.0 * scale).round() as u32;
        let h = (500.0 * scale).round() as u32;
        let mut pixmap = Pixmap::new(w, h).ok_or("Pixmap::new failed")?;
        let mut text = TextRenderer::new();
        {
            let mut pm = PixmapMut::from_bytes(pixmap.data_mut(), w, h).ok_or("PixmapMut::from_bytes failed")?;
            draw_first_frame(&mut pm, scale, &mut text);
        }
        pixmap.save_png(path).map_err(|e| format!("save_png failed: {}", e))
    }

    pub fn new() -> Result<Self, String> {
        unsafe {
            // PER_MONITOR_AWARE_V2：不同显示器使用各自 DPI，不再由系统位图缩放
            SetProcessDpiAwarenessContext(-4isize as *mut c_void);
            let scale = (GetDpiForSystem().max(96) as f32) / 96.0;
            let class_name: Vec<u16> = "NestDeskNativeWindow".encode_utf16().chain(std::iter::once(0)).collect();
            let instance = GetModuleHandleW(std::ptr::null());
            if instance.is_null() { return Err("GetModuleHandleW failed".into()); }
            let wc = WNDCLASSW {
                style: 0,
                lpfn_wnd_proc: Some(wnd_proc),
                cb_cls_extra: 0, cb_wnd_extra: 0, h_instance: instance,
                h_icon: std::ptr::null_mut(), h_cursor: LoadCursorW(instance, 32512usize as *const u16),
                hbr_background: std::ptr::null_mut(), lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            if RegisterClassW(&wc) == 0 { return Err(format!("RegisterClassW failed: {}", std::io::Error::last_os_error())); }

            // 布局以 860×500 DIP 为设计坐标，提交物理像素
            let width = (860.0 * scale).round() as i32;
            let height = (500.0 * scale).round() as i32;
            let mut app = Self {
                hwnd: std::ptr::null_mut(), instance, mem_dc: std::ptr::null_mut(), bitmap: std::ptr::null_mut(),
                text: TextRenderer::new(), bits: std::ptr::null_mut(), width, height, scale,
            };
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                L!("NestDesk Native").as_ptr(),
                WS_POPUP,
                (120.0 * scale).round() as i32, (80.0 * scale).round() as i32, width, height,
                std::ptr::null_mut(), std::ptr::null_mut(),
                instance, &mut app as *mut Self as *mut c_void,
            );
            if hwnd.is_null() { return Err(format!("CreateWindowExW failed: {}", std::io::Error::last_os_error())); }
            app.hwnd = hwnd;
            app.init_surface()?;
            app.render()?;
            Ok(app)
        }
    }

    unsafe fn init_surface(&mut self) -> Result<(), String> {
        let bmi = BITMAPINFO {
            bmi_header: BITMAPINFOHEADER {
                bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                bi_width: self.width, bi_height: -self.height, bi_planes: 1, bi_bit_count: 32,
                bi_compression: 0, bi_size_image: (self.width * self.height * 4) as u32,
                bi_x_pels_per_meter: 0, bi_y_pels_per_meter: 0, bi_clr_used: 0, bi_clr_important: 0,
            },
            bmi_colors: [RGBQUAD { rgb_blue: 0, rgb_green: 0, rgb_red: 0, rgb_reserved: 0 }],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(std::ptr::null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() { return Err(format!("CreateDIBSection failed: {}", std::io::Error::last_os_error())); }
        if bits.is_null() { return Err("CreateDIBSection returned null bits".into()); }
        self.bitmap = bmp;
        self.bits = bits as *mut u8;
        self.mem_dc = CreateCompatibleDC(std::ptr::null_mut());
        if self.mem_dc.is_null() { return Err("CreateCompatibleDC failed".into()); }
        SelectObject(self.mem_dc, bmp);
        Ok(())
    }

    pub fn run(mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            SetTimer(self.hwnd, TIMER_REPIN, TIMER_MS, None);
            let mut msg = MSG {
                hwnd: std::ptr::null_mut(), message: 0, wparam: 0, lparam: 0,
                time: 0, pt: POINT { x: 0, y: 0 }, l_private: 0,
            };
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            self.cleanup();
        }
    }

    unsafe fn render(&mut self) -> Result<(), String> {
        let len = (self.width * self.height * 4) as usize;
        let bytes = std::slice::from_raw_parts_mut(self.bits, len);
        {
            let mut pm = PixmapMut::from_bytes(bytes, self.width as u32, self.height as u32)
                .ok_or("PixmapMut::from_bytes failed")?;
            draw_first_frame(&mut pm, self.scale, &mut self.text);
        }
        // tiny-skia 全程 RGBA；只在提交 DIB 前交换为 BGRA
        swap_rb(bytes);

        let pt_src = POINT { x: 0, y: 0 };
        let size = SIZE { cx: self.width, cy: self.height };
        let blend = BLENDFUNCTION { blend_op: AC_SRC_OVER, blend_flags: 0, source_constant_alpha: 255, alpha_format: AC_SRC_ALPHA };
        let rc = UpdateLayeredWindow(self.hwnd, std::ptr::null_mut(), std::ptr::null(), &size,
            self.mem_dc, &pt_src, 0, &blend, ULW_ALPHA);
        if rc == 0 { return Err(format!("UpdateLayeredWindow failed: {}", std::io::Error::last_os_error())); }
        Ok(())
    }

    unsafe fn repin(&self) {
        if !self.hwnd.is_null() {
            SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    unsafe fn resize_for_dpi(&mut self, scale: f32, suggested: &RECT) -> Result<(), String> {
        let w = (860.0 * scale).round() as i32;
        let h = (500.0 * scale).round() as i32;
        if w == self.width && h == self.height && (scale - self.scale).abs() < 0.001 {
            SetWindowPos(self.hwnd, std::ptr::null_mut(), suggested.left, suggested.top,
                suggested.right - suggested.left, suggested.bottom - suggested.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            return Ok(());
        }
        self.free_surface();
        self.scale = scale; self.width = w; self.height = h;
        self.init_surface()?;
        self.render()?;
        SetWindowPos(self.hwnd, std::ptr::null_mut(), suggested.left, suggested.top,
            suggested.right - suggested.left, suggested.bottom - suggested.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        Ok(())
    }

    unsafe fn free_surface(&mut self) {
        if !self.mem_dc.is_null() { DeleteDC(self.mem_dc); self.mem_dc = std::ptr::null_mut(); }
        if !self.bitmap.is_null() { DeleteObject(self.bitmap); self.bitmap = std::ptr::null_mut(); }
    }

    unsafe fn cleanup(&mut self) {
        if !self.hwnd.is_null() { KillTimer(self.hwnd, TIMER_REPIN); DestroyWindow(self.hwnd); self.hwnd = std::ptr::null_mut(); }
        self.free_surface();
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) { unsafe { self.cleanup(); } }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_NCCREATE => {
            let cs = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lp_create_params as isize);
            1
        }
        WM_CREATE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NativeWindow;
            if !ptr.is_null() { (*ptr).hwnd = hwnd; }
            0
        }
        WM_TIMER => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NativeWindow;
            if !ptr.is_null() && wparam == TIMER_REPIN { (*ptr).repin(); }
            0
        }
        WM_DPICHANGED => {
            let r = &*(lparam as *const RECT);
            let dpi = (wparam & 0xFFFF) as u32;
            let scale = dpi.max(96) as f32 / 96.0;
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NativeWindow;
            if !ptr.is_null() { let _ = (*ptr).resize_for_dpi(scale, r); }
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE => { DestroyWindow(hwnd); 0 }
        WM_CLOSE => { DestroyWindow(hwnd); 0 }
        WM_DESTROY => { PostQuitMessage(0); 0 }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn swap_rb(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) { px.swap(0, 2); }
}

fn rounded_rect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y); pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r); pb.quad_to(x, y, x + r, y);
    pb.close();
}

fn draw_first_frame(pm: &mut PixmapMut<'_>, scale: f32, text: &mut TextRenderer) {
    let ts = Transform::from_scale(scale, scale);
    let wf = 860.0f32; let hf = 500.0f32;
    // 主玻璃板：深蓝渐变 + 1px 亮边
    let mut pb = PathBuilder::new(); rounded_rect(&mut pb, 1.0, 1.0, wf - 2.0, hf - 2.0, 28.0);
    let path = pb.finish().unwrap();
    let shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0), Point::from_xy(wf, hf),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(18, 28, 48, 232)),
            GradientStop::new(0.55, Color::from_rgba8(10, 17, 32, 222)),
            GradientStop::new(1.0, Color::from_rgba8(6, 11, 24, 210)),
        ], SpreadMode::Pad, ts,
    ).unwrap();
    let mut paint = Paint::default(); paint.shader = shader; paint.anti_alias = true;
    pm.fill_path(&path, &paint, FillRule::Winding, ts, None);
    let mut border = Paint::default(); border.set_color_rgba8(170, 215, 255, 80); border.anti_alias = true;
    let border_stroke = Stroke { width: 1.0, ..Stroke::default() };
    pm.stroke_path(&path, &border, &border_stroke, ts, None);

    // 顶部标题区
    text.draw(pm, "NestDesk Native", 46.0, 38.0, TextStyle::TITLE, Color::from_rgba8(242, 246, 255, 255), scale);
    text.draw(pm, "S2.1  ·  tiny-skia 软件渲染  ·  事务内核已接入", 48.0, 80.0, TextStyle::BODY, Color::from_rgba8(157, 183, 212, 255), scale);
    text.draw(pm, "原生单进程 / 真玻璃 / 不碰任务栏", 48.0, 106.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);

    // 左侧：收纳格入口
    let mut pb = PathBuilder::new(); rounded_rect(&mut pb, 28.0, 150.0, 238.0, 258.0, 18.0);
    let shelf = pb.finish().unwrap();
    let mut sp = Paint::default(); sp.set_color_rgba8(255, 255, 255, 16); sp.anti_alias = true;
    pm.fill_path(&shelf, &sp, FillRule::Winding, ts, None);
    let labels = [("图片", "12 项", 0x00B8E6FF), ("文档", "8 项", 0x00C6B4FF), ("安装包", "3 项", 0x00FFD18A), ("其他", "5 项", 0x00A6B3C8)];
    for (i, (name, count, c)) in labels.iter().enumerate() {
        let y = 176.0 + i as f32 * 52.0;
        let mut pb = PathBuilder::new(); rounded_rect(&mut pb, 46.0, y, 202.0, 38.0, 10.0);
        let p = pb.finish().unwrap();
        let mut fill = Paint::default(); fill.set_color_rgba8(255, 255, 255, 22); fill.anti_alias = true;
        pm.fill_path(&p, &fill, FillRule::Winding, ts, None);
        let mut dot = Paint::default(); dot.set_color_rgba8(((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8, 230); dot.anti_alias = true;
        let dot_path = PathBuilder::from_circle(64.0, y + 19.0, 4.0).unwrap();
        pm.fill_path(&dot_path, &dot, FillRule::Winding, ts, None);
        text.draw(pm, name, 80.0, y + 9.0, TextStyle::BODY, Color::from_rgba8(232, 239, 250, 255), scale);
        text.draw(pm, count, 196.0, y + 11.0, TextStyle::SMALL, Color::from_rgba8(140, 166, 199, 255), scale);
    }
    text.draw(pm, "收纳格", 46.0, 128.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);

    // 右侧：系统监控 widget
    for (_i, (x, y, cw, ch, alpha)) in [(290.0f32, 150.0f32, 250.0f32, 118.0f32, 28u8), (558.0, 150.0, 274.0, 118.0, 24), (290.0, 286.0, 542.0, 122.0, 22)].iter().enumerate() {
        let mut pb = PathBuilder::new(); rounded_rect(&mut pb, *x, *y, *cw, *ch, 18.0);
        let p = pb.finish().unwrap();
        let mut fill = Paint::default(); fill.set_color_rgba8(255, 255, 255, *alpha); fill.anti_alias = true;
        pm.fill_path(&p, &fill, FillRule::Winding, ts, None);
        let mut stroke = Paint::default(); stroke.set_color_rgba8(255, 255, 255, 34); stroke.anti_alias = true;
        let stroke_desc = Stroke { width: 1.0, ..Stroke::default() };
        pm.stroke_path(&p, &stroke, &stroke_desc, ts, None);
    }
    // CPU 环
    let mut ring = Paint::default(); ring.set_color_rgba8(80, 220, 255, 220); ring.anti_alias = true;
    let ring_stroke = Stroke { width: 7.0, ..Stroke::default() };
    let circle = PathBuilder::from_circle(342.0, 209.0, 27.0).unwrap();
    pm.stroke_path(&circle, &ring, &ring_stroke, ts, None);
    text.draw(pm, "37%", 318.0, 196.0, TextStyle::BODY, Color::from_rgba8(235, 245, 255, 255), scale);
    text.draw(pm, "CPU", 318.0, 218.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    text.draw(pm, "16 核", 386.0, 176.0, TextStyle::BODY, Color::from_rgba8(235, 245, 255, 255), scale);
    for j in 0..16 {
        let mut bar = Paint::default(); bar.set_color_rgba8(80, 220, 255, 110 + (j as u8 * 6));
        let x1 = 386.0 + (j as f32 % 8.0) * 8.0; let y1 = 232.0 - (j % 5) as f32 * 10.0;
        pm.fill_rect(Rect::from_xywh(x1, y1, 4.0, 12.0 + (j % 4) as f32 * 5.0).unwrap(), &bar, ts, None);
    }
    text.draw(pm, "Ryzen 7 7435H", 386.0, 208.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    // 内存
    text.draw(pm, "内存", 582.0, 174.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    text.draw(pm, "9.2 / 16 GB", 582.0, 198.0, TextStyle::TITLE, Color::from_rgba8(235, 245, 255, 255), scale);
    let mut mb = PathBuilder::new(); rounded_rect(&mut mb, 582.0, 238.0, 226.0, 6.0, 3.0);
    let mbp = mb.finish().unwrap();
    let mut mbg = Paint::default(); mbg.set_color_rgba8(255, 255, 255, 28); pm.fill_path(&mbp, &mbg, FillRule::Winding, ts, None);
    let mut mb2 = PathBuilder::new(); rounded_rect(&mut mb2, 582.0, 238.0, 130.0, 6.0, 3.0);
    let mbp2 = mb2.finish().unwrap();
    let mut mbf = Paint::default(); mbf.set_color_rgba8(170, 140, 255, 230); pm.fill_path(&mbp2, &mbf, FillRule::Winding, ts, None);
    // 网络/磁盘条
    text.draw(pm, "网络", 314.0, 310.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    text.draw(pm, "↓ 1.2 MB/s   ↑ 0.4 MB/s", 314.0, 334.0, TextStyle::BODY, Color::from_rgba8(235, 245, 255, 255), scale);
    text.draw(pm, "磁盘", 314.0, 366.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    text.draw(pm, "E:  128 GB 可用 / 512 GB", 314.0, 390.0, TextStyle::BODY, Color::from_rgba8(235, 245, 255, 255), scale);

    // 顶部青色光晕
    let glow = RadialGradient::new(Point::from_xy(90.0, 35.0), 0.0, Point::from_xy(90.0, 35.0), 150.0,
        vec![GradientStop::new(0.0, Color::from_rgba8(60, 210, 255, 55)), GradientStop::new(1.0, Color::from_rgba8(60, 210, 255, 0))],
        SpreadMode::Pad, ts).unwrap();
    let mut gp = Paint::default(); gp.shader = glow;
    pm.fill_rect(Rect::from_xywh(0.0, 0.0, 280.0, 160.0).unwrap(), &gp, ts, None);
    // 底部状态条
    let mut pb = PathBuilder::new(); rounded_rect(&mut pb, 28.0, 420.0, 804.0, 46.0, 13.0);
    let p = pb.finish().unwrap();
    let mut fp = Paint::default(); fp.set_color_rgba8(0, 0, 0, 48); pm.fill_path(&p, &fp, FillRule::Winding, ts, None);
    let mut dp = Paint::default(); dp.set_color_rgba8(80, 230, 255, 255);
    let status_dot = PathBuilder::from_circle(50.0, 443.0, 3.5).unwrap();
    pm.fill_path(&status_dot, &dp, FillRule::Winding, ts, None);
    text.draw(pm, "文件操作: journal 事务保护", 64.0, 432.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    text.draw(pm, "性能目标: <120MB  ·  <1% 单核  ·  <800ms 启动", 64.0, 450.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
    text.draw(pm, "Esc 关闭", 730.0, 438.0, TextStyle::SMALL, Color::from_rgba8(125, 150, 179, 255), scale);
}

