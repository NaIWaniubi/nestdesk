// lib.rs — v2 模块统一编译入口；main.rs 后续作为 composition root。
//! FFI mirrors, pixel-buffer loops and reducer signatures intentionally favor
//! explicit Win32 shapes and straightforward code over Clippy's style rewrites.
#![allow(
    clippy::upper_case_acronyms,
    clippy::missing_safety_doc,
    clippy::not_unsafe_ptr_arg_deref,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::chunks_exact_to_as_chunks,
    clippy::manual_checked_ops,
    clippy::manual_is_multiple_of,
    clippy::manual_c_str_literals,
    clippy::missing_transmute_annotations,
    clippy::module_inception,
    clippy::unnecessary_cast,
    clippy::useless_vec,
    clippy::derivable_impls,
    clippy::needless_return,
    clippy::collapsible_if,
    clippy::manual_range_contains,
    clippy::let_and_return,
    clippy::single_match,
    clippy::unnecessary_lazy_evaluations,
    clippy::redundant_pattern,
    clippy::manual_strip,
    clippy::needless_lifetimes,
    clippy::unnecessary_to_owned,
    clippy::option_map_unit_fn,
    clippy::field_reassign_with_default,
    clippy::unnecessary_sort_by,
    clippy::ptr_arg
)]

pub mod ai;
pub mod app;
pub mod capture;
pub mod composition;
pub mod core_service;
pub mod disk;
pub mod fs_core;
pub mod layer;
pub mod messages;
#[path = "ui/overlay.rs"]
pub mod overlay_ui;
pub mod radar;
pub mod render;
pub mod settings;
pub mod shell;
pub mod store;
pub mod ui;
pub mod window_host;
