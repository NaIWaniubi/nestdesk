pub mod messages {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ScreenRect { pub x: i32, pub y: i32, pub width: u32, pub height: u32 }
}

pub mod app {
    #[derive(Clone, Debug)]
    pub struct MediaState { pub title: String, pub artist: String, pub playing: bool }
}

#[path = "../../../nestdesk-native/src/capture/backdrop.rs"]
pub mod backdrop;

#[path = "../../../nestdesk-native/src/shell/system_controls.rs"]
pub mod system_controls;

#[path = "../../../nestdesk-native/src/shell/app_catalog.rs"]
pub mod app_catalog;
