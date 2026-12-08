// shell/dock.rs — Dock Lite 模型：cosine 放大、running dots、命中测试。
use super::app_catalog::{AppEntry, AppWindow};
use crate::app::CardRect;
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone, Debug)]
pub struct DockItem {
    pub key: String,
    pub name: String,
    pub launch: String,
    pub icon: Option<Arc<Pixmap>>,
    pub running: bool,
}

#[derive(Clone, Debug)]
pub struct DockModel {
    pub items: Vec<DockItem>,
    pub hovered: Option<usize>,
    pub scales: Vec<f32>,
    pub magnify: f32,
}

impl DockModel {
    pub fn from_apps(apps: &[AppEntry], pinned: &[String]) -> Self {
        let mut items: Vec<DockItem> = pinned
            .iter()
            .filter_map(|key| {
                apps.iter()
                    .find(|a| &a.spec == key || &a.name == key)
                    .map(|a| DockItem {
                        key: a.spec.clone(),
                        name: a.name.clone(),
                        launch: a.spec.clone(),
                        icon: a.icon.clone(),
                        running: false,
                    })
            })
            .collect();
        if items.is_empty() {
            items = apps
                .iter()
                .take(8)
                .map(|a| DockItem {
                    key: a.spec.clone(),
                    name: a.name.clone(),
                    launch: a.spec.clone(),
                    icon: a.icon.clone(),
                    running: false,
                })
                .collect();
        }
        let scales = vec![1.0; items.len()];
        Self {
            items,
            hovered: None,
            scales,
            magnify: 1.45,
        }
    }
}

pub fn update(model: &mut DockModel, windows: &[AppWindow], _now_ms: u64) {
    for item in model.items.iter_mut() {
        let needle = item.name.to_lowercase();
        item.running = windows.iter().any(|w| {
            let title = w.title.to_lowercase();
            title.contains(&needle)
                || (!needle.is_empty()
                    && title
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|part| part == needle))
        });
    }
    if model.scales.len() != model.items.len() {
        model.scales = vec![1.0; model.items.len()];
    }
    let m = model.magnify.clamp(1.0, 2.5);
    for i in 0..model.items.len() {
        let target = match model.hovered {
            Some(h) => {
                let d = (i as f32 - h as f32).abs();
                if d < 3.0 {
                    1.0 + (m - 1.0) * ((std::f32::consts::PI * d / 3.0).cos() * 0.5 + 0.5)
                } else {
                    1.0
                }
            }
            None => 1.0,
        };
        // 简单指数平滑，避免 hover 时跳变
        model.scales[i] += (target - model.scales[i]) * 0.35;
    }
}

pub fn hit_test(model: &DockModel, rect: CardRect, point: (f32, f32)) -> Option<usize> {
    if point.0 < rect.x
        || point.1 < rect.y
        || point.0 > rect.x + rect.width
        || point.1 > rect.y + rect.height
    {
        return None;
    }
    let n = model.items.len().max(1) as f32;
    let slot = rect.width / n;
    let idx = ((point.0 - rect.x) / slot).floor() as i32;
    if idx >= 0 && (idx as usize) < model.items.len() {
        Some(idx as usize)
    } else {
        None
    }
}
