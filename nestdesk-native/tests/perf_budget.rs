use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Serialize)]
struct FrameMetric {
    frame: u32,
    cpu_ms: f32,
    damage_pixels: u64,
    full: bool,
}

#[test]
fn software_raster_budget_is_generous_for_ci() {
    let frame_count = 40u32;
    let started = Instant::now();
    let mut checksum = 0u64;

    for frame in 0..frame_count {
        let mut pixmap = tiny_skia::Pixmap::new(640, 360).expect("allocate pixmap");
        pixmap.fill(tiny_skia::Color::from_rgba8(
            18 + (frame % 32) as u8,
            24,
            38,
            255,
        ));

        let rect = tiny_skia::Rect::from_xywh(12.0, 12.0, 180.0, 96.0).expect("valid rect");
        let paint = tiny_skia::Paint::default();
        pixmap.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);

        let pixels = pixmap.pixels();
        checksum = checksum.wrapping_add(u64::from(pixels[0].red()));
        checksum ^= u64::from(pixels[pixels.len() - 1].blue());
    }

    let elapsed = started.elapsed();
    assert_ne!(checksum, 0, "render workload must touch pixel data");
    assert!(
        elapsed < Duration::from_secs(10),
        "software raster budget exceeded: {frame_count} frames took {elapsed:?}; limit=10s"
    );
}

#[test]
fn metrics_serialization_budget_is_generous_for_ci() {
    let metrics: Vec<FrameMetric> = (0..2_000)
        .map(|frame| FrameMetric {
            frame,
            cpu_ms: 0.25 + (frame % 17) as f32 * 0.05,
            damage_pixels: 640 * 360,
            full: frame % 30 == 0,
        })
        .collect();

    let started = Instant::now();
    let encoded = serde_json::to_vec(&metrics).expect("serialize metrics");
    let elapsed = started.elapsed();

    assert!(
        encoded.len() > 100_000,
        "serialization workload was too small"
    );
    assert!(
        elapsed < Duration::from_secs(3),
        "metrics serialization budget exceeded: {} bytes took {elapsed:?}; limit=3s",
        encoded.len()
    );
}
