// shell/search.rs — 应用 / 桌面文件 / Nest / 待办 / 雷达统一搜索。
use super::app_catalog::AppEntry;
use crate::app::{SearchResult, SearchResultKind, SearchTarget, TodoItem};
use crate::fs_core::{DeskItem, GroupStat};
use crate::radar::FeedItem;

pub struct SearchSources<'a> {
    pub apps: &'a [AppEntry],
    pub files: &'a [DeskItem],
    pub nest: &'a [GroupStat],
    pub todos: &'a [TodoItem],
    pub radar: &'a [FeedItem],
}

pub fn search(query: &str, sources: SearchSources<'_>, limit: usize) -> Vec<SearchResult> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(i32, SearchResult)> = Vec::new();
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
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    scored.into_iter().take(limit).map(|(_, r)| r).collect()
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
