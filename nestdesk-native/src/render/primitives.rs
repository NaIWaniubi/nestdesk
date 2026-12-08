//! Software drawing primitives. Public colors are ordinary sRGB; all in-memory
//! surfaces are premultiplied RGBA. `Renderer` owns the single BGRA export copy.

use std::collections::HashMap;
use std::ffi::c_void;
use tiny_skia::{
    FillRule, Paint, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Rect, Stroke, Transform,
};

use super::theme::Palette;

type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HFONT = *mut c_void;

const ANTIALIASED_QUALITY: u32 = 4;
const DEFAULT_CHARSET: u32 = 1;
const OUT_TT_PRECIS: u32 = 4;
const CLIP_DEFAULT_PRECIS: u32 = 0;
const DEFAULT_PITCH: u32 = 0;
const FF_DONTCARE: u32 = 0;
const TRANSPARENT: i32 = 1;
const DIB_RGB_COLORS: u32 = 0;
const TEXT_PADDING: i32 = 4;
const MEASURE_CACHE_LIMIT: usize = 3_000;
const BITMAP_CACHE_LIMIT: usize = 400;

#[repr(C)]
#[derive(Clone, Copy)]
struct BitmapInfoHeader {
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
struct RgbQuad {
    b: u8,
    g: u8,
    r: u8,
    a: u8,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct BitmapInfo {
    hdr: BitmapInfoHeader,
    colors: [RgbQuad; 1],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Size {
    cx: i32,
    cy: i32,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn DeleteDC(hdc: HDC) -> i32;
    fn CreateDIBSection(
        hdc: HDC,
        bmi: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> HBITMAP;
    fn SelectObject(hdc: HDC, obj: *mut c_void) -> *mut c_void;
    fn DeleteObject(obj: *mut c_void) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escape: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> HFONT;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn TextOutW(hdc: HDC, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    fn GetTextExtentPoint32W(hdc: HDC, text: *const u16, len: i32, size: *mut Size) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Font {
    pub px: i32,
    pub weight: i32,
}

impl Font {
    pub const TITLE: Self = Self {
        px: 26,
        weight: 600,
    };
    pub const BODY: Self = Self {
        px: 14,
        weight: 400,
    };
    pub const SMALL: Self = Self {
        px: 12,
        weight: 400,
    };
    pub const CLOCK: Self = Self {
        px: 44,
        weight: 200,
    };
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    text: String,
    px: i32,
    weight: i32,
    rgb: (u8, u8, u8),
}

pub struct TextRenderer {
    hdc: HDC,
    measurements: std::cell::RefCell<HashMap<CacheKey, (i32, i32)>>,
    bitmaps: HashMap<CacheKey, Pixmap>,
}

impl TextRenderer {
    pub fn new() -> Self {
        Self {
            hdc: unsafe { CreateCompatibleDC(std::ptr::null_mut()) },
            measurements: std::cell::RefCell::new(HashMap::new()),
            bitmaps: HashMap::new(),
        }
    }

    pub fn measure(&self, text: &str, font: Font, scale: f32) -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        let px = physical_px(font.px, scale);
        let key = CacheKey {
            text: text.to_string(),
            px,
            weight: font.weight,
            rgb: (0, 0, 0),
        };
        if let Some(size) = self.measurements.borrow().get(&key) {
            return *size;
        }
        let measured = unsafe {
            let wide = to_wide(text);
            let font = make_font(font.weight, px);
            if font.is_null() {
                return (0, 0);
            }
            let old = SelectObject(self.hdc, font);
            let mut size = Size::default();
            let ok =
                GetTextExtentPoint32W(self.hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut size);
            let result = if ok == 0 { (0, 0) } else { (size.cx, size.cy) };
            SelectObject(self.hdc, old);
            DeleteObject(font);
            result
        };
        let mut cache = self.measurements.borrow_mut();
        if cache.len() >= MEASURE_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, measured);
        measured
    }

    pub fn draw(
        &mut self,
        pm: &mut PixmapMut<'_>,
        text: &str,
        x: f32,
        y: f32,
        font: Font,
        color: (u8, u8, u8),
        scale: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let px = physical_px(font.px, scale);
        let key = CacheKey {
            text: text.to_string(),
            px,
            weight: font.weight,
            rgb: color,
        };
        if !self.bitmaps.contains_key(&key) {
            if self.bitmaps.len() >= BITMAP_CACHE_LIMIT {
                self.bitmaps.clear();
            }
            if let Some(bitmap) = self.rasterize(text, font.weight, px, color) {
                self.bitmaps.insert(key.clone(), bitmap);
            }
        }
        if let Some(bitmap) = self.bitmaps.get(&key) {
            let _ = self.measure(text, font, scale);
            pm.draw_pixmap(
                (x * scale).round() as i32 - TEXT_PADDING,
                (y * scale).round() as i32 - TEXT_PADDING,
                bitmap.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
    }

    fn rasterize(&self, text: &str, weight: i32, px: i32, color: (u8, u8, u8)) -> Option<Pixmap> {
        unsafe {
            let wide = to_wide(text);
            let font = make_font(weight, px);
            if font.is_null() {
                return None;
            }
            let old_font = SelectObject(self.hdc, font);
            let mut measured = Size::default();
            if GetTextExtentPoint32W(
                self.hdc,
                wide.as_ptr(),
                (wide.len() - 1) as i32,
                &mut measured,
            ) == 0
            {
                SelectObject(self.hdc, old_font);
                DeleteObject(font);
                return None;
            }
            let w = measured.cx + TEXT_PADDING * 2;
            let h = measured.cy + TEXT_PADDING * 2;
            let bmi = BitmapInfo {
                hdr: BitmapInfoHeader {
                    bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    bi_width: w,
                    bi_height: -h,
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: 0,
                    bi_size_image: (w * h * 4) as u32,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                colors: [RgbQuad {
                    b: 0,
                    g: 0,
                    r: 0,
                    a: 0,
                }],
            };
            // ppvBits is an output parameter. Never pass an input buffer here.
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                self.hdc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bmp.is_null() || bits.is_null() {
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                SelectObject(self.hdc, old_font);
                DeleteObject(font);
                return None;
            }
            let old_bmp = SelectObject(self.hdc, bmp);
            SetBkMode(self.hdc, TRANSPARENT);
            SetTextColor(self.hdc, 0x00FF_FFFF);
            let bytes = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            for px in bytes.as_chunks_mut::<4>().0 {
                px.fill(0);
            }
            TextOutW(
                self.hdc,
                TEXT_PADDING,
                TEXT_PADDING,
                wide.as_ptr(),
                (wide.len() - 1) as i32,
            );
            SelectObject(self.hdc, old_bmp);
            SelectObject(self.hdc, old_font);
            DeleteObject(font);

            let mut out = vec![0u8; bytes.len()];
            for (src, dst) in bytes.as_chunks::<4>().0.iter().zip(out.chunks_exact_mut(4)) {
                let alpha = src[0].max(src[1]).max(src[2]);
                if alpha == 0 {
                    continue;
                }
                dst[0] = premul(color.0, alpha);
                dst[1] = premul(color.1, alpha);
                dst[2] = premul(color.2, alpha);
                dst[3] = alpha;
            }
            DeleteObject(bmp);
            Pixmap::from_vec(out, tiny_skia::IntSize::from_wh(w as u32, h as u32)?)
        }
    }
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for TextRenderer {
    fn drop(&mut self) {
        unsafe {
            if !self.hdc.is_null() {
                DeleteDC(self.hdc);
            }
        }
    }
}

pub struct Ui<'a, 'b> {
    pub pm: &'a mut PixmapMut<'b>,
    pub text: &'a mut TextRenderer,
    pub scale: f32,
    pub palette: &'a Palette,
}

impl Ui<'_, '_> {
    pub fn text(&mut self, s: &str, x: f32, y: f32, font: Font, color: (u8, u8, u8)) {
        self.text.draw(self.pm, s, x, y, font, color, self.scale);
    }
    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: (u8, u8, u8, u8)) {
        let Some(path) = rrect(x, y, w, h, r) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        self.pm
            .fill_path(&path, &paint, FillRule::Winding, self.transform(), None);
    }
    pub fn stroke_rrect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        color: (u8, u8, u8, u8),
    ) {
        let Some(path) = rrect(x, y, w, h, r) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: (width * self.scale).max(0.1),
            ..Stroke::default()
        };
        self.pm
            .stroke_path(&path, &paint, &stroke, self.transform(), None);
    }
    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, color: (u8, u8, u8, u8)) {
        if radius <= 0.0 || !radius.is_finite() {
            return;
        }
        let Some(path) = PathBuilder::from_circle(cx, cy, radius) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        self.pm
            .fill_path(&path, &paint, FillRule::Winding, self.transform(), None);
    }
    pub fn line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        width: f32,
        color: (u8, u8, u8, u8),
    ) {
        if width <= 0.0 || !width.is_finite() {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        let Some(path) = pb.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: width * self.scale,
            ..Stroke::default()
        };
        self.pm
            .stroke_path(&path, &paint, &stroke, self.transform(), None);
    }
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }
}

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if ![x, y, w, h, r].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 || r < 0.0 {
        return None;
    }
    let r = r.min(w * 0.5).min(h * 0.5);
    if r == 0.0 {
        return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn measure(text: &str, font: Font) -> (i32, i32) {
    TextRenderer::new().measure(text, font, 1.0)
}

pub fn text_ex(text: &str, font: Font, rgb: (u8, u8, u8)) -> Option<Pixmap> {
    if text.is_empty() {
        return None;
    }
    TextRenderer::new().rasterize(text, font.weight, physical_px(font.px, 1.0), rgb)
}

pub fn blur(pm: &mut Pixmap, radius: f32) {
    if !radius.is_finite() || radius <= 0.0 || pm.width() == 0 || pm.height() == 0 {
        return;
    }
    let r = radius.round().clamp(1.0, 48.0) as i32;
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let mut src = pm.data().to_vec();
    let mut tmp = vec![0u8; src.len()];
    // Three box passes approximate a Gaussian in O(w*h), independent of radius.
    for _ in 0..3 {
        box_blur_h(&src, &mut tmp, w, h, r);
        box_blur_v(&tmp, &mut src, w, h, r);
    }
    pm.data_mut().copy_from_slice(&src);
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: i32) {
    let divisor = (2 * r + 1) as u32;
    for y in 0..h {
        let row = y * w;
        let mut sum = [0u32; 4];
        for k in -r..=r {
            let x = k.clamp(0, w as i32 - 1) as usize;
            for c in 0..4 {
                sum[c] += src[(row + x) * 4 + c] as u32;
            }
        }
        for x in 0..w {
            for c in 0..4 {
                dst[(row + x) * 4 + c] = ((sum[c] + divisor / 2) / divisor).min(255) as u8;
            }
            let add = (x as i32 + r + 1).clamp(0, w as i32 - 1) as usize;
            let sub = (x as i32 - r).clamp(0, w as i32 - 1) as usize;
            for c in 0..4 {
                sum[c] = sum[c] + src[(row + add) * 4 + c] as u32 - src[(row + sub) * 4 + c] as u32;
            }
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: i32) {
    let divisor = (2 * r + 1) as u32;
    for x in 0..w {
        let mut sum = [0u32; 4];
        for k in -r..=r {
            let y = k.clamp(0, h as i32 - 1) as usize;
            for c in 0..4 {
                sum[c] += src[(y * w + x) * 4 + c] as u32;
            }
        }
        for y in 0..h {
            for c in 0..4 {
                dst[(y * w + x) * 4 + c] = ((sum[c] + divisor / 2) / divisor).min(255) as u8;
            }
            let add = (y as i32 + r + 1).clamp(0, h as i32 - 1) as usize;
            let sub = (y as i32 - r).clamp(0, h as i32 - 1) as usize;
            for c in 0..4 {
                sum[c] =
                    sum[c] + src[(add * w + x) * 4 + c] as u32 - src[(sub * w + x) * 4 + c] as u32;
            }
        }
    }
}

#[cfg(windows)]
pub fn image_bytes(bytes: &[u8], max_px: u32) -> Option<Pixmap> {
    windows_image::decode(bytes, max_px)
}
#[cfg(not(windows))]
pub fn image_bytes(_bytes: &[u8], _max_px: u32) -> Option<Pixmap> {
    None
}

pub(crate) fn premul(c: u8, a: u8) -> u8 {
    ((c as u16 * a as u16 + 127) / 255) as u8
}
fn physical_px(px: i32, scale: f32) -> i32 {
    ((px.max(1) as f32 * scale.max(0.1)).round().max(1.0)) as i32
}
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
unsafe fn make_font(weight: i32, px: i32) -> HFONT {
    let face: Vec<u16> = "Segoe UI"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    CreateFontW(
        -px,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_TT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        ANTIALIASED_QUALITY,
        DEFAULT_PITCH | FF_DONTCARE,
        face.as_ptr(),
    )
}

#[cfg(windows)]
mod windows_image {
    use super::*;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder, IWICBitmapFrameDecode, IWICBitmapScaler,
        IWICFormatConverter, IWICImagingFactory, WICBitmapDitherTypeNone,
        WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };

    pub(super) fn decode(bytes: &[u8], max_px: u32) -> Option<Pixmap> {
        if bytes.is_empty() || max_px == 0 {
            return None;
        }
        unsafe {
            // STA avoids WIC's persistent MTA decode workers; the shell's
            // first COM initialization is intentionally STA for this reason.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICIMAGING_FACTORY, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = factory.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let decoder: IWICBitmapDecoder = factory
                .CreateDecoderFromStream(&stream, &GUID_EMPTY, WICDecodeMetadataCacheOnLoad)
                .ok()?;
            let frame: IWICBitmapFrameDecode = decoder.GetFrame(0).ok()?;
            let (mut width, mut height) = (0u32, 0u32);
            frame.GetSize(&mut width, &mut height).ok()?;
            if width == 0 || height == 0 {
                return None;
            }
            let target = (width.max(height) as f64 / max_px.max(1) as f64).max(1.0);
            if target > 1.0 {
                width = ((width as f64 / target).floor().max(1.0)) as u32;
                height = ((height as f64 / target).floor().max(1.0)) as u32;
            }
            let converter: IWICFormatConverter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let scaler: IWICBitmapScaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&converter, width, height, WICBitmapInterpolationModeFant)
                .ok()?;
            let stride = width.checked_mul(4)?;
            let mut out = vec![0u8; stride.checked_mul(height)? as usize];
            scaler.CopyPixels(std::ptr::null(), stride, &mut out).ok()?;
            for px in out.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            Pixmap::from_vec(out, tiny_skia::IntSize::from_wh(width, height)?)
        }
    }

    const CLSID_WICIMAGING_FACTORY: windows::core::GUID =
        windows::core::GUID::from_u128(0xcacaf262_9370_4715_95da_ac009d87ceeb);
    const GUID_EMPTY: windows::core::GUID = windows::core::GUID::from_u128(0);
}
