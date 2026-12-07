// SPDX-License-Identifier: MIT
// Adapted from WIN MAC (MIT, Copyright (c) 2026 Jayson Christopher Lim).
// Source: https://github.com/Maxodus126/WinMac at 6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a.
// settings.rs — v0.9-compatible settings data layer.
// The JSON field names, order and defaults are shared with the Tauri version.
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::fs_core;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GroupRule {
    pub name: String,
    pub exts: Vec<String>,
}

fn radar_default_interval() -> u32 {
    60
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RadarCfg {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "radar_default_interval")]
    pub interval_min: u32,
    #[serde(default)]
    pub feeds: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
}

impl Default for RadarCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_min: 60,
            feeds: vec![],
            keywords: vec![],
        }
    }
}

fn ai_default_base() -> String {
    "http://127.0.0.1:3065".into()
}

fn ai_default_model() -> String {
    "gpt-4o-mini".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AiCfg {
    #[serde(default = "ai_default_base")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "ai_default_model")]
    pub model: String,
}

impl Default for AiCfg {
    fn default() -> Self {
        Self {
            base_url: ai_default_base(),
            api_key: String::new(),
            model: ai_default_model(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub groups: Vec<GroupRule>,
    /// v0.9 panel alpha values; native settings never live in this struct.
    pub alpha: std::collections::HashMap<String, u32>,
    #[serde(default)]
    pub auto_watch: bool,
    #[serde(default)]
    pub radar: RadarCfg,
    #[serde(default)]
    pub ai: AiCfg,
}

impl Default for AppSettings {
    fn default() -> Self {
        settings_defaults()
    }
}

pub const SURFACES: [&str; 6] = ["shelf", "clock", "sysmon", "note", "todo", "radar"];

pub fn settings_defaults() -> AppSettings {
    let groups: Vec<GroupRule> = fs_core::default_groups()
        .iter()
        .map(|(name, exts)| GroupRule {
            name: name.clone(),
            exts: exts.clone(),
        })
        .collect();
    let alpha = [
        ("shelf", 254u32),
        ("clock", 250),
        ("sysmon", 250),
        ("note", 250),
        ("todo", 250),
        ("radar", 250),
    ]
    .iter()
    .map(|(key, value)| (key.to_string(), *value))
    .collect();
    AppSettings {
        groups,
        alpha,
        auto_watch: false,
        radar: RadarCfg::default(),
        ai: AiCfg::default(),
    }
}

fn normalize_settings(mut settings: AppSettings) -> AppSettings {
    if !settings.groups.iter().any(|group| group.name == "其他") {
        settings.groups.push(GroupRule {
            name: "其他".into(),
            exts: vec![],
        });
    }
    for surface in SURFACES {
        let default = if surface == "shelf" { 254 } else { 250 };
        settings.alpha.entry(surface.to_string()).or_insert(default);
    }
    settings
}

fn parse_settings(path: &Path) -> Option<AppSettings> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<AppSettings>(&text).ok())
        .map(normalize_settings)
}

/// Read v0.9 settings without creating directories, writing defaults, or rotating `.bak`.
/// A damaged main file falls back to `.bak`; if both are damaged, defaults are returned in memory.
pub fn load_settings_read_only(path: &Path) -> AppSettings {
    parse_settings(path)
        .or_else(|| parse_settings(&backup_path(path)))
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsRecovery {
    Loaded,
    RecoveredFromBackup { corrupt_path: PathBuf },
    RecoveredToDefaults { corrupt_path: PathBuf },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLoadResult {
    pub settings: AppSettings,
    pub recovery: SettingsRecovery,
}

static SETTINGS_READ_ONLY: AtomicBool = AtomicBool::new(false);

/// Set by read-only compatibility commands. Runtime loading may repair settings unless this is true.
pub fn set_read_only_mode(read_only: bool) {
    SETTINGS_READ_ONLY.store(read_only, Ordering::Relaxed);
}

/// Load settings for normal runtime use, repairing a damaged main file from `.bak`.
/// The damaged bytes are preserved as `settings.corrupt-<timestamp>` before either file is rewritten.
pub fn load_settings_with_recovery(path: &Path) -> Result<SettingsLoadResult, String> {
    if let Some(settings) = parse_settings(path) {
        return Ok(SettingsLoadResult {
            settings,
            recovery: SettingsRecovery::Loaded,
        });
    }

    let backup = backup_path(path);
    let backup_settings = parse_settings(&backup);
    let recovered_from_backup = backup_settings.is_some();
    let recovered = backup_settings.unwrap_or_default();
    let corrupt_path = preserve_corrupt_settings(path)?;

    let bytes = serde_json::to_vec_pretty(&recovered)
        .map_err(|error| format!("serialize recovered settings failed: {error}"))?;
    if path.exists() {
        fs::remove_file(path).map_err(|error| {
            format!("remove corrupt settings {} failed: {error}", path.display())
        })?;
    }
    if backup.exists() {
        fs::remove_file(&backup).map_err(|error| {
            format!(
                "remove corrupt settings backup {} failed: {error}",
                backup.display()
            )
        })?;
    }
    write_atomic(&backup, &bytes)?;
    write_atomic(path, &bytes)?;

    let recovery = if recovered_from_backup {
        SettingsRecovery::RecoveredFromBackup {
            corrupt_path: corrupt_path.unwrap_or_else(|| path.to_path_buf()),
        }
    } else {
        SettingsRecovery::RecoveredToDefaults {
            corrupt_path: corrupt_path.unwrap_or_else(|| path.to_path_buf()),
        }
    };
    Ok(SettingsLoadResult {
        settings: recovered,
        recovery,
    })
}

/// Runtime loader used by `real_cfg`. Read-only mode is process-wide and set only by CLI compat checks.
pub fn load_settings_for_runtime(path: &Path) -> Result<SettingsLoadResult, String> {
    if SETTINGS_READ_ONLY.load(Ordering::Relaxed) {
        Ok(SettingsLoadResult {
            settings: load_settings_read_only(path),
            recovery: SettingsRecovery::Loaded,
        })
    } else {
        load_settings_with_recovery(path)
    }
}

fn preserve_corrupt_settings(path: &Path) -> Result<Option<PathBuf>, String> {
    if path.exists() {
        return preserve_corrupt_file(path).map(Some);
    }
    let backup = backup_path(path);
    if backup.exists() {
        return preserve_corrupt_file(&backup).map(Some);
    }
    Ok(None)
}

fn preserve_corrupt_file(path: &Path) -> Result<PathBuf, String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.strip_suffix(".json").unwrap_or(name))
        .unwrap_or("settings");
    let base = parent.join(format!("{stem}.corrupt-{}", utc_timestamp()));
    for index in 0..1000 {
        let candidate = if index == 0 {
            base.clone()
        } else {
            parent.join(format!("{}.{}", base.display(), index))
        };
        if !candidate.exists() {
            fs::copy(path, &candidate).map_err(|error| {
                format!(
                    "preserve corrupt file {} as {} failed: {error}",
                    path.display(),
                    candidate.display()
                )
            })?;
            return Ok(candidate);
        }
    }
    Err(format!(
        "could not allocate corrupt-file path for {}",
        path.display()
    ))
}

pub fn utc_timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (seconds / 86_400) as i64;
    let seconds_of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        seconds_of_day / 3_600,
        (seconds_of_day % 3_600) / 60,
        seconds_of_day % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

/// Atomically save settings while preserving the v0.9 JSON shape.
pub fn save_settings_atomic(path: &Path, settings: &AppSettings) -> Result<(), String> {
    let normalized = normalize_settings(settings.clone());
    let text = serde_json::to_string_pretty(&normalized)
        .map_err(|error| format!("serialize settings failed: {error}"))?;
    write_atomic(path, text.as_bytes())
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("NestDesk")
}

pub fn paths() -> (PathBuf, PathBuf, PathBuf) {
    let dir = data_dir();
    (
        dir.join("settings.json"),
        dir.join("journal.jsonl"),
        dir.join("history.jsonl"),
    )
}

pub fn settings_path() -> PathBuf {
    paths().0
}

pub fn desktop_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(key) = winreg_like::open_user_shell_folders() {
            if let Some(raw) = winreg_like::get_expand_sz(&key, "Desktop") {
                let expanded = expand_env(&raw);
                let value = String::from_utf16_lossy(&expanded);
                if !value.trim().is_empty() {
                    return PathBuf::from(value.trim());
                }
            }
        }
    }
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Desktop")
}

#[cfg(windows)]
mod winreg_like {
    use std::ffi::c_void;

    const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
    const KEY_READ: u32 = 0x20019;
    const RRF_RT_REG_SZ: u32 = 0x2;
    const RRF_RT_REG_EXPAND_SZ: u32 = 0x4;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            key: *mut c_void,
            sub_key: *const u16,
            options: u32,
            access: u32,
            result: *mut *mut c_void,
        ) -> i32;
        fn RegGetValueW(
            key: *mut c_void,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            value_type: *mut u32,
            data: *mut u8,
            size: *mut u32,
        ) -> i32;
        fn RegCloseKey(key: *mut c_void) -> i32;
    }

    pub struct Key(*mut c_void);

    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    RegCloseKey(self.0);
                }
            }
        }
    }

    pub fn open_user_shell_folders() -> Result<Key, i32> {
        const SUB: &str =
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
        let sub: Vec<u16> = SUB.encode_utf16().chain(std::iter::once(0)).collect();
        let mut key: *mut c_void = std::ptr::null_mut();
        let code = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut key) };
        if code == 0 {
            Ok(Key(key))
        } else {
            Err(code)
        }
    }

    pub fn get_expand_sz(key: &Key, name: &str) -> Option<Vec<u16>> {
        let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut value_type = 0u32;
        let mut len = 0u32;
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
        let code = unsafe {
            RegGetValueW(
                key.0,
                std::ptr::null(),
                name.as_ptr(),
                flags,
                &mut value_type,
                std::ptr::null_mut(),
                &mut len,
            )
        };
        if code != 0 || len == 0 || !len.is_multiple_of(2) {
            return None;
        }
        let mut bytes = vec![0u8; len as usize];
        let code = unsafe {
            RegGetValueW(
                key.0,
                std::ptr::null(),
                name.as_ptr(),
                flags,
                &mut value_type,
                bytes.as_mut_ptr(),
                &mut len,
            )
        };
        if code != 0 {
            return None;
        }
        let words =
            unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const u16, bytes.len() / 2) };
        Some(words.to_vec())
    }
}

#[cfg(windows)]
fn expand_env(raw: &[u16]) -> Vec<u16> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetFolderPathW(
            window: *mut std::ffi::c_void,
            csidl: i32,
            token: *mut std::ffi::c_void,
            flags: u32,
            path: *mut u16,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ExpandEnvironmentStringsW(source: *const u16, target: *mut u16, size: u32) -> u32;
    }

    const CSIDL_DESKTOPDIRECTORY: i32 = 0x0010;
    let mut buffer = [0u16; 260];
    let code = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_DESKTOPDIRECTORY,
            std::ptr::null_mut(),
            0,
            buffer.as_mut_ptr(),
        )
    };
    if code == 0 {
        let len = buffer
            .iter()
            .position(|word| *word == 0)
            .unwrap_or(buffer.len());
        return buffer[..len].to_vec();
    }

    let mut source = raw.to_vec();
    if source.last() != Some(&0) {
        source.push(0);
    }
    let mut target = vec![0u16; 512];
    let len = unsafe {
        ExpandEnvironmentStringsW(source.as_ptr(), target.as_mut_ptr(), target.len() as u32)
    };
    if len == 0 || len as usize > target.len() {
        raw.to_vec()
    } else {
        target[..(len as usize - 1)].to_vec()
    }
}

static SETTINGS: OnceLock<RwLock<AppSettings>> = OnceLock::new();

/// Compatibility wrapper for the existing CLI. It is deliberately read-only so `--compat`
/// cannot mutate settings.json; explicit save/update operations perform writes.
pub fn init_settings() {
    if SETTINGS.get().is_some() {
        return;
    }
    let loaded = load_settings_read_only(&settings_path());
    let _ = SETTINGS.set(RwLock::new(loaded));
}

pub fn current_settings() -> AppSettings {
    SETTINGS
        .get()
        .map(|settings| {
            settings
                .read()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        })
        .unwrap_or_default()
}

pub fn save_settings_file() {
    if let Some(settings) = SETTINGS.get() {
        let snapshot = settings
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let _ = save_settings_atomic(&settings_path(), &snapshot);
    }
}

pub fn update_settings(update: impl FnOnce(&mut AppSettings)) {
    if let Some(settings) = SETTINGS.get() {
        {
            let mut guard = settings.write().unwrap_or_else(|error| error.into_inner());
            update(&mut guard);
        }
        save_settings_file();
    }
}

/// v0.9-compatible transaction configuration.
pub fn real_cfg() -> fs_core::Config {
    let settings = match load_settings_for_runtime(&settings_path()) {
        Ok(result) => {
            if result.recovery != SettingsRecovery::Loaded {
                eprintln!(
                    "NestDesk settings recovery: {} ({})",
                    match &result.recovery {
                        SettingsRecovery::RecoveredFromBackup { .. } => "restored from .bak",
                        SettingsRecovery::RecoveredToDefaults { .. } => "restored defaults",
                        SettingsRecovery::Loaded => "loaded",
                    },
                    match &result.recovery {
                        SettingsRecovery::RecoveredFromBackup { corrupt_path }
                        | SettingsRecovery::RecoveredToDefaults { corrupt_path } => {
                            corrupt_path.display().to_string()
                        }
                        SettingsRecovery::Loaded => String::new(),
                    }
                );
            }
            result.settings
        }
        Err(error) => {
            eprintln!("NestDesk settings recovery failed: {error}");
            load_settings_read_only(&settings_path())
        }
    };
    let groups: Vec<(String, Vec<String>)> = settings
        .groups
        .into_iter()
        .map(|group| (group.name, group.exts))
        .collect();
    fs_core::Config {
        desktop: desktop_dir(),
        inbox_root: user_home().join("Nest").join("收件箱"),
        journal: data_dir().join("journal.jsonl"),
        groups: Some(groups),
    }
}

fn user_home() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into()))
}

fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

static ATOMIC_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Shared atomic writer: unique `.tmp` -> flush -> rotate `.bak` -> replace.
/// The old main file is never truncated in place.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let _guard = ATOMIC_WRITE_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!("create data directory {} failed: {error}", parent.display())
        })?;
    }

    let (tmp_path, mut tmp_file) = create_unique_temp(path, "tmp")?;
    let write_result = (|| -> Result<(), String> {
        tmp_file
            .write_all(bytes)
            .and_then(|_| tmp_file.flush())
            .map_err(|error| format!("write {} failed: {error}", tmp_path.display()))?;
        flush_file(&tmp_file)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    drop(tmp_file);

    if path.exists() {
        let backup = backup_path(path);
        let (backup_tmp, backup_file) = create_unique_temp(path, "bak")?;
        drop(backup_file);
        if let Err(error) = copy_and_flush(path, &backup_tmp) {
            let _ = fs::remove_file(&backup_tmp);
            let _ = fs::remove_file(&tmp_path);
            return Err(error);
        }
        if let Err(error) = replace_path(&backup_tmp, &backup) {
            let _ = fs::remove_file(&backup_tmp);
            let _ = fs::remove_file(&tmp_path);
            return Err(error);
        }
    }

    if let Err(error) = replace_path(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(error);
    }
    Ok(())
}

fn create_unique_temp(path: &Path, kind: &str) -> Result<(PathBuf, fs::File), String> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    for _ in 0..32 {
        let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let candidate = with_suffix(
            path,
            &format!(".{}.{}.{}", kind, std::process::id(), counter),
        );
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!("create {} failed: {error}", candidate.display()));
            }
        }
    }
    Err(format!(
        "could not allocate unique temp file for {}",
        path.display()
    ))
}

fn copy_and_flush(source: &Path, destination: &Path) -> Result<(), String> {
    let mut input = fs::File::open(source)
        .map_err(|error| format!("open {} failed: {error}", source.display()))?;
    let mut output = fs::File::create(destination)
        .map_err(|error| format!("create {} failed: {error}", destination.display()))?;
    std::io::copy(&mut input, &mut output).map_err(|error| {
        format!(
            "copy {} to {} failed: {error}",
            source.display(),
            destination.display()
        )
    })?;
    output
        .flush()
        .map_err(|error| format!("flush {} failed: {error}", destination.display()))?;
    flush_file(&output)
}

fn flush_file(file: &fs::File) -> Result<(), String> {
    file.sync_all()
        .map_err(|error| format!("flush file failed: {error}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn FlushFileBuffers(file: *mut std::ffi::c_void) -> i32;
        }
        let ok = unsafe { FlushFileBuffers(file.as_raw_handle() as *mut std::ffi::c_void) };
        if ok == 0 {
            return Err(format!(
                "FlushFileBuffers failed: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

fn replace_path(source: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn ReplaceFileW(
                replaced: *const u16,
                replacement: *const u16,
                backup: *const u16,
                flags: u32,
                exclude: *mut std::ffi::c_void,
                reserved: *mut std::ffi::c_void,
            ) -> i32;
        }
        let replaced: Vec<u16> = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let replacement: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        if destination.exists() {
            let ok = unsafe {
                ReplaceFileW(
                    replaced.as_ptr(),
                    replacement.as_ptr(),
                    std::ptr::null(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(format!(
                    "replace {} failed: {}",
                    destination.display(),
                    std::io::Error::last_os_error()
                ));
            }
            return Ok(());
        }
    }
    fs::rename(source, destination).map_err(|error| {
        format!(
            "replace {} with {} failed: {error}",
            destination.display(),
            source.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(tag: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "nestdesk-settings-test-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn valid_settings_json() -> String {
        serde_json::to_string(&AppSettings::default()).unwrap()
    }

    #[test]
    fn read_only_load_never_repairs_or_rotates_files() {
        let dir = test_dir("read-only");
        let main = dir.join("settings.json");
        let backup = backup_path(&main);
        fs::write(&main, b"{broken").unwrap();
        fs::write(&backup, valid_settings_json()).unwrap();
        let before_main = fs::read(&main).unwrap();
        let before_backup = fs::read(&backup).unwrap();

        let loaded = load_settings_read_only(&main);

        assert_eq!(loaded, AppSettings::default());
        assert_eq!(fs::read(&main).unwrap(), before_main);
        assert_eq!(fs::read(&backup).unwrap(), before_backup);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_from_backup_preserves_corrupt_and_rewrites_both_files() {
        let dir = test_dir("recover-backup");
        let main = dir.join("settings.json");
        let backup = backup_path(&main);
        fs::write(&main, b"{broken-main").unwrap();
        fs::write(&backup, valid_settings_json()).unwrap();

        let result = load_settings_with_recovery(&main).unwrap();

        assert_eq!(result.settings, AppSettings::default());
        match result.recovery {
            SettingsRecovery::RecoveredFromBackup { corrupt_path } => {
                assert!(corrupt_path.exists());
                assert_eq!(fs::read_to_string(corrupt_path).unwrap(), "{broken-main");
            }
            other => panic!("unexpected recovery result: {other:?}"),
        }
        assert_eq!(parse_settings(&main), Some(AppSettings::default()));
        assert_eq!(parse_settings(&backup), Some(AppSettings::default()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn recovery_with_two_bad_files_preserves_corrupt_and_returns_defaults() {
        let dir = test_dir("recover-defaults");
        let main = dir.join("settings.json");
        let backup = backup_path(&main);
        fs::write(&main, b"{broken-main").unwrap();
        fs::write(&backup, b"{broken-backup").unwrap();

        let result = load_settings_with_recovery(&main).unwrap();

        assert_eq!(result.settings, AppSettings::default());
        match result.recovery {
            SettingsRecovery::RecoveredToDefaults { corrupt_path } => {
                assert!(corrupt_path.exists());
                assert_eq!(fs::read_to_string(corrupt_path).unwrap(), "{broken-main");
            }
            other => panic!("unexpected recovery result: {other:?}"),
        }
        assert_eq!(parse_settings(&main), Some(AppSettings::default()));
        assert_eq!(parse_settings(&backup), Some(AppSettings::default()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn saved_settings_keep_only_v09_fields() {
        let dir = test_dir("v09-shape");
        let main = dir.join("settings.json");
        save_settings_atomic(&main, &AppSettings::default()).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&main).unwrap()).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["ai", "alpha", "auto_watch", "groups", "radar"]);
        let _ = fs::remove_dir_all(dir);
    }
}
