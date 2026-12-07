//! Read-only native card UI.
//!
//! Rendering and hit-testing consume [`crate::app::AppState`] but never mutate
//! it. Effects are returned as actions for the reducer to execute.

pub mod layout;
pub mod settings;
pub mod shelf;
pub mod widgets;

use crate::app::SurfaceId;

/// User intent emitted by native cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    DragSurface(SurfaceId),
    CollectDesktop,
    PreviewDesktop,
    PreviewDownloads,
    UndoLast,
    UndoAll,
    ToggleGroup(String),
    OpenPath(String),
    RevealPath(String),
    IngestPaths(Vec<String>),
    SaveUrl(String),
    AddTodo(String),
    RequestAddTodo,
    ToggleTodo(usize),
    DeleteTodo(usize),
    SaveNote(String),
    FocusNote,
    FocusTodoInput,
    OpenRadar(String),
    RadarToTodo(usize),
    CycleTheme,
}

/// Shelf-specific hit-test result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfAction {
    DragSurface(SurfaceId),
    CollectDesktop,
    PreviewDesktop,
    PreviewDownloads,
    UndoLast,
    UndoAll,
    ToggleGroup(String),
    OpenPath(String),
    RevealPath(String),
    IngestPaths(Vec<String>),
    SaveUrl(String),
    CycleTheme,
}

impl From<ShelfAction> for UiAction {
    fn from(action: ShelfAction) -> Self {
        match action {
            ShelfAction::DragSurface(surface) => Self::DragSurface(surface),
            ShelfAction::CollectDesktop => Self::CollectDesktop,
            ShelfAction::PreviewDesktop => Self::PreviewDesktop,
            ShelfAction::PreviewDownloads => Self::PreviewDownloads,
            ShelfAction::UndoLast => Self::UndoLast,
            ShelfAction::UndoAll => Self::UndoAll,
            ShelfAction::ToggleGroup(group) => Self::ToggleGroup(group),
            ShelfAction::OpenPath(path) => Self::OpenPath(path),
            ShelfAction::RevealPath(path) => Self::RevealPath(path),
            ShelfAction::IngestPaths(paths) => Self::IngestPaths(paths),
            ShelfAction::SaveUrl(url) => Self::SaveUrl(url),
            ShelfAction::CycleTheme => Self::CycleTheme,
        }
    }
}
