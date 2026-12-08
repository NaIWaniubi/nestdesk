// shell/search.rs — 应用 / 桌面文件 / Nest / 待办 / 雷达与快速动作统一搜索。
use super::app_catalog::AppEntry;
use crate::app::{SearchAction, SearchResult, SearchResultKind, SearchTarget, TodoItem};
use crate::fs_core::{DeskItem, GroupStat};
use crate::radar::FeedItem;

pub struct SearchSources<'a> {
    pub apps: &'a [AppEntry],
    pub files: &'a [DeskItem],
    pub nest: &'a [GroupStat],
    pub todos: &'a [TodoItem],
    pub radar: &'a [FeedItem],
}

const ACTIONS: &[(&str, &str, SearchAction)] = &[
    (
        "收取桌面",
        "动作 · 只读预演后归档",
        SearchAction::CollectDesktop,
    ),
    (
        "撤销上批",
        "动作 · 复原最近一次归档",
        SearchAction::UndoLast,
    ),
    (
        "专注模式",
        "动作 · 只保留收件箱与时钟",
        SearchAction::ToggleFocus,
    ),
    ("切换皮肤", "动作 · 循环八套主题", SearchAction::CycleTheme),
    (
        "切换壁纸",
        "动作 · 系统与原创壁纸",
        SearchAction::CycleWallpaper,
    ),
    (
        "自定义壁纸",
        "动作 · 选择本地图片",
        SearchAction::PickWallpaper,
    ),
    (
        "恢复系统壁纸",
        "动作 · 还原默认来源",
        SearchAction::ResetWallpaper,
    ),
    (
        "打开设置",
        "动作 · 规则、事务与外观",
        SearchAction::OpenSettings,
    ),
    (
        "控制中心",
        "动作 · 音量、亮度与媒体",
        SearchAction::OpenControlCenter,
    ),
    (
        "暂停桌面",
        "动作 · 隐藏或恢复桌面卡片",
        SearchAction::TogglePause,
    ),
];

pub fn search(query: &str, sources: SearchSources<'_>, limit: usize) -> Vec<SearchResult> {
    let q = query.trim().to_lowercase();
    let mut scored: Vec<(i32, SearchResult)> = Vec::new();
    for (title, subtitle, action) in ACTIONS {
        if q.is_empty() {
            scored.push((
                0,
                SearchResult {
                    title: (*title).into(),
                    subtitle: (*subtitle).into(),
                    kind: SearchResultKind::Action,
                    target: SearchTarget::Action(action.clone()),
                },
            ));
        } else if let Some(score) = score(title, &q) {
            scored.push((
                score + 40,
                SearchResult {
                    title: (*title).into(),
                    subtitle: (*subtitle).into(),
                    kind: SearchResultKind::Action,
                    target: SearchTarget::Action(action.clone()),
                },
            ));
        }
    }
    if !q.is_empty() {
        for app in sources.apps {
            if let Some(score) = score(&app.name, &q) {
                scored.push((
                    score + 30,
                    SearchResult {
                        title: app.name.clone(),
                        subtitle: "应用".into(),
                        kind: SearchResultKind::App,
                        target: SearchTarget::Launch(app.spec.clone()),
                    },
                ));
            }
        }
        for file in sources.files {
            if let Some(score) = score(&file.name, &q) {
                scored.push((
                    score + 10,
                    SearchResult {
                        title: file.name.clone(),
                        subtitle: file.path.clone(),
                        kind: SearchResultKind::File,
                        target: SearchTarget::OpenPath(file.path.clone()),
                    },
                ));
            }
        }
        for group in sources.nest {
            if let Some(score) = score(&group.group, &q) {
                let target = group.files.first().cloned().unwrap_or_default();
                scored.push((
                    score,
                    SearchResult {
                        title: group.group.clone(),
                        subtitle: format!("{} 项 · {} 字节", group.count, group.bytes),
                        kind: SearchResultKind::NestFile,
                        target: SearchTarget::RevealPath(target),
                    },
                ));
            }
        }
        for (i, todo) in sources.todos.iter().enumerate() {
            if let Some(score) = score(&todo.text, &q) {
                scored.push((
                    score - 5,
                    SearchResult {
                        title: todo.text.clone(),
                        subtitle: if todo.done {
                            "待办 · 已完成"
                        } else {
                            "待办"
                        }
                        .into(),
                        kind: SearchResultKind::Todo,
                        target: SearchTarget::ShowTodo(i),
                    },
                ));
            }
        }
        for item in sources.radar {
            if let Some(score) = score(&item.title, &q) {
                scored.push((
                    score - 10,
                    SearchResult {
                        title: item.title.clone(),
                        subtitle: item.source.clone(),
                        kind: SearchResultKind::Radar,
                        target: SearchTarget::OpenRadar(item.link.clone()),
                    },
                ));
            }
        }
    }
    scored.sort_by(|a, b| {
        kind_rank(&a.1.kind)
            .cmp(&kind_rank(&b.1.kind))
            .then_with(|| b.0.cmp(&a.0))
            .then_with(|| a.1.title.cmp(&b.1.title))
    });
    scored.into_iter().take(limit).map(|(_, r)| r).collect()
}

fn kind_rank(kind: &SearchResultKind) -> u8 {
    match kind {
        SearchResultKind::Action => 0,
        SearchResultKind::App => 1,
        SearchResultKind::File => 2,
        SearchResultKind::NestFile => 3,
        SearchResultKind::Todo => 4,
        SearchResultKind::Radar => 5,
    }
}

fn score(text: &str, query: &str) -> Option<i32> {
    let t = text.to_lowercase();
    if t == query {
        return Some(100);
    }
    if t.starts_with(query) {
        return Some(80);
    }
    if t.contains(query) {
        return Some(50);
    }
    None
}
