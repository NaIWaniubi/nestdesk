//! Card geometry, legacy migration, hit-testing and monitor clamping.

use std::collections::{BTreeMap, HashMap};

use crate::app::{CardLayout, CardRect, NativeLayout, NativeSettings, SurfaceId};
use crate::messages::WindowPlacement;

pub const DEFAULT_DESKTOP_WIDTH: u32 = 1280;
pub const DEFAULT_DESKTOP_HEIGHT: u32 = 800;
pub const DOCK_HEIGHT: u32 = 40;
const MIN_VISIBLE: i32 = 40;

#[derive(Clone, Debug, serde::Serialize, PartialEq, Eq)]
pub struct MonitorSnapshot {
    pub device: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

fn card(x: f32, y: f32, width: f32, height: f32, z: u32) -> CardLayout {
    CardLayout {
        rect: CardRect {
            x,
            y,
            width,
            height,
        },
        z,
    }
}

/// The frozen six-card DIP layout from S2.1.
pub fn default_cards() -> BTreeMap<SurfaceId, CardLayout> {
    BTreeMap::from([
        (SurfaceId::Shelf, card(60.0, 60.0, 360.0, 520.0, 10)),
        (SurfaceId::Clock, card(440.0, 60.0, 220.0, 150.0, 5)),
        (SurfaceId::Sysmon, card(440.0, 230.0, 300.0, 220.0, 4)),
        (SurfaceId::Note, card(440.0, 470.0, 260.0, 240.0, 3)),
        (SurfaceId::Todo, card(760.0, 60.0, 260.0, 260.0, 6)),
        (SurfaceId::Radar, card(760.0, 340.0, 300.0, 220.0, 2)),
    ])
}

fn default_desktop() -> WindowPlacement {
    WindowPlacement {
        x: 0,
        y: 0,
        width: DEFAULT_DESKTOP_WIDTH,
        height: DEFAULT_DESKTOP_HEIGHT,
    }
}

fn dock_for(desktop: WindowPlacement) -> WindowPlacement {
    WindowPlacement {
        x: desktop.x,
        y: desktop.y.saturating_add(desktop.height as i32),
        width: desktop.width,
        height: DOCK_HEIGHT,
    }
}

/// Migrate v0.9 per-window physical geometry into one desktop window.
///
/// v0.9 has no DPI metadata in `layout.json`, so migration uses the only
/// lossless available assumption: 96-DPI physical pixels equal DIPs. The
/// legacy surface positions become card coordinates relative to the legacy
/// bounding-box origin; the origin becomes the native desktop placement.
/// Missing or malformed entries fall back to the frozen default card.
pub fn migrate_legacy_layout(
    legacy: &HashMap<String, WindowPlacement>,
    _native: &NativeSettings,
) -> NativeLayout {
    let defaults = default_cards();
    let known = [
        ("shelf", SurfaceId::Shelf),
        ("clock", SurfaceId::Clock),
        ("sysmon", SurfaceId::Sysmon),
        ("note", SurfaceId::Note),
        ("todo", SurfaceId::Todo),
        ("radar", SurfaceId::Radar),
    ];

    let valid: Vec<(SurfaceId, WindowPlacement)> = known
        .iter()
        .filter_map(|(name, surface)| {
            legacy
                .get(*name)
                .copied()
                .filter(|p| p.width > 0 && p.height > 0 && p.x > -30_000 && p.y > -30_000)
                .map(|p| (*surface, p))
        })
        .collect();

    if valid.is_empty() {
        let desktop = default_desktop();
        return NativeLayout {
            schema_version: 2,
            dock: dock_for(desktop),
            desktop,
            cards: defaults,
            monitor_by_surface: BTreeMap::new(),
        };
    }

    let min_x = valid.iter().map(|(_, p)| p.x).min().unwrap_or(0);
    let min_y = valid.iter().map(|(_, p)| p.y).min().unwrap_or(0);
    let max_right = valid
        .iter()
        .map(|(_, p)| p.x.saturating_add(p.width as i32))
        .max()
        .unwrap_or(min_x);
    let max_bottom = valid
        .iter()
        .map(|(_, p)| p.y.saturating_add(p.height as i32))
        .max()
        .unwrap_or(min_y);

    let mut cards = defaults;
    for (surface, placement) in valid {
        cards.insert(
            surface,
            card(
                (placement.x - min_x) as f32,
                (placement.y - min_y) as f32,
                placement.width as f32,
                placement.height as f32,
                cards[&surface].z,
            ),
        );
    }

    let desktop = WindowPlacement {
        x: min_x,
        y: min_y,
        width: (max_right - min_x).max(1) as u32,
        height: (max_bottom - min_y).max(1) as u32,
    };

    NativeLayout {
        schema_version: 2,
        dock: dock_for(desktop),
        desktop,
        cards,
        monitor_by_surface: BTreeMap::new(),
    }
}

/// Return the topmost card containing `point`.
pub fn hit_test(layout: &NativeLayout, point: (f32, f32)) -> Option<SurfaceId> {
    layout
        .cards
        .iter()
        .filter(|(_, card)| point_in_rect(point, card.rect))
        .max_by(|(_, left), (_, right)| left.z.cmp(&right.z))
        .map(|(surface, _)| *surface)
}

pub fn point_in_rect(point: (f32, f32), rect: CardRect) -> bool {
    rect.width > 0.0
        && rect.height > 0.0
        && point.0 >= rect.x
        && point.0 < rect.x + rect.width
        && point.1 >= rect.y
        && point.1 < rect.y + rect.height
}

/// Clamp a card so at least 40×40 DIPs remain visible inside `bounds`.
pub fn clamp_card_to_bounds(mut rect: CardRect, bounds: CardRect) -> CardRect {
    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return rect;
    }

    rect.width = rect.width.clamp(1.0, bounds.width);
    rect.height = rect.height.clamp(1.0, bounds.height);

    let max_x = (bounds.width - rect.width).max(0.0);
    let max_y = (bounds.height - rect.height).max(0.0);
    let visible_w = (rect.x + rect.width).min(bounds.width) - rect.x.max(0.0);
    let visible_h = (rect.y + rect.height).min(bounds.height) - rect.y.max(0.0);

    if visible_w < MIN_VISIBLE as f32 || visible_h < MIN_VISIBLE as f32 {
        rect.x = 20.0_f32.min(max_x);
        rect.y = 20.0_f32.min(max_y);
    } else {
        rect.x = rect.x.clamp(0.0, max_x);
        rect.y = rect.y.clamp(0.0, max_y);
    }
    rect
}

#[cfg(windows)]
mod monitors {
    use std::ffi::c_void;

    use super::{clamp_card_to_bounds, CardRect, WindowPlacement, MIN_VISIBLE};

    type HDC = *mut c_void;
    type HMONITOR = *mut c_void;
    type BOOL = i32;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(super) struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MONITORINFO {
        cb_size: u32,
        rc_monitor: RECT,
        rc_work: RECT,
        dw_flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MONITORINFOEXW {
        base: MONITORINFO,
        sz_device: [u16; 32],
    }

    #[derive(Clone, Debug)]
    pub(super) struct MonitorArea {
        pub(super) rect: RECT,
        pub device: String,
    }

    #[allow(clashing_extern_declarations)]
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            hdc: HDC,
            clip: *const RECT,
            callback: Option<unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, isize) -> BOOL>,
            data: isize,
        ) -> BOOL;
        fn GetMonitorInfoW(monitor: HMONITOR, info: *mut MONITORINFOEXW) -> BOOL;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    unsafe extern "system" fn enum_proc(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: isize,
    ) -> BOOL {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.base.cb_size = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let len = info
                .sz_device
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.sz_device.len());
            let device = String::from_utf16_lossy(&info.sz_device[..len]);
            let areas = &mut *(data as *mut Vec<MonitorArea>);
            areas.push(MonitorArea {
                rect: info.base.rc_work,
                device,
            });
        }
        1
    }

    pub(super) fn monitor_areas() -> Vec<MonitorArea> {
        let mut areas = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_proc),
                &mut areas as *mut Vec<MonitorArea> as isize,
            );
        }
        if areas.is_empty() {
            // Virtual-screen fallback for headless/test environments.
            let x = unsafe { GetSystemMetrics(76) }; // SM_XVIRTUALSCREEN
            let y = unsafe { GetSystemMetrics(77) }; // SM_YVIRTUALSCREEN
            let width = unsafe { GetSystemMetrics(78) }; // SM_CXVIRTUALSCREEN
            let height = unsafe { GetSystemMetrics(79) }; // SM_CYVIRTUALSCREEN
            if width > 0 && height > 0 {
                areas.push(MonitorArea {
                    rect: RECT {
                        left: x,
                        top: y,
                        right: x + width,
                        bottom: y + height,
                    },
                    device: "virtual".to_string(),
                });
            }
        }
        areas
    }

    fn placement_rect(placement: WindowPlacement) -> RECT {
        RECT {
            left: placement.x,
            top: placement.y,
            right: placement.x.saturating_add(placement.width as i32),
            bottom: placement.y.saturating_add(placement.height as i32),
        }
    }

    fn intersection(left: RECT, right: RECT) -> (i32, i32) {
        (
            left.right.min(right.right) - left.left.max(right.left),
            left.bottom.min(right.bottom) - left.top.max(right.top),
        )
    }

    fn clamp_placement(mut placement: WindowPlacement, areas: &[MonitorArea]) -> WindowPlacement {
        if areas.is_empty() {
            return placement;
        }
        let rect = placement_rect(placement);
        let visible = areas.iter().any(|area| {
            let (w, h) = intersection(rect, area.rect);
            w >= MIN_VISIBLE && h >= MIN_VISIBLE
        });
        if visible && placement.x > -30_000 && placement.y > -30_000 {
            return placement;
        }

        let area = &areas[0];
        let width = (area.rect.right - area.rect.left).max(1) as u32;
        let height = (area.rect.bottom - area.rect.top).max(1) as u32;
        placement.x = area.rect.left + 40;
        placement.y = area.rect.top + 60;
        placement.width = placement.width.clamp(120, width);
        placement.height = placement.height.clamp(80, height);
        placement
    }

    pub(super) fn monitor_snapshot() -> Vec<super::MonitorSnapshot> {
        monitor_areas()
            .into_iter()
            .map(|area| super::MonitorSnapshot {
                device: area.device,
                x: area.rect.left,
                y: area.rect.top,
                width: (area.rect.right - area.rect.left).max(0) as u32,
                height: (area.rect.bottom - area.rect.top).max(0) as u32,
            })
            .collect()
    }

    pub(super) fn clamp_layout(layout: &mut crate::app::NativeLayout) {
        let areas = monitor_areas();
        if areas.is_empty() {
            return;
        }

        layout.desktop = clamp_placement(layout.desktop, &areas);
        layout.dock = clamp_placement(layout.dock, &areas);

        let bounds = CardRect {
            x: 0.0,
            y: 0.0,
            width: layout.desktop.width as f32,
            height: layout.desktop.height as f32,
        };
        for (surface, card) in layout.cards.iter_mut() {
            card.rect = clamp_card_to_bounds(card.rect, bounds);
            let center_x = layout.desktop.x as f32 + card.rect.x + card.rect.width * 0.5;
            let center_y = layout.desktop.y as f32 + card.rect.y + card.rect.height * 0.5;
            let monitor = areas
                .iter()
                .max_by_key(|area| {
                    let (w, h) = intersection(
                        RECT {
                            left: center_x as i32,
                            top: center_y as i32,
                            right: center_x as i32 + 1,
                            bottom: center_y as i32 + 1,
                        },
                        area.rect,
                    );
                    w.max(0) * h.max(0)
                })
                .map(|area| area.device.clone())
                .unwrap_or_else(|| "unknown".to_string());
            layout.monitor_by_surface.insert(*surface, monitor);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn areas() -> Vec<MonitorArea> {
            vec![
                MonitorArea {
                    rect: RECT {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1040,
                    },
                    device: "primary".into(),
                },
                MonitorArea {
                    rect: RECT {
                        left: -1280,
                        top: 0,
                        right: 0,
                        bottom: 1024,
                    },
                    device: "secondary".into(),
                },
            ]
        }

        #[test]
        fn offscreen_placement_recovers_to_primary_work_area() {
            let placement = clamp_placement(
                WindowPlacement {
                    x: -5000,
                    y: -5000,
                    width: 800,
                    height: 600,
                },
                &areas(),
            );
            assert_eq!(placement.x, 40);
            assert_eq!(placement.y, 60);
            assert_eq!(placement.width, 800);
            assert_eq!(placement.height, 600);
        }

        #[test]
        fn visible_negative_coordinates_on_secondary_monitor_are_preserved() {
            let placement = WindowPlacement {
                x: -1200,
                y: 100,
                width: 400,
                height: 300,
            };
            assert_eq!(clamp_placement(placement, &areas()), placement);
        }
    }
}

/// Clamp window/card geometry to real monitor work areas.
#[cfg(windows)]
pub fn clamp_to_monitors(layout: &mut NativeLayout) {
    monitors::clamp_layout(layout);
}

#[cfg(windows)]
pub fn monitor_snapshot() -> Vec<MonitorSnapshot> {
    monitors::monitor_snapshot()
}

/// Non-Windows fallback: clamp cards to the desktop client bounds.
#[cfg(not(windows))]
pub fn clamp_to_monitors(layout: &mut NativeLayout) {
    let bounds = CardRect {
        x: 0.0,
        y: 0.0,
        width: layout.desktop.width as f32,
        height: layout.desktop.height as f32,
    };
    for card in layout.cards.values_mut() {
        card.rect = clamp_card_to_bounds(card.rect, bounds);
    }
}

#[cfg(not(windows))]
pub fn monitor_snapshot() -> Vec<MonitorSnapshot> {
    Vec::new()
}
