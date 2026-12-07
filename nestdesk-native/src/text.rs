// text.rs — GDI alpha-mask rasterizer + tiny-skia premultiplied compositor.
// 与 WinMac 的 GDI 后端同源思路（MIT），但缓存键包含颜色/DPI，且全部由 tiny-skia 合成。
use std::collections::HashMap;
use std::ffi::c_void;
use tiny_skia::{Color, Pixmap, PixmapMut, PixmapPaint, Transform};

type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HFONT = *mut c_void;

const ANTIALIASED_QUALITY: u32 = 4;
const DEFAULT_CHARSET: u32 = 1;
const OUT_TT_PRECIS: u32 = 4;
const CLIP_DEFAULT_PRECIS: u32 = 0;
const DEFAULT_PITCH: u32 = 0;
const FF_DONTCARE: u32 = 0;
const OPAQUE: i32 = 2;
const DIB_RGB_COLORS: u32 = 0;
const CACHE_LIMIT: usize = 400;

#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFOHEADER {
    bi_size: u32, bi_width: i32, bi_height: i32, bi_planes: u16, bi_bit_count: u16,
    bi_compression: u32, bi_size_image: u32, bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32, bi_clr_used: u32, bi_clr_important: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct RGBQUAD { b: u8, g: u8, r: u8, a: u8 }
#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFO { hdr: BITMAPINFOHEADER, colors: [RGBQUAD; 1] }
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SIZE { cx: i32, cy: i32 }

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn CreateDIBSection(hdc: HDC, bmi: *const BITMAPINFO, usage: u32, bits: *mut *mut c_void,
        section: *mut c_void, offset: u32) -> HBITMAP;
    fn SelectObject(hdc: HDC, obj: *mut c_void) -> *mut c_void;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn CreateFontW(height: i32, width: i32, escape: i32, orient: i32, weight: i32,
        italic: u32, underline: u32, strikeout: u32, charset: u32, out_precision: u32,
        clip_precision: u32, quality: u32, pitch: u32, face: *const u16) -> HFONT;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetBkColor(hdc: HDC, color: u32) -> u32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn TextOutW(hdc: HDC, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    fn GetTextExtentPoint32W(hdc: HDC, text: *const u16, len: i32, size: *mut SIZE) -> i32;
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub face: &'static str,
    pub px: i32,
    pub weight: i32,
}
impl TextStyle {
    pub const TITLE: Self = Self { face: "Segoe UI Semibold", px: 26, weight: 600 };
    pub const BODY: Self = Self { face: "Segoe UI", px: 14, weight: 400 };
    pub const SMALL: Self = Self { face: "Segoe UI", px: 12, weight: 400 };
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    text: String,
    face: &'static str,
    px: i32,
    weight: i32,
    rgba: [u8; 4],
}

pub struct TextRenderer {
    hdc: HDC,
    cache: HashMap<CacheKey, Pixmap>,
}

impl TextRenderer {
    pub fn new() -> Self {
        Self { hdc: unsafe { CreateCompatibleDC(std::ptr::null_mut()) }, cache: HashMap::new() }
    }

    /// 返回物理像素尺寸（已按 DPI scale 放大）
    pub fn measure(&self, text: &str, style: TextStyle, scale: f32) -> (i32, i32) {
        unsafe {
            let wide = to_wide(text);
            let px = (style.px as f32 * scale).round().max(1.0) as i32;
            let font = make_font(style, px);
            let old = SelectObject(self.hdc, font);
            let mut size = SIZE::default();
            let ok = GetTextExtentPoint32W(self.hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut size);
            SelectObject(self.hdc, old);
            DeleteObject(font);
            if ok == 0 { (0, 0) } else { (size.cx, size.cy) }
        }
    }

    pub fn draw(&mut self, pm: &mut PixmapMut<'_>, text: &str, x: f32, y: f32,
        style: TextStyle, color: Color, scale: f32) {
        if text.is_empty() { return; }
        let rgba = color.to_color_u8();
        let key = CacheKey {
            text: text.to_string(), face: style.face,
            px: (style.px as f32 * scale).round().max(1.0) as i32,
            weight: style.weight, rgba: [rgba.red(), rgba.green(), rgba.blue(), rgba.alpha()],
        };
        if !self.cache.contains_key(&key) {
            if self.cache.len() >= CACHE_LIMIT { self.cache.clear(); }
            if let Some(pix) = self.rasterize(text, style, key.px, rgba) {
                self.cache.insert(key.clone(), pix);
            }
        }
        if let Some(pix) = self.cache.get(&key) {
            let pp = PixmapPaint::default();
            pm.draw_pixmap((x * scale).round() as i32, (y * scale).round() as i32,
                pix.as_ref(), &pp, Transform::identity(), None);
        }
    }

    fn rasterize(&self, text: &str, style: TextStyle, px: i32, color: tiny_skia::ColorU8) -> Option<Pixmap> {
        unsafe {
            let wide = to_wide(text);
            let font = make_font(style, px);
            let old_font = SelectObject(self.hdc, font);
            let mut measured = SIZE::default();
            if GetTextExtentPoint32W(self.hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut measured) == 0 {
                SelectObject(self.hdc, old_font); DeleteObject(font); return None;
            }
            let w = (measured.cx + 8).max(1);
            let h = (measured.cy + 8).max(1);
            let bmi = BITMAPINFO {
                hdr: BITMAPINFOHEADER {
                    bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    bi_width: w, bi_height: -h, bi_planes: 1, bi_bit_count: 32,
                    bi_compression: 0, bi_size_image: (w * h * 4) as u32,
                    bi_x_pels_per_meter: 0, bi_y_pels_per_meter: 0, bi_clr_used: 0, bi_clr_important: 0,
                },
                colors: [RGBQUAD { b: 0, g: 0, r: 0, a: 0 }],
            };
            // ppvBits 是出参：必须传 null，使用 GDI 实际分配的 DIB 内存
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(self.hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bmp.is_null() || bits.is_null() { SelectObject(self.hdc, old_font); DeleteObject(font); return None; }
            let old_bmp = SelectObject(self.hdc, bmp);
            SetBkMode(self.hdc, OPAQUE);
            SetBkColor(self.hdc, 0x0000_0000);
            SetTextColor(self.hdc, 0x00FF_FFFF);
            TextOutW(self.hdc, 4, 4, wide.as_ptr(), (wide.len() - 1) as i32);
            SelectObject(self.hdc, old_bmp);
            SelectObject(self.hdc, old_font);
            DeleteObject(font);
            let bytes = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            // 白字黑底 → 红通道即覆盖率；着色为预乘 RGBA
            let mut out = vec![0u8; bytes.len()];
            for (src, dst) in bytes.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
                let a = src[0].max(src[1]).max(src[2]);
                dst[0] = premul(color.red(), a);
                dst[1] = premul(color.green(), a);
                dst[2] = premul(color.blue(), a);
                dst[3] = a;
            }
            DeleteObject(bmp);
            Pixmap::from_vec(out, tiny_skia::IntSize::from_wh(w as u32, h as u32).unwrap())
        }
    }
}

impl Drop for TextRenderer {
    fn drop(&mut self) { unsafe { if !self.hdc.is_null() { DeleteDC(self.hdc); } } }
}

fn premul(c: u8, a: u8) -> u8 { ((c as u16 * a as u16 + 127) / 255) as u8 }

unsafe fn make_font(style: TextStyle, px: i32) -> HFONT {
    let face: Vec<u16> = style.face.encode_utf16().chain(std::iter::once(0)).collect();
    CreateFontW(-px, 0, 0, 0, style.weight, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS,
        CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH | FF_DONTCARE, face.as_ptr())
}

fn to_wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }
