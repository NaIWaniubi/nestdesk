use crate::app::{NativeLayout, NativeSettings, TodoItem};
use crate::messages::{ImportReport, WindowPlacement};
use crate::settings;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const BUNDLE_FILES: [&str; 10] = [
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
];
const MAX_BUNDLE_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BUNDLE_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

pub struct Store {
    pub data_dir: PathBuf,
}

impl Store {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn download_staging_dir(&self) -> PathBuf {
        self.data_dir.join("DownloadStaging")
    }

    pub fn save_custom_wallpaper(&self, source: &Path) -> Result<PathBuf, String> {
        const MAX_WALLPAPER_BYTES: u64 = 32 * 1024 * 1024;
        let metadata = fs::symlink_metadata(source)
            .map_err(|error| format!("inspect wallpaper {} failed: {error}", source.display()))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err("wallpaper must be a regular file".into());
        }
        if metadata.len() > MAX_WALLPAPER_BYTES {
            return Err("wallpaper exceeds 32MiB limit".into());
        }
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .filter(|value| {
                matches!(
                    value.as_str(),
                    "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff"
                )
            })
            .ok_or_else(|| "unsupported wallpaper image format".to_string())?;
        let bytes = fs::read(source)
            .map_err(|error| format!("read wallpaper {} failed: {error}", source.display()))?;
        let directory = self.data_dir.join("wallpapers");
        fs::create_dir_all(&directory)
            .map_err(|error| format!("create wallpaper directory failed: {error}"))?;
        let destination = directory.join(format!("custom-{}.{}", sha256_hex(&bytes), extension));
        if !destination.exists() {
            settings::write_atomic(&destination, &bytes)?;
        }
        Ok(destination)
    }

    pub fn load_settings(&self) -> crate::settings::AppSettings {
        settings::load_settings_read_only(&self.data_dir.join("settings.json"))
    }

    pub fn save_settings(&self, settings: &crate::settings::AppSettings) -> Result<(), String> {
        settings::save_settings_atomic(&self.data_dir.join("settings.json"), settings)
    }

    pub fn load_native_settings(&self) -> NativeSettings {
        load_json_with_backup::<NativeSettings>(&self.data_dir.join("native-settings.json"))
            .unwrap_or_default()
            .clamped()
    }

    pub fn save_native_settings(&self, settings: &NativeSettings) -> Result<(), String> {
        let path = self.data_dir.join("native-settings.json");
        reject_schema(&path, settings.schema_version, 2)?;
        let normalized = settings.clamped();
        save_json_atomic(&path, &normalized)
    }

    pub fn load_native_layout(&self) -> NativeLayout {
        load_json_with_backup::<NativeLayout>(&self.data_dir.join("native-layout.json"))
            .unwrap_or_default()
            .clamped()
    }

    pub fn save_native_layout(&self, layout: &NativeLayout) -> Result<(), String> {
        let path = self.data_dir.join("native-layout.json");
        reject_schema(&path, layout.schema_version, 2)?;
        let normalized = layout.clamped();
        save_json_atomic(&path, &normalized)
    }

    pub fn load_legacy_layout(&self) -> HashMap<String, WindowPlacement> {
        let path = self.data_dir.join("layout.json");
        let value = load_json_value_with_backup(&path).unwrap_or_else(empty_object);
        let mut layout = HashMap::new();
        if let Some(entries) = value.as_object() {
            for (name, value) in entries {
                let Some(object) = value.as_object() else {
                    continue;
                };
                let x = object
                    .get("x")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0) as i32;
                let y = object
                    .get("y")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0) as i32;
                let width = object
                    .get("w")
                    .or_else(|| object.get("width"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as u32;
                let height = object
                    .get("h")
                    .or_else(|| object.get("height"))
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0) as u32;
                layout.insert(
                    name.clone(),
                    WindowPlacement {
                        x,
                        y,
                        width,
                        height,
                    },
                );
            }
        }
        layout
    }

    pub fn load_note(&self) -> String {
        let path = self.data_dir.join("note.txt");
        fs::read_to_string(&path)
            .or_else(|_| fs::read_to_string(backup_path(&path)))
            .unwrap_or_default()
    }

    pub fn save_note(&self, text: &str) -> Result<(), String> {
        settings::write_atomic(&self.data_dir.join("note.txt"), text.as_bytes())
    }

    pub fn load_todos(&self) -> Vec<TodoItem> {
        let mut todos = load_json_with_backup::<Vec<TodoItem>>(&self.data_dir.join("todo.json"))
            .unwrap_or_default();
        todos.truncate(100);
        todos
    }

    pub fn save_todos(&self, todos: &[TodoItem]) -> Result<(), String> {
        let mut normalized = todos.to_vec();
        normalized.truncate(100);
        save_json_atomic(&self.data_dir.join("todo.json"), &normalized)
    }

    pub fn load_config_json(&self) -> serde_json::Value {
        load_json_value_with_backup(&self.data_dir.join("config.json")).unwrap_or_else(empty_object)
    }

    pub fn update_config_json(&self, key: &str, value: serde_json::Value) -> Result<(), String> {
        let mut config = self.load_config_json();
        if !config.is_object() {
            config = empty_object();
        }
        if let Some(object) = config.as_object_mut() {
            object.insert(key.to_string(), value);
        }
        save_json_atomic(&self.data_dir.join("config.json"), &config)
    }

    pub fn load_radar(&self) -> crate::radar::RadarStore {
        crate::radar::load_store(&self.data_dir.join("radar.json"))
    }

    pub fn save_radar(&self, radar: &crate::radar::RadarStore) -> Result<(), String> {
        let mut normalized = radar.clone();
        normalized.items.truncate(200);
        save_json_atomic(&self.data_dir.join("radar.json"), &normalized)
    }

    pub fn export_bundle(&self, destination: &Path) -> Result<(), String> {
        fs::create_dir_all(destination).map_err(|error| {
            format!(
                "create bundle directory {} failed: {error}",
                destination.display()
            )
        })?;

        let mut files = Vec::new();
        let mut total = 0u64;
        for name in BUNDLE_FILES {
            let source = self.data_dir.join(name);
            if !source.exists() {
                continue;
            }
            let metadata = fs::symlink_metadata(&source)
                .map_err(|error| format!("inspect {} failed: {error}", source.display()))?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(format!(
                    "bundle source is not a regular file: {}",
                    source.display()
                ));
            }
            if metadata.len() > MAX_BUNDLE_FILE_BYTES {
                return Err(format!("bundle file too large: {}", source.display()));
            }
            total = total.saturating_add(metadata.len());
            if total > MAX_BUNDLE_TOTAL_BYTES {
                return Err("bundle exceeds total size limit".into());
            }
            let bytes = fs::read(&source)
                .map_err(|error| format!("read {} failed: {error}", source.display()))?;
            files.push(BundleFile {
                name: name.to_string(),
                size: bytes.len() as u64,
                sha256: sha256_hex(&bytes),
                schema_version: 1,
                sensitive: matches!(name, "settings.json" | "journal.jsonl" | "history.jsonl"),
            });
            settings::write_atomic(&destination.join(name), &bytes)?;
        }

        let manifest = BundleManifest {
            schema_version: 1,
            files,
        };
        let manifest_path = destination.join("manifest.json");
        if manifest_path.exists() {
            let metadata = fs::symlink_metadata(&manifest_path)
                .map_err(|error| format!("inspect manifest failed: {error}"))?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("bundle manifest path is not a regular file".into());
            }
        }
        save_json_atomic(&manifest_path, &manifest)
    }

    pub fn import_bundle(&self, source: &Path) -> Result<ImportReport, String> {
        let manifest_path = source.join("manifest.json");
        let manifest_metadata = fs::symlink_metadata(&manifest_path).map_err(|error| {
            format!(
                "inspect bundle manifest {} failed: {error}",
                manifest_path.display()
            )
        })?;
        if manifest_metadata.file_type().is_symlink()
            || !manifest_metadata.is_file()
            || manifest_metadata.len() > MAX_MANIFEST_BYTES
        {
            return Err("bundle manifest is not a bounded regular file".into());
        }
        let manifest: BundleManifest = serde_json::from_slice(
            &fs::read(&manifest_path)
                .map_err(|error| format!("read bundle manifest failed: {error}"))?,
        )
        .map_err(|error| format!("parse bundle manifest failed: {error}"))?;
        if manifest.schema_version != 1 {
            return Err(format!(
                "unsupported bundle schema_version: {}",
                manifest.schema_version
            ));
        }

        let mut validated = Vec::new();
        let mut names = HashSet::new();
        let mut total = 0u64;
        for file in &manifest.files {
            validate_bundle_name(&file.name)?;
            if file.schema_version != 1 {
                return Err(format!(
                    "unsupported schema_version {} for bundle file {}",
                    file.schema_version, file.name
                ));
            }
            if !names.insert(file.name.clone()) {
                return Err(format!("duplicate bundle file: {}", file.name));
            }
            if file.size > MAX_BUNDLE_FILE_BYTES {
                return Err(format!("bundle file too large: {}", file.name));
            }
            total = total.saturating_add(file.size);
            if total > MAX_BUNDLE_TOTAL_BYTES {
                return Err("bundle exceeds total size limit".into());
            }
            let path = source.join(&file.name);
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                format!("inspect bundle file {} failed: {error}", path.display())
            })?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(format!("bundle file is not a regular file: {}", file.name));
            }
            if metadata.len() != file.size {
                return Err(format!("bundle file size mismatch: {}", file.name));
            }
            let bytes = read_bounded(&path, file.size)?;
            if sha256_hex(&bytes) != file.sha256 {
                return Err(format!("bundle file SHA256 mismatch: {}", file.name));
            }
            validated.push((file.name.clone(), bytes));
        }

        fs::create_dir_all(&self.data_dir).map_err(|error| {
            format!(
                "create data directory {} failed: {error}",
                self.data_dir.display()
            )
        })?;
        let mut existing_before = HashSet::new();
        for name in BUNDLE_FILES {
            let path = self.data_dir.join(name);
            if path.exists() {
                let metadata = fs::symlink_metadata(&path).map_err(|error| {
                    format!("inspect current data {} failed: {error}", path.display())
                })?;
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    return Err(format!(
                        "current data is not a regular file: {}",
                        path.display()
                    ));
                }
                existing_before.insert(name);
            }
        }

        let backup_dir = unique_backup_dir(&self.data_dir);
        fs::create_dir_all(&backup_dir)
            .map_err(|error| format!("create backup {} failed: {error}", backup_dir.display()))?;
        for name in &existing_before {
            let source_path = self.data_dir.join(name);
            let backup_path = backup_dir.join(name);
            fs::copy(&source_path, &backup_path).map_err(|error| {
                format!(
                    "backup {} to {} failed: {error}",
                    source_path.display(),
                    backup_path.display()
                )
            })?;
        }

        let imported: Vec<String> = validated.iter().map(|(name, _)| name.clone()).collect();
        let apply_result = (|| -> Result<(), String> {
            for (name, bytes) in &validated {
                settings::write_atomic(&self.data_dir.join(name), bytes)?;
            }
            Ok(())
        })();
        if let Err(error) = apply_result {
            let rollback = rollback_from_backup(&self.data_dir, &backup_dir);
            return Err(match rollback {
                Ok(()) => format!("import failed and was rolled back: {error}"),
                Err(rollback_error) => format!(
                    "import failed: {error}; rollback also failed: {rollback_error}; backup={}",
                    backup_dir.display()
                ),
            });
        }

        let skipped = BUNDLE_FILES
            .iter()
            .filter(|name| existing_before.contains(**name) && !names.contains(**name))
            .map(|name| name.to_string())
            .collect();
        Ok(ImportReport {
            imported,
            skipped,
            backup_dir,
        })
    }
}

fn empty_object() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

fn backup_path(path: &Path) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(".bak");
    PathBuf::from(value)
}

fn load_json_with_backup<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<T>(&text).ok())
        .or_else(|| {
            fs::read_to_string(backup_path(path))
                .ok()
                .and_then(|text| serde_json::from_str::<T>(&text).ok())
        })
}

fn load_json_value_with_backup(path: &Path) -> Option<serde_json::Value> {
    load_json_with_backup::<serde_json::Value>(path)
}

fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("serialize {} failed: {error}", path.display()))?;
    settings::write_atomic(path, &bytes)
}

fn reject_schema(path: &Path, actual: u32, expected: u32) -> Result<(), String> {
    if actual == expected {
        return Ok(());
    }
    if path.exists() {
        let backup = backup_path(path);
        fs::copy(path, &backup).map_err(|error| {
            format!(
                "refusing schema_version {actual}; preserving backup {} failed: {error}",
                backup.display()
            )
        })?;
    }
    Err(format!(
        "refusing to overwrite {}: schema_version {actual} != {expected}",
        path.display()
    ))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BundleFile {
    name: String,
    size: u64,
    sha256: String,
    schema_version: u32,
    sensitive: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BundleManifest {
    schema_version: u32,
    files: Vec<BundleFile>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(bytes);
    format!("{:x}", hash.finalize())
}

fn validate_bundle_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name == "manifest.json" || !BUNDLE_FILES.contains(&name) {
        return Err(format!("bundle file is not allowed: {name}"));
    }
    let path = Path::new(name);
    let mut components = path.components();
    match components.next() {
        Some(Component::Normal(_)) if components.next().is_none() => Ok(()),
        _ => Err(format!("unsafe bundle file name: {name}")),
    }
}

fn read_bounded(path: &Path, size: u64) -> Result<Vec<u8>, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("open {} failed: {error}", path.display()))?;
    let mut bytes = Vec::with_capacity((size.min(MAX_BUNDLE_FILE_BYTES)) as usize);
    file.take(MAX_BUNDLE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read {} failed: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_BUNDLE_FILE_BYTES {
        return Err(format!("bundle file too large: {}", path.display()));
    }
    Ok(bytes)
}

fn unique_backup_dir(data_dir: &Path) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    let first = data_dir.join(format!("backup-{timestamp}"));
    if !first.exists() {
        return first;
    }
    for index in 1..1000 {
        let candidate = data_dir.join(format!("backup-{timestamp}-{index}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    data_dir.join(format!("backup-{timestamp}-{}", std::process::id()))
}

fn rollback_from_backup(data_dir: &Path, backup_dir: &Path) -> Result<(), String> {
    for name in BUNDLE_FILES {
        let current = data_dir.join(name);
        let backup = backup_dir.join(name);
        if backup.exists() {
            let bytes = fs::read(&backup).map_err(|error| {
                format!("read rollback backup {} failed: {error}", backup.display())
            })?;
            settings::write_atomic(&current, &bytes)?;
        } else if current.exists() {
            fs::remove_file(&current).map_err(|error| {
                format!(
                    "remove partial import {} failed: {error}",
                    current.display()
                )
            })?;
        }
    }
    Ok(())
}
