use nestdesk_native::app::{NativeSettings, WallpaperSettings};
use nestdesk_native::store::Store;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "nestdesk-wallpaper-{tag}-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn custom_wallpaper_is_content_addressed_and_validated() {
    let root = temp_dir("copy");
    let store = Store::new(root.join("data"));
    let source = root.join("wallpaper.png");
    fs::write(&source, b"fixture-png-bytes").unwrap();

    let first = store.save_custom_wallpaper(&source).unwrap();
    let second = store.save_custom_wallpaper(&source).unwrap();
    assert_eq!(first, second);
    assert_eq!(fs::read(&first).unwrap(), b"fixture-png-bytes");
    assert!(first.to_string_lossy().contains("wallpapers"));

    let bad = root.join("wallpaper.exe");
    fs::write(&bad, b"not-an-image").unwrap();
    assert!(store.save_custom_wallpaper(&bad).is_err());
    assert!(store
        .save_custom_wallpaper(&root.join("missing.png"))
        .is_err());

    let oversized = root.join("oversized.png");
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&oversized)
        .unwrap();
    file.set_len(32 * 1024 * 1024 + 1).unwrap();
    drop(file);
    assert!(store.save_custom_wallpaper(&oversized).is_err());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn invalid_wallpaper_selection_falls_back_to_system() {
    let missing_custom = WallpaperSettings {
        preset: "custom".into(),
        custom_path: None,
    }
    .clamped();
    assert_eq!(missing_custom.preset, "system");
    assert!(missing_custom.custom_path.is_none());

    let unknown = WallpaperSettings {
        preset: "missing".into(),
        custom_path: Some("C:/ignored.png".into()),
    }
    .clamped();
    assert_eq!(unknown.preset, "system");
    assert!(unknown.custom_path.is_none());
}

#[test]
fn native_settings_roundtrip_preserves_wallpaper_selection() {
    let root = temp_dir("settings");
    let store = Store::new(root.join("data"));
    let settings = NativeSettings {
        wallpaper: WallpaperSettings {
            preset: "custom".into(),
            custom_path: Some("C:/NestDesk/wallpapers/custom.png".into()),
        },
        ..Default::default()
    };
    store.save_native_settings(&settings).unwrap();

    let loaded = store.load_native_settings();
    assert_eq!(loaded.wallpaper.preset, "custom");
    assert_eq!(
        loaded.wallpaper.custom_path.as_deref(),
        Some("C:/NestDesk/wallpapers/custom.png")
    );

    let _ = fs::remove_dir_all(root);
}
