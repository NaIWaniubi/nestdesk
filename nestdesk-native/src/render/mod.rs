//! Native renderer. The working pixmap and all primitives stay premultiplied
//! RGBA. `output` is the sole premultiplied BGRA copy presented to the DIB.

use crate::app::{AppState, CardRect, SurfaceId, ThemeId};
use crate::capture::backdrop::BackdropFrame;
use crate::messages::{DamageRect, WindowTarget};
use crate::render::primitives::{Font, TextRenderer};
use crate::render::theme::{self as skin, Palette};
use std::sync::Arc;

pub mod glass;
pub mod primitives;
pub mod theme;

#[cfg(test)]
mod acceptance;

pub struct Renderer {
    pixmap: tiny_skia::Pixmap,
    output: Vec<u8>,
    scale: f32,
    last_damage: Option<DamageRect>,
    stats: RenderStats,
    text: TextRenderer,
    last_scene: Option<String>,
    last_backdrop: Option<u64>,
    last_pointer: Option<(f32, f32)>,
    last_no_pointer: Option<Box<tiny_skia::Pixmap>>,
    blurred_backdrop: Option<(u64, f32, Arc<tiny_skia::Pixmap>)>,
    glass_cache: std::collections::HashMap<GlassCacheKey, Arc<glass::GlassCard>>,
}

#[derive(Clone, Copy)]
pub struct RenderInput<'a> {
    pub state: &'a AppState,
    pub target: WindowTarget,
    pub backdrop: Option<&'a BackdropFrame>,
    pub pointer: Option<(f32, f32)>,
    pub now_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOutput {
    pub damage: DamageRect,
    pub full: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RenderStats {
    pub frames: u64,
    pub full_frames: u64,
    pub partial_frames: u64,
    pub last_cpu_ms: f32,
    pub cpu_ms_total: f64,
    pub damage_pixels: u64,
    pub glass_builds: u64,
    pub glass_cache_hits: u64,
    pub glass_cache_evictions: u64,
}

const GLASS_CACHE_LIMIT: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GlassCacheKey {
    generation: u64,
    source_width: u32,
    source_height: u32,
    theme: ThemeId,
    rect: [u32; 4],
    radius: u32,
    blur_radius: u32,
    enabled: bool,
    tint_alpha: u8,
    refraction: bool,
}

impl GlassCacheKey {
    fn new(
        generation: u64,
        source_width: u32,
        source_height: u32,
        theme: ThemeId,
        rect: CardRect,
        radius: f32,
        settings: &crate::app::GlassSettings,
    ) -> Self {
        Self {
            generation,
            source_width,
            source_height,
            theme,
            rect: [
                rect.x.to_bits(),
                rect.y.to_bits(),
                rect.width.to_bits(),
                rect.height.to_bits(),
            ],
            radius: radius.to_bits(),
            blur_radius: settings.blur_radius.to_bits(),
            enabled: settings.enabled,
            tint_alpha: settings.tint_alpha,
            refraction: settings.refraction,
        }
    }
}

impl Renderer {
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Self, String> {
        let pixmap = Self::empty_pixmap(width, height)?;
        Self::from_pixmap(pixmap, scale)
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    fn from_pixmap(pixmap: tiny_skia::Pixmap, scale: f32) -> Result<Self, String> {
        let output = vec![0u8; pixmap.data().len()];
        Ok(Self {
            pixmap,
            output,
            scale: sanitize_scale(scale),
            last_damage: None,
            stats: RenderStats::default(),
            text: TextRenderer::new(),
            last_scene: None,
            last_backdrop: None,
            last_pointer: None,
            last_no_pointer: None,
            blurred_backdrop: None,
            glass_cache: std::collections::HashMap::new(),
        })
    }

    fn empty_pixmap(width: u32, height: u32) -> Result<tiny_skia::Pixmap, String> {
        if width == 0 || height == 0 {
            return Err("renderer dimensions must be non-zero".into());
        }
        if width as u64 * height as u64 > (u32::MAX / 4) as u64 {
            return Err("renderer dimensions overflow".into());
        }
        tiny_skia::Pixmap::new(width, height).ok_or_else(|| "Pixmap::new failed".into())
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<(), String> {
        if self.pixmap.width() == width
            && self.pixmap.height() == height
            && (self.scale - sanitize_scale(scale)).abs() < 0.001
        {
            self.invalidate_all();
            return Ok(());
        }
        self.pixmap = Self::empty_pixmap(width, height)?;
        self.output.resize(self.pixmap.data().len(), 0);
        self.scale = sanitize_scale(scale);
        self.text = TextRenderer::new();
        self.last_scene = None;
        self.last_backdrop = None;
        self.last_pointer = None;
        self.last_no_pointer = None;
        self.blurred_backdrop = None;
        self.glass_cache.clear();
        self.invalidate_all();
        Ok(())
    }

    pub fn render(&mut self, input: RenderInput<'_>) -> Result<RenderOutput, String> {
        let start = std::time::Instant::now();
        let scene = scene_key(input.state, input.target, input.now_ms);
        let backdrop = input.backdrop.map(|frame| frame.generation);
        let full = self.last_damage.is_none()
            || self.last_scene.as_deref() != Some(scene.as_str())
            || self.last_backdrop != backdrop
            || self.last_pointer != input.pointer;
        if !full {
            return Ok(RenderOutput {
                damage: empty_damage(),
                full: false,
            });
        }

        let palette = skin::palette_with_accent(input.state.theme, input.state.native.accent);
        let blurred = self.blurred_backdrop(&input);
        if input.pointer.is_none() {
            self.paint_target(input, &palette, blurred.as_deref());
            self.last_no_pointer = Some(Box::new(self.pixmap.clone()));
        } else {
            if let Some(backing) = &self.last_no_pointer {
                self.pixmap.clone_from(backing);
            } else {
                self.paint_target(input, &palette, blurred.as_deref());
                self.last_no_pointer = Some(Box::new(self.pixmap.clone()));
            }
            if input.target == WindowTarget::Desktop {
                let width = self.pixmap.width();
                let height = self.pixmap.height();
                let mut ui = Ui {
                    pm: &mut tiny_skia::PixmapMut::from_bytes(
                        self.pixmap.data_mut(),
                        width,
                        height,
                    )
                    .expect("renderer pixmap allocation is valid"),
                    text: &mut self.text,
                    scale: self.scale,
                    palette: &palette,
                };
                if let Some((px, py)) = input.pointer {
                    ui.circle(
                        px,
                        py,
                        36.0,
                        (palette.glow.0, palette.glow.1, palette.glow.2, 18),
                    );
                }
            }
        }

        self.output.copy_from_slice(self.pixmap.data());
        swap_rb(&mut self.output);
        let width = self.pixmap.width();
        let height = self.pixmap.height();
        let damage = DamageRect {
            x: 0,
            y: 0,
            width,
            height,
        };
        self.last_damage = Some(damage);
        self.stats.frames += 1;
        self.stats.full_frames += 1;
        self.stats.damage_pixels += width as u64 * height as u64;
        self.stats.last_cpu_ms = start.elapsed().as_secs_f32() * 1000.0;
        self.stats.cpu_ms_total += self.stats.last_cpu_ms as f64;
        self.last_scene = Some(scene);
        self.last_backdrop = backdrop;
        self.last_pointer = input.pointer;
        Ok(RenderOutput { damage, full: true })
    }

    fn blurred_backdrop(&mut self, input: &RenderInput<'_>) -> Option<Arc<tiny_skia::Pixmap>> {
        let frame = input.backdrop?;
        let radius = input.state.native.glass.blur_radius;
        if !input.state.native.glass.enabled || radius <= 0.0 {
            return Some(frame.pixels.clone());
        }
        if let Some((generation, cached_radius, pixels)) = &self.blurred_backdrop {
            if *generation == frame.generation && (*cached_radius - radius).abs() < 0.001 {
                return Some(pixels.clone());
            }
        }
        let width = frame.pixels.width();
        let height = frame.pixels.height();
        let pixels = if width >= 8 && height >= 8 {
            let small_width = (width / 4).max(1);
            let small_height = (height / 4).max(1);
            let mut small = tiny_skia::Pixmap::new(small_width, small_height)
                .unwrap_or_else(|| tiny_skia::Pixmap::new(1, 1).unwrap());
            small.draw_pixmap(
                0,
                0,
                frame.pixels.as_ref().as_ref(),
                &tiny_skia::PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                },
                tiny_skia::Transform::from_scale(
                    small_width as f32 / width as f32,
                    small_height as f32 / height as f32,
                ),
                None,
            );
            crate::render::primitives::blur(&mut small, radius * 0.25);
            let mut full = tiny_skia::Pixmap::new(width, height)
                .unwrap_or_else(|| tiny_skia::Pixmap::new(1, 1).unwrap());
            full.draw_pixmap(
                0,
                0,
                small.as_ref(),
                &tiny_skia::PixmapPaint {
                    quality: tiny_skia::FilterQuality::Bilinear,
                    ..Default::default()
                },
                tiny_skia::Transform::from_scale(
                    width as f32 / small_width as f32,
                    height as f32 / small_height as f32,
                ),
                None,
            );
            full
        } else {
            let mut pixels = (*frame.pixels).clone();
            crate::render::primitives::blur(&mut pixels, radius);
            pixels
        };
        let pixels = Arc::new(pixels);
        self.blurred_backdrop = Some((frame.generation, radius, pixels.clone()));
        Some(pixels)
    }

    fn paint_target(
        &mut self,
        input: RenderInput<'_>,
        palette: &Palette,
        blurred: Option<&tiny_skia::Pixmap>,
    ) {
        clear_rgba(&mut self.pixmap);
        match input.target {
            WindowTarget::Desktop => draw_desktop(
                &mut self.pixmap,
                &mut self.text,
                self.scale,
                input.state,
                input.backdrop,
                palette,
                input.pointer,
                input.now_ms,
                blurred,
                &mut self.glass_cache,
                &mut self.stats,
            ),
            WindowTarget::Overlay => {
                let width = self.pixmap.width();
                let height = self.pixmap.height();
                let mut ui = Ui {
                    pm: &mut tiny_skia::PixmapMut::from_bytes(
                        self.pixmap.data_mut(),
                        width,
                        height,
                    )
                    .expect("renderer pixmap allocation is valid"),
                    text: &mut self.text,
                    scale: self.scale,
                    palette,
                };
                crate::overlay_ui::draw_overlay(&mut ui, input.state, palette, input.now_ms);
            }
            WindowTarget::Dock => draw_dock(
                &mut self.pixmap,
                &mut self.text,
                self.scale,
                input.state,
                palette,
            ),
        }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.output
    }
    #[cfg(test)]
    pub fn working_pixels(&self) -> &[u8] {
        self.pixmap.data()
    }
    pub fn invalidate_all(&mut self) {
        self.last_damage = None;
    }
    pub fn stats(&self) -> RenderStats {
        self.stats.clone()
    }
}

use primitives::Ui;

fn fade_palette(palette: &Palette, alpha: f32) -> Palette {
    let fade = |color: (u8, u8, u8, u8)| {
        (
            color.0,
            color.1,
            color.2,
            (color.3 as f32 * alpha.clamp(0.0, 1.0)).round() as u8,
        )
    };
    Palette {
        bg: fade(palette.bg),
        bg_alt: fade(palette.bg_alt),
        card: fade(palette.card),
        text: fade(palette.text),
        muted: fade(palette.muted),
        dim: fade(palette.dim),
        accent: fade(palette.accent),
        border: fade(palette.border),
        shelf: fade(palette.shelf),
        bar_bg: fade(palette.bar_bg),
        glow: fade(palette.glow),
        shadow: fade(palette.shadow),
        rim_top: fade(palette.rim_top),
        rim_bottom: fade(palette.rim_bottom),
        noise: palette.noise,
        liquid: palette.liquid,
        light: palette.light,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_desktop(
    pm: &mut tiny_skia::Pixmap,
    text: &mut TextRenderer,
    scale: f32,
    state: &AppState,
    backdrop: Option<&BackdropFrame>,
    palette: &Palette,
    pointer: Option<(f32, f32)>,
    now_ms: u64,
    blurred: Option<&tiny_skia::Pixmap>,
    glass_cache: &mut std::collections::HashMap<GlassCacheKey, Arc<glass::GlassCard>>,
    stats: &mut RenderStats,
) {
    let width = pm.width();
    let height = pm.height();
    let mut ui = Ui {
        pm: &mut tiny_skia::PixmapMut::from_bytes(pm.data_mut(), width, height)
            .expect("renderer pixmap allocation is valid"),
        text,
        scale,
        palette,
    };
    let glass_source = blurred.or_else(|| backdrop.map(|frame| frame.pixels.as_ref()));
    for (surface, rect) in desktop_cards(state) {
        let alpha = if matches!(surface, SurfaceId::Shelf | SurfaceId::Clock) {
            1.0
        } else {
            state.ui.focus_alpha
        };
        if alpha <= 0.01 {
            continue;
        }
        let card_palette = if alpha >= 0.999 {
            *palette
        } else {
            fade_palette(palette, alpha)
        };
        let layer = if alpha >= 0.999 {
            match (glass_source, backdrop) {
                (Some(base), Some(frame)) => {
                    let key = GlassCacheKey::new(
                        frame.generation,
                        base.width(),
                        base.height(),
                        state.theme,
                        rect,
                        16.0,
                        &state.native.glass,
                    );
                    if let Some(layer) = glass_cache.get(&key) {
                        stats.glass_cache_hits += 1;
                        Some(layer.clone())
                    } else {
                        let layer = Arc::new(glass::glass_card(
                            base,
                            rect,
                            16.0,
                            &state.native.glass,
                            palette,
                            None,
                        ));
                        if glass_cache.len() >= GLASS_CACHE_LIMIT {
                            glass_cache.clear();
                            stats.glass_cache_evictions += 1;
                        }
                        stats.glass_builds += 1;
                        glass_cache.insert(key, layer.clone());
                        Some(layer)
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(layer) = &layer {
            ui.pm.draw_pixmap(
                layer.x,
                layer.y,
                layer.pixels.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                tiny_skia::Transform::identity(),
                None,
            );
        } else {
            ui.rrect(
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                16.0,
                card_palette.card,
            );
        }
        ui.stroke_rrect(
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            16.0,
            1.0,
            card_palette.border,
        );
        match surface {
            SurfaceId::Shelf => crate::ui::shelf::draw_shelf(&mut ui, rect, state, &card_palette),
            _ => crate::ui::widgets::draw_widget_at(
                &mut ui,
                surface,
                rect,
                state,
                &card_palette,
                now_ms,
            ),
        }
    }
    if state.native.focus_mode {
        ui.rrect(24.0, 24.0, 104.0, 30.0, 15.0, palette.accent);
        ui.text(
            "专注模式",
            36.0,
            32.0,
            primitives::Font {
                px: 11,
                weight: 600,
            },
            crate::render::theme::accent_text(palette),
        );
    }
    if let Some((px, py)) = pointer {
        ui.circle(
            px,
            py,
            36.0,
            (palette.glow.0, palette.glow.1, palette.glow.2, 18),
        );
    }
}

fn draw_dock(
    pm: &mut tiny_skia::Pixmap,
    text: &mut TextRenderer,
    scale: f32,
    state: &AppState,
    palette: &Palette,
) {
    let width = pm.width();
    let height = pm.height();
    let mut ui = Ui {
        pm: &mut tiny_skia::PixmapMut::from_bytes(pm.data_mut(), width, height)
            .expect("renderer pixmap allocation is valid"),
        text,
        scale,
        palette,
    };
    ui.rrect(0.0, 0.0, width as f32, height as f32, 20.0, palette.card);
    ui.stroke_rrect(
        0.5,
        0.5,
        width as f32 - 1.0,
        height as f32 - 1.0,
        20.0,
        1.0,
        palette.border,
    );
    let n = state.dock_items.len().max(1) as f32;
    let slot = width as f32 / n;
    let magnify = state.native.dock.magnify.clamp(1.0, 2.5);
    for (index, item) in state.dock_items.iter().enumerate() {
        let distance = state
            .dock_hovered
            .map(|hovered| (index as f32 - hovered as f32).abs())
            .unwrap_or(99.0);
        let scale = if distance < 3.0 {
            1.0 + (magnify - 1.0) * ((std::f32::consts::PI * distance / 3.0).cos() * 0.5 + 0.5)
        } else {
            1.0
        };
        let cx = slot * index as f32 + slot * 0.5;
        let cy = height as f32 * 0.5;
        let radius = (height as f32 * 0.28 * scale).max(7.0);
        let color = palette.accent;
        ui.circle(cx, cy, radius, (color.0, color.1, color.2, 220));
        let ch = item.name.chars().next().unwrap_or('?').to_string();
        ui.text(
            &ch,
            cx - 6.0 * scale,
            cy - 9.0 * scale,
            Font {
                px: (14.0 * scale) as i32,
                weight: 600,
            },
            crate::render::theme::readable_text_on(rgb(color)),
        );
        if item.running {
            ui.circle(cx, cy + radius + 3.0, 2.2, palette.glow);
        }
    }
}

fn rgb(c: (u8, u8, u8, u8)) -> (u8, u8, u8) {
    (c.0, c.1, c.2)
}

fn desktop_cards(state: &AppState) -> Vec<(SurfaceId, CardRect)> {
    let mut cards: Vec<_> = state
        .layout
        .cards
        .iter()
        .map(|(surface, card)| (*surface, card.rect))
        .collect();
    cards.sort_by_key(|(surface, _)| {
        state
            .layout
            .cards
            .get(surface)
            .map(|card| card.z)
            .unwrap_or(0)
    });
    cards
}

fn pixel_beat_frame(route: crate::app::Route, playing: bool, now_ms: u64) -> Option<u64> {
    (route == crate::app::Route::ControlCenter && playing).then_some(now_ms / 120)
}

fn scene_key(state: &AppState, target: WindowTarget, now_ms: u64) -> String {
    use std::fmt::Write;
    let mut key = String::new();
    let _ = write!(
        key,
        "{target:?}:{:?}:{:?}",
        state.theme, state.native.accent
    );
    match target {
        WindowTarget::Desktop => {
            let _ = write!(
                key,
                ":focus={}:{:.3}:cards={:?}",
                state.native.focus_mode, state.ui.focus_alpha, state.layout.cards
            );
            for surface in [
                SurfaceId::Shelf,
                SurfaceId::Clock,
                SurfaceId::Sysmon,
                SurfaceId::Note,
                SurfaceId::Todo,
                SurfaceId::Radar,
            ] {
                let rect = state.layout.cards.get(&surface).map(|card| card.rect);
                let _ = write!(
                    key,
                    "|{surface:?}:{rect:?}:{}",
                    crate::ui::widgets::widget_dirty_key(surface, state, now_ms)
                );
            }
        }
        WindowTarget::Overlay => {
            let _ = write!(
                key,
                ":route={:?}:tab={:?}:text_target={:?}:text={}",
                state.ui.route, state.ui.settings_tab, state.ui.text_target, state.ui.text_buffer
            );
            let _ = write!(
                key,
                ":query={}:selected={}",
                state.ui.search_query, state.ui.selected_search
            );
            for result in &state.ui.search_results {
                let _ = write!(key, "|{result:?}");
            }
            let _ = write!(key, ":cc={:?}", state.ui.control_center);
            if let Some(frame) = pixel_beat_frame(
                state.ui.route,
                state
                    .ui
                    .control_center
                    .media
                    .as_ref()
                    .map(|media| media.playing)
                    .unwrap_or(false),
                now_ms,
            ) {
                let _ = write!(key, ":pixel-beat={frame}");
            }
        }
        WindowTarget::Dock => {
            let _ = write!(key, ":dock={:?}", state.native.dock);
            let _ = write!(key, ":hover={:?}", state.dock_hovered);
            for item in &state.dock_items {
                let _ = write!(key, "|{}:{}", item.name, item.running);
            }
        }
    }
    key
}

fn empty_damage() -> DamageRect {
    DamageRect {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    }
}
fn clear_rgba(pm: &mut tiny_skia::Pixmap) {
    pm.fill(tiny_skia::Color::TRANSPARENT);
}
fn swap_rb(output: &mut [u8]) {
    for px in output.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}
#[cfg(test)]
pub(crate) fn swap_rb_for_test(output: &mut [u8]) {
    swap_rb(output);
}
#[cfg(test)]
pub(crate) fn scene_key_for_test(state: &AppState, target: WindowTarget) -> String {
    scene_key(state, target, 0)
}
fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(0.25, 8.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_zero_size_is_rejected() {
        assert!(Renderer::new(0, 10, 1.0).is_err());
        assert!(Renderer::new(10, 0, 1.0).is_err());
    }

    #[test]
    fn pixel_beat_invalidates_only_during_visible_playback() {
        use crate::app::Route;

        assert_eq!(pixel_beat_frame(Route::ControlCenter, true, 0), Some(0));
        assert_eq!(pixel_beat_frame(Route::ControlCenter, true, 119), Some(0));
        assert_eq!(pixel_beat_frame(Route::ControlCenter, true, 120), Some(1));
        assert_eq!(pixel_beat_frame(Route::ControlCenter, false, 120), None);
        assert_eq!(pixel_beat_frame(Route::Desktop, true, 120), None);
    }
}
