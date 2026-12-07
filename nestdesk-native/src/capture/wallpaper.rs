//! Original procedural wallpapers used by the native wallpaper cycler.

use tiny_skia::{
    Color, GradientStop, LinearGradient, Paint, Pixmap, Point, Rect, SpreadMode, Transform,
};

pub const PRESETS: [&str; 4] = ["aurora", "dusk", "mesh", "grid"];
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

pub fn render_preset(name: &str) -> Option<Pixmap> {
    if !PRESETS.contains(&name) {
        return None;
    }
    let mut pixmap = Pixmap::new(WIDTH, HEIGHT)?;
    match name {
        "aurora" => aurora(&mut pixmap),
        "dusk" => dusk(&mut pixmap),
        "mesh" => mesh(&mut pixmap),
        "grid" => grid(&mut pixmap),
        _ => return None,
    }
    Some(pixmap)
}

fn linear(pixmap: &mut Pixmap, from: (f32, f32), to: (f32, f32), stops: Vec<GradientStop>) {
    let gradient = LinearGradient::new(
        Point::from_xy(from.0, from.1),
        Point::from_xy(to.0, to.1),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    let mut paint = Paint::default();
    paint.shader = gradient;
    pixmap.fill_rect(
        Rect::from_xywh(0.0, 0.0, WIDTH as f32, HEIGHT as f32).unwrap(),
        &paint,
        Transform::identity(),
        None,
    );
}

fn stop(offset: f32, rgb: (u8, u8, u8), alpha: u8) -> GradientStop {
    GradientStop::new(offset, Color::from_rgba8(rgb.0, rgb.1, rgb.2, alpha))
}

fn aurora(pixmap: &mut Pixmap) {
    linear(
        pixmap,
        (0.0, 0.0),
        (1280.0, 720.0),
        vec![
            stop(0.0, (5, 12, 32), 255),
            stop(0.48, (10, 37, 58), 255),
            stop(1.0, (3, 8, 22), 255),
        ],
    );
    linear(
        pixmap,
        (80.0, 720.0),
        (1120.0, 40.0),
        vec![
            stop(0.0, (24, 210, 176), 0),
            stop(0.32, (24, 210, 176), 120),
            stop(0.58, (86, 112, 255), 70),
            stop(1.0, (150, 72, 255), 0),
        ],
    );
    linear(
        pixmap,
        (1280.0, 620.0),
        (240.0, 120.0),
        vec![
            stop(0.0, (111, 66, 220), 0),
            stop(0.45, (111, 66, 220), 95),
            stop(1.0, (24, 210, 176), 0),
        ],
    );
}

fn dusk(pixmap: &mut Pixmap) {
    linear(
        pixmap,
        (0.0, 0.0),
        (1280.0, 720.0),
        vec![
            stop(0.0, (35, 17, 58), 255),
            stop(0.42, (111, 45, 83), 255),
            stop(0.72, (219, 111, 73), 255),
            stop(1.0, (24, 20, 48), 255),
        ],
    );
    linear(
        pixmap,
        (0.0, 620.0),
        (1280.0, 80.0),
        vec![
            stop(0.0, (255, 184, 112), 0),
            stop(0.38, (255, 184, 112), 120),
            stop(0.66, (255, 111, 145), 80),
            stop(1.0, (98, 62, 180), 0),
        ],
    );
    linear(
        pixmap,
        (1280.0, 0.0),
        (0.0, 720.0),
        vec![
            stop(0.0, (58, 28, 112), 90),
            stop(0.5, (58, 28, 112), 0),
            stop(1.0, (255, 157, 92), 55),
        ],
    );
}

fn mesh(pixmap: &mut Pixmap) {
    linear(
        pixmap,
        (0.0, 0.0),
        (1280.0, 720.0),
        vec![stop(0.0, (8, 14, 38), 255), stop(1.0, (18, 8, 34), 255)],
    );
    linear(
        pixmap,
        (0.0, 720.0),
        (1280.0, 0.0),
        vec![
            stop(0.0, (0, 198, 190), 0),
            stop(0.34, (0, 198, 190), 135),
            stop(0.62, (0, 198, 190), 0),
        ],
    );
    linear(
        pixmap,
        (1280.0, 720.0),
        (0.0, 0.0),
        vec![
            stop(0.0, (126, 70, 240), 0),
            stop(0.42, (126, 70, 240), 130),
            stop(0.7, (126, 70, 240), 0),
        ],
    );
    linear(
        pixmap,
        (160.0, 0.0),
        (1120.0, 720.0),
        vec![
            stop(0.0, (255, 116, 86), 0),
            stop(0.5, (255, 116, 86), 90),
            stop(1.0, (255, 116, 86), 0),
        ],
    );
}

fn grid(pixmap: &mut Pixmap) {
    linear(
        pixmap,
        (0.0, 0.0),
        (1280.0, 720.0),
        vec![
            stop(0.0, (5, 13, 29), 255),
            stop(0.55, (9, 28, 48), 255),
            stop(1.0, (3, 8, 20), 255),
        ],
    );
    let mut paint = Paint::default();
    paint.set_color_rgba8(74, 176, 214, 34);
    for x in (0..=1280).step_by(64) {
        pixmap.fill_rect(
            Rect::from_xywh(x as f32, 0.0, 1.0, HEIGHT as f32).unwrap(),
            &paint,
            Transform::identity(),
            None,
        );
    }
    for y in (0..=720).step_by(64) {
        pixmap.fill_rect(
            Rect::from_xywh(0.0, y as f32, WIDTH as f32, 1.0).unwrap(),
            &paint,
            Transform::identity(),
            None,
        );
    }
    linear(
        pixmap,
        (0.0, 720.0),
        (1280.0, 0.0),
        vec![
            stop(0.0, (0, 220, 190), 0),
            stop(0.5, (0, 220, 190), 48),
            stop(1.0, (74, 110, 255), 0),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_expected_dimensions_and_visible_pixels() {
        for name in PRESETS {
            let pixmap = render_preset(name).expect("render preset");
            assert_eq!((pixmap.width(), pixmap.height()), (WIDTH, HEIGHT));
            assert!(pixmap.pixels().iter().any(|pixel| pixel.alpha() > 0));
        }
    }

    #[test]
    fn unknown_preset_is_rejected() {
        assert!(render_preset("missing").is_none());
    }
}
