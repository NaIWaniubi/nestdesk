//! CPU liquid-glass layer. Input and output are premultiplied RGBA, matching
//! DIB/WIC/WGC. The source is never mutated; the rounded card clips the result.

use tiny_skia::{
    Color, FillRule, GradientStop, Paint, PathBuilder, Pixmap, PixmapMut, Point, RadialGradient,
    SpreadMode, Transform,
};

use crate::app::{CardRect, GlassSettings};
use crate::render::primitives::{blur, rrect};
use crate::render::theme::Palette;

pub struct GlassCard {
    pub pixels: Pixmap,
    pub x: i32,
    pub y: i32,
}

/// Blur `src` once and composite a single card. Kept as the standalone entry
/// point for tests and callers that do not maintain a renderer-level cache.
pub fn glass_layer(
    src: &Pixmap,
    rect: CardRect,
    radius: f32,
    settings: &GlassSettings,
    palette: &Palette,
    pointer: Option<(f32, f32)>,
) -> Pixmap {
    let mut base = src.clone();
    if settings.enabled && settings.blur_radius > 0.0 {
        blur(&mut base, settings.blur_radius);
    }
    glass_layer_preblurred(&base, rect, radius, settings, palette, pointer)
}

/// Composite a card from an already-blurred backdrop into a full-size pixmap.
pub fn glass_layer_preblurred(
    base: &Pixmap,
    rect: CardRect,
    radius: f32,
    settings: &GlassSettings,
    palette: &Palette,
    pointer: Option<(f32, f32)>,
) -> Pixmap {
    let card = glass_card(base, rect, radius, settings, palette, pointer);
    let mut layer =
        Pixmap::new(base.width(), base.height()).unwrap_or_else(|| Pixmap::new(1, 1).unwrap());
    layer.draw_pixmap(
        card.x,
        card.y,
        card.pixels.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    layer
}

/// Composite only the card rectangle. The renderer caches one blurred backdrop
/// per generation and draws these small cards directly, avoiding six full-screen
/// allocations and clips per frame.
#[allow(unreachable_code)]
pub fn glass_card(
    base: &Pixmap,
    rect: CardRect,
    radius: f32,
    settings: &GlassSettings,
    palette: &Palette,
    pointer: Option<(f32, f32)>,
) -> GlassCard {
    let left = rect.x.floor().max(0.0) as i32;
    let top = rect.y.floor().max(0.0) as i32;
    let right = (rect.x + rect.width)
        .ceil()
        .min(base.width() as f32)
        .max(0.0) as i32;
    let bottom = (rect.y + rect.height)
        .ceil()
        .min(base.height() as f32)
        .max(0.0) as i32;
    let width = (right - left).max(0) as u32;
    let height = (bottom - top).max(0) as u32;
    if width == 0 || height == 0 {
        return GlassCard {
            pixels: Pixmap::new(1, 1).unwrap_or_else(|| Pixmap::new(1, 1).unwrap()),
            x: left,
            y: top,
        };
    }

    let mut layer = Pixmap::new(width, height).unwrap_or_else(|| Pixmap::new(1, 1).unwrap());
    {
        let mut pm = PixmapMut::from_bytes(layer.data_mut(), width, height).unwrap();
        let transform = Transform::from_translate(-(left as f32), -(top as f32));
        let local_rect = CardRect {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
        };
        let Some(path) = rrect(0.0, 0.0, width as f32, height as f32, radius) else {
            return GlassCard {
                pixels: layer,
                x: left,
                y: top,
            };
        };
        pm.draw_pixmap(
            0,
            0,
            base.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            transform,
            None,
        );

        let mut tint = Paint::default();
        tint.set_color_rgba8(
            palette.card.0,
            palette.card.1,
            palette.card.2,
            palette.card.3.max(settings.tint_alpha),
        );
        tint.anti_alias = true;
        pm.fill_path(&path, &tint, FillRule::Winding, Transform::identity(), None);

        if settings.refraction && palette.liquid {
            let edge = rgba_alpha(palette.glow, 0.18);
            let mut rim = Paint::default();
            rim.set_color_rgba8(edge.0, edge.1, edge.2, edge.3);
            rim.anti_alias = true;
            let stroke = tiny_skia::Stroke {
                width: 2.0,
                ..Default::default()
            };
            pm.stroke_path(&path, &rim, &stroke, Transform::identity(), None);
        }

        let mut bevel = Paint::default();
        bevel.set_color_rgba8(
            palette.rim_top.0,
            palette.rim_top.1,
            palette.rim_top.2,
            (palette.rim_top.3 as f32 * 0.34) as u8,
        );
        bevel.anti_alias = true;
        let inset = rrect(
            1.0,
            1.0,
            (width as f32 - 2.0).max(0.0),
            (height as f32 - 2.0).max(0.0),
            (radius - 1.0).max(0.0),
        )
        .unwrap();
        let stroke = tiny_skia::Stroke {
            width: 1.0,
            ..Default::default()
        };
        pm.stroke_path(&inset, &bevel, &stroke, Transform::identity(), None);

        if let Some((px, py)) = pointer {
            let px = px - left as f32;
            let py = py - top as f32;
            if point_in_card(px, py, local_rect, radius) {
                let Some(highlight) = RadialGradient::new(
                    Point::from_xy(px, py),
                    0.0,
                    Point::from_xy(px, py),
                    (width as f32 * 0.62).max(24.0),
                    vec![
                        GradientStop::new(0.0, color_alpha(palette.glow, 0.38)),
                        GradientStop::new(1.0, color_alpha(palette.glow, 0.0)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) else {
                    return GlassCard {
                        pixels: layer,
                        x: left,
                        y: top,
                    };
                };
                let mut hp = Paint::default();
                hp.shader = highlight;
                hp.anti_alias = true;
                pm.fill_path(&path, &hp, FillRule::Winding, Transform::identity(), None);
            }
        }

        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        if settings.enabled && palette.noise > 0.0 {
            let mut noise = Paint::default();
            noise.set_color_rgba8(255, 255, 255, (palette.noise * 255.0 * 0.08) as u8);
            let step = 4.0f32;
            let mut ny = 2.0;
            while ny < height as f32 - 1.0 {
                let mut nx = 2.0;
                while nx < width as f32 - 1.0 {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    if state & 7 == 0 && point_in_card(nx, ny, local_rect, radius) {
                        if let Some(dot) = PathBuilder::from_circle(nx, ny, 0.45) {
                            pm.fill_path(
                                &dot,
                                &noise,
                                FillRule::Winding,
                                Transform::identity(),
                                None,
                            );
                        }
                    }
                    nx += step;
                }
                ny += step;
            }
        }

        let mut mask_pm = Pixmap::new(width, height).unwrap();
        {
            let mut mask_pm_mut = PixmapMut::from_bytes(mask_pm.data_mut(), width, height).unwrap();
            let mut mask = Paint::default();
            mask.set_color_rgba8(255, 255, 255, 255);
            mask.anti_alias = true;
            mask_pm_mut.fill_path(&path, &mask, FillRule::Winding, Transform::identity(), None);
        }
        for (pixel, mask) in layer
            .data_mut()
            .chunks_exact_mut(4)
            .zip(mask_pm.data().chunks_exact(4))
        {
            let coverage = mask[3] as u16;
            if coverage == 0 {
                pixel.fill(0);
            } else if coverage < 255 {
                for channel in pixel {
                    *channel = ((*channel as u16 * coverage + 127) / 255) as u8;
                }
            }
        }
        return GlassCard {
            pixels: layer,
            x: left,
            y: top,
        };
    }
    unreachable!("glass_card composite block always returns")
}

fn point_in_card(x: f32, y: f32, rect: CardRect, radius: f32) -> bool {
    let r = radius.max(0.0).min(rect.width * 0.5).min(rect.height * 0.5);
    if x < rect.x || y < rect.y || x > rect.x + rect.width || y > rect.y + rect.height {
        return false;
    }
    let qx = if x < rect.x + r {
        rect.x + r - x
    } else if x > rect.x + rect.width - r {
        x - (rect.x + rect.width - r)
    } else {
        0.0
    };
    let qy = if y < rect.y + r {
        rect.y + r - y
    } else if y > rect.y + rect.height - r {
        y - (rect.y + rect.height - r)
    } else {
        0.0
    };
    qx * qx + qy * qy <= r * r
}

fn rgba_alpha(c: (u8, u8, u8, u8), factor: f32) -> (u8, u8, u8, u8) {
    (c.0, c.1, c.2, (c.3 as f32 * factor).min(255.0) as u8)
}

fn color_alpha(c: (u8, u8, u8, u8), alpha: f32) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, (c.3 as f32 * alpha).min(255.0) as u8)
}
