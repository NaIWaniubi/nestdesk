mod acceptance {
    use crate::app::{AppState, CardRect, GlassSettings, SurfaceId, ThemeId};
    use crate::render::glass::glass_layer;
    use crate::render::primitives::{self, Font, TextRenderer, Ui};
    use crate::render::theme::{palette, THEMES};
    use tiny_skia::{Pixmap, PixmapMut};

    fn premul(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
        [
            ((r as u16 * a as u16 + 127) / 255) as u8,
            ((g as u16 * a as u16 + 127) / 255) as u8,
            ((b as u16 * a as u16 + 127) / 255) as u8,
            a,
        ]
    }

    #[test]
    fn output_channel_swap_is_single_and_non_mutating() {
        let rgba = [0x11, 0x22, 0x33, 0x80, 0x44, 0x55, 0x66, 0xff];
        let mut bgra = rgba;
        crate::render::swap_rb_for_test(&mut bgra);
        assert_eq!(bgra, [0x33, 0x22, 0x11, 0x80, 0x66, 0x55, 0x44, 0xff]);
        assert_eq!(rgba, [0x11, 0x22, 0x33, 0x80, 0x44, 0x55, 0x66, 0xff]);
    }

    #[test]
    fn renderer_keeps_bgra_output_stable_across_identical_frames() {
        use crate::messages::WindowTarget;
        use crate::render::Renderer;
        let state = acceptance_state();
        let mut renderer = Renderer::new(320, 240, 1.0).unwrap();
        let first = renderer
            .render(crate::render::RenderInput {
                state: &state,
                target: WindowTarget::Desktop,
                backdrop: None,
                pointer: None,
                now_ms: 1_000,
            })
            .unwrap();
        assert!(first.full);
        let bgra = renderer.pixels().to_vec();
        let rgba = renderer.working_pixels().to_vec();
        assert_eq!(bgra.len(), rgba.len());
        for (internal, output) in rgba.chunks_exact(4).zip(bgra.chunks_exact(4)) {
            assert_eq!(output, [internal[2], internal[1], internal[0], internal[3]]);
        }
        let second = renderer
            .render(crate::render::RenderInput {
                state: &state,
                target: WindowTarget::Desktop,
                backdrop: None,
                pointer: None,
                now_ms: 1_000,
            })
            .unwrap();
        assert!(!second.full);
        assert_eq!(second.damage.width, 0);
        assert_eq!(renderer.pixels(), bgra);
        assert_eq!(renderer.stats().frames, 1);
        renderer.invalidate_all();
        let third = renderer
            .render(crate::render::RenderInput {
                state: &state,
                target: WindowTarget::Desktop,
                backdrop: None,
                pointer: None,
                now_ms: 3_000,
            })
            .unwrap();
        assert!(third.full);
        assert_eq!(
            renderer.pixels(),
            bgra,
            "forced redraw must not invert channels"
        );
        assert_eq!(renderer.working_pixels(), rgba);
    }

    #[test]
    fn pointer_change_repaints_cards_instead_of_erasing_them() {
        use crate::capture::backdrop::BackdropFrame;
        use crate::messages::{ScreenRect, WindowTarget};
        use crate::render::Renderer;
        let state = acceptance_state();
        let mut backdrop_pm = tiny_skia::Pixmap::new(1920, 1080).unwrap();
        backdrop_pm.fill(tiny_skia::Color::from_rgba8(0x33, 0x66, 0x99, 0xff));
        let frame = BackdropFrame {
            screen_rect: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            pixels: std::sync::Arc::new(backdrop_pm),
            generation: 1,
        };
        let mut renderer = Renderer::new(1920, 1080, 1.0).unwrap();
        renderer
            .render(crate::render::RenderInput {
                state: &state,
                target: WindowTarget::Desktop,
                backdrop: Some(&frame),
                pointer: None,
                now_ms: 1_000,
            })
            .unwrap();
        let before = renderer.pixels().to_vec();
        let glass_builds = renderer.stats().glass_builds;
        let moved = renderer
            .render(crate::render::RenderInput {
                state: &state,
                target: WindowTarget::Desktop,
                backdrop: Some(&frame),
                pointer: Some((500.0, 100.0)),
                now_ms: 1_001,
            })
            .unwrap();
        assert!(moved.full);
        assert_eq!(
            renderer.stats().glass_builds,
            glass_builds,
            "pointer highlight must reuse cached glass layers"
        );
        let after = renderer.pixels();
        assert_ne!(before, after, "pointer highlight must change pixels");
        let card_origin = state.layout.cards[&SurfaceId::Clock].rect;
        let x = (card_origin.x + 20.0) as usize;
        let y = (card_origin.y + 20.0) as usize;
        let off = (y * 1920 + x) * 4;
        assert!(
            after[off + 3] > 0,
            "pointer change must not erase card pixels"
        );
        // Let the pointer leave: a full repaint must restore the exact backing.
        let left = renderer
            .render(crate::render::RenderInput {
                state: &state,
                target: WindowTarget::Desktop,
                backdrop: Some(&frame),
                pointer: None,
                now_ms: 1_002,
            })
            .unwrap();
        assert!(left.full);
        let diffs = before
            .iter()
            .zip(renderer.pixels())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        assert!(diffs.is_empty(), "leaving pointer must restore card backing: {} differing bytes, first={} before={:?} after={:?}",
            diffs.len(), diffs.first().copied().unwrap_or(0),
            before.get(diffs.first().copied().unwrap_or(0)..diffs.first().copied().unwrap_or(0) + 4),
            renderer.pixels().get(diffs.first().copied().unwrap_or(0)..diffs.first().copied().unwrap_or(0) + 4));
    }

    #[test]
    fn glass_cache_reuses_layers_and_invalidates_on_visual_changes() {
        use crate::capture::backdrop::BackdropFrame;
        use crate::messages::{ScreenRect, WindowTarget};
        use crate::render::Renderer;
        let mut state = acceptance_state();
        let mut backdrop_pm = tiny_skia::Pixmap::new(1920, 1080).unwrap();
        backdrop_pm.fill(tiny_skia::Color::from_rgba8(0x33, 0x66, 0x99, 0xff));
        let mut frame = BackdropFrame {
            screen_rect: ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            pixels: std::sync::Arc::new(backdrop_pm),
            generation: 1,
        };
        let mut renderer = Renderer::new(1920, 1080, 1.0).unwrap();
        let render = |renderer: &mut Renderer, state: &AppState, frame: &BackdropFrame| {
            renderer
                .render(crate::render::RenderInput {
                    state,
                    target: WindowTarget::Desktop,
                    backdrop: Some(frame),
                    pointer: None,
                    now_ms: 1_000,
                })
                .unwrap();
        };
        render(&mut renderer, &state, &frame);
        let initial_builds = renderer.stats().glass_builds;
        assert_eq!(initial_builds, 6, "one glass layer per desktop card");

        renderer.invalidate_all();
        render(&mut renderer, &state, &frame);
        assert_eq!(renderer.stats().glass_builds, initial_builds);
        assert_eq!(renderer.stats().glass_cache_hits, initial_builds);

        state
            .layout
            .cards
            .get_mut(&SurfaceId::Clock)
            .unwrap()
            .rect
            .x += 8.0;
        renderer.invalidate_all();
        render(&mut renderer, &state, &frame);
        assert_eq!(renderer.stats().glass_builds, initial_builds + 1);

        state.theme = ThemeId::Aurora;
        renderer.invalidate_all();
        render(&mut renderer, &state, &frame);
        assert_eq!(renderer.stats().glass_builds, initial_builds * 2 + 1);

        frame.generation += 1;
        renderer.invalidate_all();
        render(&mut renderer, &state, &frame);
        assert!(renderer.stats().glass_builds > initial_builds * 2 + 1);
        assert!(renderer.stats().glass_cache_evictions > 0);
    }

    #[test]
    fn scene_key_ignores_tick_and_changes_with_layout() {
        let state = acceptance_state();
        let first =
            crate::render::scene_key_for_test(&state, crate::messages::WindowTarget::Desktop);
        let second =
            crate::render::scene_key_for_test(&state, crate::messages::WindowTarget::Desktop);
        assert_eq!(first, second);
        let mut moved = state.clone();
        moved
            .layout
            .cards
            .get_mut(&SurfaceId::Clock)
            .unwrap()
            .rect
            .x += 4.0;
        assert_ne!(
            first,
            crate::render::scene_key_for_test(&moved, crate::messages::WindowTarget::Desktop)
        );
    }

    fn acceptance_state() -> AppState {
        let root =
            std::env::temp_dir().join(format!("nestdesk-render-acceptance-{}", std::process::id()));
        std::fs::create_dir_all(root.join("desk")).unwrap();
        std::fs::create_dir_all(root.join("inbox")).unwrap();
        let store = crate::store::Store::new(root.clone());
        let mut state = crate::app::AppState::load(
            &store,
            crate::fs_core::Config {
                desktop: root.join("desk"),
                inbox_root: root.join("inbox"),
                journal: root.join("journal.jsonl"),
                groups: None,
            },
        )
        .expect("empty test state");
        state.settings.radar.enabled = false;
        state
    }

    fn linear_channel(value: u8) -> f64 {
        let value = value as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    fn contrast_ratio(foreground: (u8, u8, u8), background: (u8, u8, u8)) -> f64 {
        let luminance = |color: (u8, u8, u8)| {
            0.2126 * linear_channel(color.0)
                + 0.7152 * linear_channel(color.1)
                + 0.0722 * linear_channel(color.2)
        };
        let a = luminance(foreground);
        let b = luminance(background);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn over(foreground: (u8, u8, u8, u8), background: (u8, u8, u8, u8)) -> (u8, u8, u8) {
        let alpha = foreground.3 as f32 / 255.0;
        let background_alpha = background.3 as f32 / 255.0;
        let out_alpha = alpha + background_alpha * (1.0 - alpha);
        let channel = |front: u8, back: u8| {
            let value = (front as f32 * alpha + back as f32 * background_alpha * (1.0 - alpha))
                / out_alpha.max(0.0001);
            value.round().clamp(0.0, 255.0) as u8
        };
        (
            channel(foreground.0, background.0),
            channel(foreground.1, background.1),
            channel(foreground.2, background.2),
        )
    }

    #[test]
    fn eight_themes_meet_body_and_muted_text_contrast_on_standard_card_surface() {
        for theme in THEMES {
            let palette = palette(theme);
            let card = over(palette.card, palette.bg);
            let body = contrast_ratio((palette.text.0, palette.text.1, palette.text.2), card);
            let muted = contrast_ratio((palette.muted.0, palette.muted.1, palette.muted.2), card);
            assert!(body >= 4.5, "{theme:?} body contrast {body:.2}:1 < 4.5:1");
            assert!(
                muted >= 4.5,
                "{theme:?} muted contrast {muted:.2}:1 < 4.5:1"
            );
        }
    }

    #[test]
    fn eight_themes_meet_selected_surface_text_contrast() {
        for theme in THEMES {
            let palette = palette(theme);
            let foreground = crate::render::theme::accent_text(&palette);
            let ratio = contrast_ratio(
                foreground,
                (palette.accent.0, palette.accent.1, palette.accent.2),
            );
            assert!(
                ratio >= 4.5,
                "{theme:?} selected-surface contrast {ratio:.2}:1 < 4.5:1"
            );
        }
    }

    #[test]
    fn eight_themes_are_unique_and_expose_required_roles() {
        assert_eq!(
            THEMES,
            [
                ThemeId::Glass,
                ThemeId::GlassDark,
                ThemeId::Night,
                ThemeId::Aurora,
                ThemeId::Cyber,
                ThemeId::Sunset,
                ThemeId::Contrast,
                ThemeId::Mist
            ]
        );
        for theme in THEMES {
            let p = palette(theme);
            assert!(p.card.3 > 0 && p.accent.3 > 0 && p.border.3 > 0 && p.shelf.3 > 0);
        }
        assert_ne!(
            palette(ThemeId::Glass).text,
            palette(ThemeId::GlassDark).text
        );
    }

    #[test]
    fn rounded_rect_is_finite_and_rejects_degenerate_geometry() {
        assert!(primitives::rrect(0.0, 0.0, 20.0, 10.0, 3.0).is_some());
        assert!(primitives::rrect(0.0, 0.0, 0.0, 10.0, 3.0).is_none());
        assert!(primitives::rrect(f32::NAN, 0.0, 20.0, 10.0, 3.0).is_none());
    }

    #[test]
    fn gdi_text_mask_is_colored_in_rgba_order() {
        let pm = primitives::text_ex(
            "Glass 8",
            Font {
                px: 18,
                weight: 600,
            },
            (0x12, 0x34, 0x56),
        )
        .expect("GDI text rasterization");
        let mut saw_ink = false;
        for px in pm.data().chunks_exact(4) {
            if px[3] == 0 {
                assert_eq!(&px[..3], &[0, 0, 0], "transparent text must be zeroed");
                continue;
            }
            saw_ink = true;
            assert_eq!(px, premul(0x12, 0x34, 0x56, px[3]));
        }
        assert!(saw_ink, "text raster must contain visible glyph coverage");
        assert!(
            primitives::measure(
                "Glass 8",
                Font {
                    px: 18,
                    weight: 600
                }
            )
            .0 > 0
        );
        assert_eq!(
            primitives::measure(
                "",
                Font {
                    px: 18,
                    weight: 600
                }
            ),
            (0, 0)
        );
    }

    #[test]
    fn ui_composites_rgba_premultiplied_colors() {
        let mut pm = Pixmap::new(16, 16).unwrap();
        let mut text = TextRenderer::new();
        {
            let mut rgba = PixmapMut::from_bytes(pm.data_mut(), 16, 16).unwrap();
            let p = palette(ThemeId::GlassDark);
            let mut ui = Ui {
                pm: &mut rgba,
                text: &mut text,
                scale: 1.0,
                palette: &p,
            };
            ui.rrect(2.0, 2.0, 8.0, 8.0, 2.0, (0x11, 0x22, 0x33, 0x80));
            ui.stroke_rrect(1.0, 1.0, 10.0, 10.0, 2.0, 1.0, (0xAA, 0xBB, 0xCC, 0xFF));
            ui.circle(12.0, 12.0, 2.0, (0xDD, 0xEE, 0xFF, 0xFF));
            ui.line(0.0, 15.0, 15.0, 15.0, 1.0, (0x10, 0x20, 0x30, 0xFF));
            ui.text(
                "R",
                1.0,
                1.0,
                Font {
                    px: 10,
                    weight: 400,
                },
                (0x40, 0x50, 0x60),
            );
        }
        let center = &pm.data()[(6 * 16 + 6) as usize * 4..][..4];
        assert_eq!(center, premul(0x11, 0x22, 0x33, 0x80));
        assert!(pm.data().chunks_exact(4).any(|px| px[3] > 0));
    }

    #[test]
    fn glass_preserves_size_and_clips_to_rounded_card() {
        let src = Pixmap::new(80, 50).unwrap();
        let rect = CardRect {
            x: 10.0,
            y: 8.0,
            width: 40.0,
            height: 24.0,
        };
        let settings = GlassSettings {
            enabled: true,
            max_fps: 5,
            blur_radius: 4.0,
            tint_alpha: 90,
            refraction: true,
        };
        let glass = glass_layer(
            &src,
            rect,
            6.0,
            &settings,
            &palette(ThemeId::GlassDark),
            Some((30.0, 20.0)),
        );
        assert_eq!((glass.width(), glass.height()), (80, 50));
        assert_eq!(glass.data()[((49 * 80 + 79) * 4) + 3], 0);
        assert!(glass.data().chunks_exact(4).any(|px| px[3] > 0));
        let off = glass_layer(
            &src,
            rect,
            6.0,
            &settings,
            &palette(ThemeId::GlassDark),
            None,
        );
        assert_eq!(off.width(), 80);
        assert_eq!(off.height(), 50);
        assert_eq!(off.data()[((49 * 80 + 79) * 4) + 3], 0);
        assert!(off.data().chunks_exact(4).any(|px| px[3] > 0));
        let mut disabled = settings.clone();
        disabled.enabled = false;
        let plain = glass_layer(
            &src,
            rect,
            6.0,
            &disabled,
            &palette(ThemeId::Contrast),
            None,
        );
        assert_eq!(plain.data()[((49 * 80 + 79) * 4) + 3], 0);
        assert!(plain.data().chunks_exact(4).any(|px| px[3] > 0));
    }

    #[test]
    fn box_blur_keeps_dimensions_and_averages_alpha() {
        let mut pm = Pixmap::new(5, 5).unwrap();
        for (i, px) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let a = if i == 12 { 255 } else { 0 };
            px.copy_from_slice(&[a, a, a, a]);
        }
        primitives::blur(&mut pm, 1.0);
        assert_eq!((pm.width(), pm.height()), (5, 5));
        let total: u32 = pm.data().chunks_exact(4).map(|px| px[3] as u32).sum();
        assert!(total > 0, "blur must retain some alpha");
        assert!(
            pm.data().chunks_exact(4).any(|px| px[3] > 0 && px[3] < 255),
            "blur must produce partially covered pixels"
        );
    }
}
