use nestdesk_native::{app, settings, store};

use std::collections::HashMap;
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("nestdesk-data-compat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

const V09_SETTINGS: &str = r#"{"groups":[{"name":"图片","exts":["png"]},{"name":"其他","exts":[]}],"alpha":{"shelf":254},"auto_watch":true,"radar":{"enabled":true,"interval_min":15,"feeds":["https://example.invalid/feed"],"keywords":["rust"]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"secret","model":"gpt-4o-mini"}}"#;

#[test]
fn v09_settings_parse_unchanged_and_serialize_without_native_fields() {
    let parsed: settings::AppSettings = serde_json::from_str(V09_SETTINGS).unwrap();
    assert_eq!(parsed.groups[0].name, "图片");
    assert_eq!(parsed.alpha.get("shelf"), Some(&254));
    assert!(parsed.auto_watch);
    assert_eq!(parsed.radar.interval_min, 15);
    assert_eq!(parsed.ai.api_key, "secret");

    let root = temp_dir("v09-parse");
    let path = root.join("settings.json");
    std::fs::write(&path, V09_SETTINGS).unwrap();
    let loaded = settings::load_settings_read_only(&path);
    assert_eq!(loaded.groups, parsed.groups);
    assert_eq!(loaded.radar.feeds, parsed.radar.feeds);

    let saved = root.join("saved.json");
    settings::save_settings_atomic(&saved, &loaded).unwrap();
    let raw = std::fs::read_to_string(&saved).unwrap();
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let keys: std::collections::BTreeSet<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["groups", "alpha", "auto_watch", "radar", "ai"]
            .into_iter()
            .collect()
    );
    let field_line = |name: &str| {
        raw.lines()
            .position(|line| line.starts_with(&format!("  \"{name}\"")))
            .unwrap()
    };
    let groups_pos = field_line("groups");
    let alpha_pos = field_line("alpha");
    let watch_pos = field_line("auto_watch");
    let radar_pos = field_line("radar");
    let ai_pos = field_line("ai");
    assert!(
        groups_pos < alpha_pos
            && alpha_pos < watch_pos
            && watch_pos < radar_pos
            && radar_pos < ai_pos
    );
    assert!(value.get("native").is_none());
    assert!(value.get("glass").is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn read_only_compat_does_not_create_missing_directory_or_file() {
    let root = temp_dir("readonly-missing");
    let missing_dir = root.join("does-not-exist");
    let path = missing_dir.join("settings.json");
    let loaded = settings::load_settings_read_only(&path);
    assert_eq!(loaded, settings::settings_defaults());
    assert!(!missing_dir.exists());
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn read_only_compat_uses_backup_without_rewriting_either_file() {
    let root = temp_dir("readonly-backup");
    let path = root.join("settings.json");
    let backup = root.join("settings.json.bak");
    std::fs::write(&path, "{broken").unwrap();
    std::fs::write(&backup, V09_SETTINGS).unwrap();
    let before_main = std::fs::read(&path).unwrap();
    let before_backup = std::fs::read(&backup).unwrap();

    let loaded = settings::load_settings_read_only(&path);
    assert!(loaded.auto_watch);
    assert_eq!(loaded.ai.api_key, "secret");
    assert_eq!(std::fs::read(&path).unwrap(), before_main);
    assert_eq!(std::fs::read(&backup).unwrap(), before_backup);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn read_only_compat_self_heals_only_in_memory() {
    let root = temp_dir("readonly-self-heal");
    let path = root.join("settings.json");
    let raw = r#"{"groups":[],"alpha":{},"auto_watch":false,"radar":{},"ai":{}}"#;
    std::fs::write(&path, raw).unwrap();

    let loaded = settings::load_settings_read_only(&path);
    assert_eq!(loaded.groups.len(), 1);
    assert_eq!(loaded.groups[0].name, "其他");
    assert_eq!(loaded.alpha.get("shelf"), Some(&254));
    assert_eq!(loaded.alpha.get("radar"), Some(&250));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
    assert!(!root.join("settings.json.bak").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn atomic_settings_save_rotates_backup_and_keeps_legacy_shape() {
    let root = temp_dir("atomic-settings");
    let path = root.join("settings.json");
    std::fs::write(&path, V09_SETTINGS).unwrap();
    let mut next = settings::load_settings_read_only(&path);
    next.auto_watch = false;
    next.alpha = HashMap::new();
    next.alpha.insert("shelf".into(), 200);

    settings::save_settings_atomic(&path, &next).unwrap();
    let saved: settings::AppSettings =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(!saved.auto_watch);
    assert_eq!(saved.alpha.get("shelf"), Some(&200));
    assert_eq!(saved.alpha.get("radar"), Some(&250));
    assert_eq!(
        std::fs::read_to_string(root.join("settings.json.bak")).unwrap(),
        V09_SETTINGS
    );
    assert!(!root.join("settings.json.tmp").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn store_roundtrip_keeps_legacy_files_and_native_files_separate() {
    let root = temp_dir("store-roundtrip");
    let legacy_layout = br#"{"shelf":{"x":10,"y":20,"w":300,"h":400}}"#;
    std::fs::write(root.join("layout.json"), legacy_layout).unwrap();
    std::fs::write(root.join("note.txt"), "legacy note").unwrap();
    std::fs::write(
        root.join("todo.json"),
        r#"[{"text":"legacy todo","done":false,"created":7}]"#,
    )
    .unwrap();
    std::fs::write(
        root.join("config.json"),
        r#"{"theme":"cyber","player":"C:/player.exe","unknown":{"keep":true}}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("radar.json"),
        r#"{"items":[],"last_fetch":11,"last_error":"","fetch_count":2}"#,
    )
    .unwrap();
    let store = store::Store::new(root.clone());

    assert_eq!(store.load_legacy_layout()["shelf"].width, 300);
    assert_eq!(store.load_note(), "legacy note");
    assert_eq!(store.load_todos()[0].text, "legacy todo");
    assert_eq!(store.load_radar().fetch_count, 2);

    store
        .update_config_json("theme", serde_json::json!("mist"))
        .unwrap();
    let config = store.load_config_json();
    assert_eq!(config["theme"], "mist");
    assert_eq!(config["player"], "C:/player.exe");
    assert_eq!(config["unknown"]["keep"], true);

    let mut native = app::NativeSettings::default();
    native.glass.max_fps = 99;
    store.save_native_settings(&native).unwrap();
    assert!(std::fs::read_to_string(root.join("native-settings.json"))
        .unwrap()
        .contains("\"max_fps\": 5"));
    assert_eq!(store.load_native_settings().glass.max_fps, 5);

    let mut layout = app::NativeLayout::default();
    layout.cards.get_mut(&app::SurfaceId::Clock).unwrap().rect.x = -10.0;
    store.save_native_layout(&layout).unwrap();
    assert_eq!(
        store.load_native_layout().cards[&app::SurfaceId::Clock]
            .rect
            .x,
        0.0
    );

    store.save_note("new note").unwrap();
    let todos = vec![app::TodoItem {
        text: "new todo".into(),
        done: true,
        created: 9,
    }];
    store.save_todos(&todos).unwrap();
    assert_eq!(store.load_note(), "new note");
    assert_eq!(store.load_todos()[0].text, "new todo");
    assert_eq!(
        std::fs::read(root.join("layout.json")).unwrap(),
        legacy_layout
    );
    assert!(!root.join("settings.json").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn native_schema_mismatch_refuses_overwrite_and_preserves_backup() {
    let root = temp_dir("native-schema");
    let store = store::Store::new(root.clone());
    let valid = app::NativeSettings::default();
    store.save_native_settings(&valid).unwrap();
    let main = root.join("native-settings.json");
    let before = std::fs::read(&main).unwrap();

    let mut future = valid;
    future.schema_version = 3;
    assert!(store.save_native_settings(&future).is_err());
    assert_eq!(std::fs::read(&main).unwrap(), before);
    assert_eq!(
        std::fs::read(root.join("native-settings.json.bak")).unwrap(),
        before
    );
    let _ = std::fs::remove_dir_all(root);
}

fn write_bundle_fixture(dir: &std::path::Path, marker: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("settings.json"), V09_SETTINGS).unwrap();
    std::fs::write(
        dir.join("config.json"),
        format!(r#"{{"theme":"{marker}"}}"#),
    )
    .unwrap();
    std::fs::write(dir.join("note.txt"), format!("note-{marker}")).unwrap();
    std::fs::write(
        dir.join("todo.json"),
        r#"[{"text":"todo","done":false,"created":3}]"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("radar.json"),
        r#"{"items":[],"last_fetch":5,"last_error":"","fetch_count":1}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("layout.json"),
        br#"{"shelf":{"x":1,"y":2,"w":3,"h":4}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("native-settings.json"),
        r#"{"schema_version":2,"glass":{"max_fps":3}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("native-layout.json"), r#"{"schema_version":2}"#).unwrap();
    std::fs::write(
        dir.join("journal.jsonl"),
        format!("{{\"batch\":\"{marker}\",\"old\":\"a\",\"new\":\"b\",\"ts\":1}}\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("history.jsonl"),
        format!(
            "{{\"ts\":1,\"kind\":\"archive\",\"count\":1,\"bytes\":2,\"group\":\"{marker}\"}}\n"
        ),
    )
    .unwrap();
}

#[test]
fn bundle_export_import_roundtrip_preserves_all_shared_file_bytes() {
    let root = temp_dir("bundle-roundtrip");
    let source = root.join("source");
    let bundle = root.join("bundle");
    let target = root.join("target");
    write_bundle_fixture(&source, "source");
    std::fs::create_dir_all(&target).unwrap();

    store::Store::new(source.clone())
        .export_bundle(&bundle)
        .unwrap();
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(bundle.join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["schema_version"], 1);
    assert_eq!(manifest["files"].as_array().unwrap().len(), 10);

    let report = store::Store::new(target.clone())
        .import_bundle(&bundle)
        .unwrap();
    assert_eq!(report.imported.len(), 10);
    assert!(report.backup_dir.exists());
    for name in [
        "settings.json",
        "config.json",
        "note.txt",
        "todo.json",
        "radar.json",
        "layout.json",
        "native-settings.json",
        "native-layout.json",
        "journal.jsonl",
        "history.jsonl",
    ] {
        assert_eq!(
            std::fs::read(source.join(name)).unwrap(),
            std::fs::read(target.join(name)).unwrap(),
            "bundle changed {name}"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bundle_tamper_is_rejected_without_changing_current_data() {
    let root = temp_dir("bundle-tamper");
    let source = root.join("source");
    let bundle = root.join("bundle");
    let target = root.join("target");
    write_bundle_fixture(&source, "source");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("note.txt"), "current note").unwrap();
    store::Store::new(source).export_bundle(&bundle).unwrap();
    std::fs::write(bundle.join("note.txt"), "tampered").unwrap();

    let result = store::Store::new(target.clone()).import_bundle(&bundle);
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(target.join("note.txt")).unwrap(),
        "current note"
    );
    assert!(!target.join("settings.json").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bundle_rejects_unsupported_per_file_schema_before_write() {
    let root = temp_dir("bundle-file-schema");
    let source = root.join("source");
    let bundle = root.join("bundle");
    let target = root.join("target");
    write_bundle_fixture(&source, "source");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("note.txt"), "current").unwrap();
    store::Store::new(source).export_bundle(&bundle).unwrap();
    let manifest_path = bundle.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    manifest["files"][0]["schema_version"] = serde_json::json!(99);
    std::fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let result = store::Store::new(target.clone()).import_bundle(&bundle);
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(target.join("note.txt")).unwrap(),
        "current"
    );
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bundle_path_traversal_is_rejected_before_backup_or_write() {
    let root = temp_dir("bundle-traversal");
    let bundle = root.join("bundle");
    let target = root.join("target");
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("note.txt"), "current").unwrap();
    std::fs::write(
        bundle.join("manifest.json"),
        r#"{"schema_version":1,"files":[{"name":"../evil.txt","size":1,"sha256":"00","schema_version":1,"sensitive":false}]}"#,
    )
    .unwrap();

    let result = store::Store::new(target.clone()).import_bundle(&bundle);
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(target.join("note.txt")).unwrap(),
        "current"
    );
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(root);
}
