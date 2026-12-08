//! Eight frozen skins, ported from the v0.9 `styles.css` variables.

pub use crate::app::ThemeId;

/// Straight (non-premultiplied) sRGB RGBA. Alpha is retained here so skin
/// opacity can be composed per card instead of through whole-window LWA alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: (u8, u8, u8, u8),
    pub bg_alt: (u8, u8, u8, u8),
    pub card: (u8, u8, u8, u8),
    pub text: (u8, u8, u8, u8),
    pub muted: (u8, u8, u8, u8),
    pub dim: (u8, u8, u8, u8),
    pub accent: (u8, u8, u8, u8),
    pub border: (u8, u8, u8, u8),
    pub shelf: (u8, u8, u8, u8),
    pub bar_bg: (u8, u8, u8, u8),
    pub glow: (u8, u8, u8, u8),
    pub shadow: (u8, u8, u8, u8),
    pub rim_top: (u8, u8, u8, u8),
    pub rim_bottom: (u8, u8, u8, u8),
    pub noise: f32,
    pub liquid: bool,
    pub light: bool,
}

pub const THEMES: [ThemeId; 8] = [
    ThemeId::Glass,
    ThemeId::GlassDark,
    ThemeId::Night,
    ThemeId::Aurora,
    ThemeId::Cyber,
    ThemeId::Sunset,
    ThemeId::Contrast,
    ThemeId::Mist,
];

impl Palette {
    pub fn rgb(rgb: (u8, u8, u8)) -> (u8, u8, u8, u8) {
        (rgb.0, rgb.1, rgb.2, 255)
    }
}

pub fn accent_text(palette: &Palette) -> (u8, u8, u8) {
    readable_text_on((palette.accent.0, palette.accent.1, palette.accent.2))
}

pub fn readable_text_on(color: (u8, u8, u8)) -> (u8, u8, u8) {
    let luminance = |channel: u8| {
        let value = channel as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let light =
        0.2126 * luminance(color.0) + 0.7152 * luminance(color.1) + 0.0722 * luminance(color.2);
    let white_contrast = 1.05 / (light + 0.05);
    let black_contrast = (light + 0.05) / 0.05;
    if white_contrast >= black_contrast {
        (255, 255, 255)
    } else {
        (0, 0, 0)
    }
}

pub fn palette_with_accent(theme: ThemeId, accent: Option<(u8, u8, u8)>) -> Palette {
    let mut palette = palette(theme);
    if let Some((r, g, b)) = accent {
        palette.accent = (r, g, b, 255);
    }
    palette
}

pub fn palette(theme: ThemeId) -> Palette {
    match theme {
        ThemeId::Glass => Palette {
            bg: (238, 248, 255, 219),
            bg_alt: (178, 202, 224, 112),
            card: (255, 255, 255, 96),
            text: (12, 26, 38, 255),
            muted: (61, 82, 102, 255),
            dim: (61, 82, 102, 255),
            accent: (10, 132, 255, 255),
            border: (255, 255, 255, 199),
            shelf: (255, 255, 255, 117),
            bar_bg: (255, 255, 255, 117),
            glow: (255, 255, 255, 235),
            shadow: (20, 40, 60, 70),
            rim_top: (255, 255, 255, 235),
            rim_bottom: (255, 255, 255, 87),
            noise: 0.16,
            liquid: true,
            light: true,
        },
        ThemeId::GlassDark => Palette {
            bg: (96, 160, 210, 87),
            bg_alt: (10, 18, 30, 168),
            card: (12, 20, 32, 132),
            text: (234, 244, 255, 255),
            muted: (157, 180, 204, 255),
            dim: (157, 180, 204, 255),
            accent: (90, 200, 250, 255),
            border: (190, 230, 255, 87),
            shelf: (180, 220, 255, 36),
            bar_bg: (180, 220, 255, 36),
            glow: (120, 200, 255, 191),
            shadow: (0, 0, 0, 100),
            rim_top: (220, 245, 255, 205),
            rim_bottom: (120, 200, 255, 60),
            noise: 0.22,
            liquid: true,
            light: false,
        },
        ThemeId::Night => Palette {
            bg: (15, 20, 40, 224),
            bg_alt: (24, 32, 58, 209),
            card: (24, 32, 58, 205),
            text: (220, 230, 255, 255),
            muted: (142, 163, 214, 255),
            dim: (142, 163, 214, 255),
            accent: (108, 140, 255, 255),
            border: (120, 160, 255, 56),
            shelf: (120, 160, 255, 41),
            bar_bg: (120, 160, 255, 41),
            glow: (120, 160, 255, 90),
            shadow: (0, 0, 0, 95),
            rim_top: (190, 215, 255, 85),
            rim_bottom: (80, 110, 180, 40),
            noise: 0.08,
            liquid: false,
            light: false,
        },
        ThemeId::Aurora => Palette {
            bg: (28, 72, 86, 235),
            bg_alt: (34, 22, 58, 219),
            card: (16, 30, 46, 225),
            text: (230, 255, 251, 255),
            muted: (159, 201, 198, 255),
            dim: (159, 201, 198, 255),
            accent: (77, 227, 193, 255),
            border: (110, 231, 214, 87),
            shelf: (77, 227, 193, 41),
            bar_bg: (77, 227, 193, 41),
            glow: (77, 227, 193, 140),
            shadow: (0, 0, 0, 95),
            rim_top: (150, 255, 235, 100),
            rim_bottom: (150, 130, 255, 50),
            noise: 0.10,
            liquid: false,
            light: false,
        },
        ThemeId::Cyber => Palette {
            bg: (22, 10, 38, 240),
            bg_alt: (10, 20, 44, 235),
            card: (28, 12, 46, 224),
            text: (246, 231, 255, 255),
            muted: (192, 146, 216, 255),
            dim: (192, 146, 216, 255),
            accent: (255, 60, 170, 255),
            border: (255, 60, 172, 97),
            shelf: (255, 60, 172, 41),
            bar_bg: (255, 60, 172, 41),
            glow: (255, 60, 172, 153),
            shadow: (0, 0, 0, 110),
            rim_top: (255, 160, 225, 125),
            rim_bottom: (60, 225, 255, 55),
            noise: 0.07,
            liquid: false,
            light: false,
        },
        ThemeId::Sunset => Palette {
            bg: (48, 22, 26, 230),
            bg_alt: (66, 30, 20, 209),
            card: (58, 28, 24, 220),
            text: (255, 233, 217, 255),
            muted: (201, 143, 111, 255),
            dim: (201, 143, 111, 255),
            accent: (255, 157, 92, 255),
            border: (255, 170, 110, 71),
            shelf: (255, 170, 110, 41),
            bar_bg: (255, 170, 110, 41),
            glow: (255, 170, 110, 90),
            shadow: (0, 0, 0, 100),
            rim_top: (255, 220, 180, 100),
            rim_bottom: (255, 140, 100, 45),
            noise: 0.09,
            liquid: false,
            light: false,
        },
        ThemeId::Contrast => Palette {
            bg: (0, 0, 0, 240),
            bg_alt: (10, 10, 10, 240),
            card: (0, 0, 0, 255),
            text: (255, 255, 255, 255),
            muted: (185, 185, 185, 255),
            dim: (185, 185, 185, 255),
            accent: (255, 212, 0, 255),
            border: (255, 255, 255, 191),
            shelf: (255, 255, 255, 46),
            bar_bg: (255, 255, 255, 46),
            glow: (255, 255, 255, 80),
            shadow: (0, 0, 0, 180),
            rim_top: (255, 255, 255, 255),
            rim_bottom: (255, 255, 255, 120),
            noise: 0.0,
            liquid: false,
            light: false,
        },
        ThemeId::Mist => Palette {
            bg: (225, 233, 240, 224),
            bg_alt: (198, 211, 224, 209),
            card: (225, 233, 240, 195),
            text: (29, 42, 56, 255),
            muted: (75, 93, 110, 255),
            dim: (75, 93, 110, 255),
            accent: (43, 108, 176, 255),
            border: (70, 90, 110, 89),
            shelf: (70, 90, 110, 46),
            bar_bg: (70, 90, 110, 46),
            glow: (255, 255, 255, 125),
            shadow: (35, 55, 75, 65),
            rim_top: (255, 255, 255, 210),
            rim_bottom: (150, 175, 195, 65),
            noise: 0.12,
            liquid: false,
            light: true,
        },
    }
}
