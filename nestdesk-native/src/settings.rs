// settings.rs — v2 数据兼容层：与 v0.9 Tauri 版共用 %APPDATA%\NestDesk 数据目录。
// 格式契约（settings.json 字段名/默认值/自愈顺序）逐字对齐 lib.rs v0.9，journal/history 无损。
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use crate::fs_core;

#[derive(Serialize, Deserialize, Clone)]
pub struct GroupRule {
    pub name: String,
    pub exts: Vec<String>,
}

fn radar_default_interval() -> u32 { 60 }

#[derive(Serialize, Deserialize, Clone)]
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
    fn default() -> Self { Self { enabled: false, interval_min: 60, feeds: vec![], keywords: vec![] } }
}

fn ai_default_base() -> String { "http://127.0.0.1:3065".into() }
fn ai_default_model() -> String { "gpt-4o-mini".into() }

#[derive(Serialize, Deserialize, Clone)]
pub struct AiCfg {
    #[serde(default = "ai_default_base")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "ai_default_model")]
    pub model: String,
}
impl Default for AiCfg {
    fn default() -> Self { Self { base_url: ai_default_base(), api_key: String::new(), model: ai_default_model() } }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct AppSettings {
    pub groups: Vec<GroupRule>,
    /// v0.9 各面板窗口不透明度；v2 保留字段以共用同一文件（原生化后按分区沿用）
    pub alpha: std::collections::HashMap<String, u32>,
    #[serde(default)]
    pub auto_watch: bool,
    #[serde(default)]
    pub radar: RadarCfg,
    #[serde(default)]
    pub ai: AiCfg,
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("NestDesk")
}

pub fn paths() -> (PathBuf, PathBuf, PathBuf) {
    let d = data_dir();
    (d.join("settings.json"), d.join("journal.jsonl"), d.join("history.jsonl"))
}

pub fn settings_path() -> PathBuf { paths().0 }

pub fn desktop_dir() -> PathBuf {
    // 与 v0.9 一致：用户桌面（含 OneDrive 重定向时由 shell API 语义兜底为注册表查询）
    // 简化实现：注册表 Desktop 值优先，缺省回退 %USERPROFILE%\Desktop
    #[cfg(windows)]
    {
        // HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders : Desktop (REG_EXPAND_SZ)
        if let Ok(hk) = winreg_like::open_user_shell_folders() {
            if let Some(raw) = winreg_like::get_expand_sz(&hk, "Desktop") {
                let expanded = expand_env(&raw);
                let s = String::from_utf16_lossy(&expanded);
                if !s.trim().is_empty() {
                    return PathBuf::from(s.trim());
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
        fn RegOpenKeyExW(hkey: *mut c_void, sub: *const u16, opts: u32, access: u32, out: *mut *mut c_void) -> i32;
        fn RegGetValueW(hkey: *mut c_void, sub: *const u16, name: *const u16, flags: u32, typ: *mut u32, data: *mut u8, len: *mut u32) -> i32;
        fn RegCloseKey(hkey: *mut c_void) -> i32;
    }
    pub struct Key(*mut c_void);
    impl Drop for Key {
        fn drop(&mut self) { unsafe { if !self.0.is_null() { RegCloseKey(self.0); } } }
    }
    pub fn open_user_shell_folders() -> Result<Key, i32> {
        const SUB: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders";
        let sub: Vec<u16> = SUB.encode_utf16().chain(std::iter::once(0)).collect();
        let mut k: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut k) };
        if rc != 0 { Err(rc) } else { Ok(Key(k)) }
    }
    pub fn get_expand_sz(k: &Key, name: &str) -> Option<Vec<u16>> {
        let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut typ: u32 = 0;
        let mut len: u32 = 0;
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
        let rc = unsafe { RegGetValueW(k.0, std::ptr::null(), name.as_ptr(), flags, &mut typ, std::ptr::null_mut(), &mut len) };
        if rc != 0 || len == 0 || len % 2 != 0 { return None; }
        let mut buf = vec![0u8; len as usize];
        let rc = unsafe { RegGetValueW(k.0, std::ptr::null(), name.as_ptr(), flags, &mut typ, buf.as_mut_ptr(), &mut len) };
        if rc != 0 { return None; }
        Some(u16_slice(&buf).to_vec())
    }
    fn u16_slice(b: &[u8]) -> &[u16] {
        unsafe { std::slice::from_raw_parts(b.as_ptr() as *const u16, b.len() / 2) }
    }
}

#[cfg(windows)]
fn expand_env(raw: &[u16]) -> Vec<u16> {
    // 展开 %env% 引用（REG_EXPAND_SZ 语义）
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetFolderPathW(hwnd: *mut std::ffi::c_void, csidl: i32, token: *mut std::ffi::c_void, flags: u32, path: *mut u16) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
    }
    // 先走 CSIDL_DESKTOPDIRECTORY 精确路径（同一注册表值的权威展开）
    const CSIDL_DESKTOPDIRECTORY: i32 = 0x0010;
    let mut buf = [0u16; 260];
    let rc = unsafe { SHGetFolderPathW(std::ptr::null_mut(), CSIDL_DESKTOPDIRECTORY, std::ptr::null_mut(), 0, buf.as_mut_ptr()) };
    if rc == 0 {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        return buf[..n].to_vec();
    }
    // 兜底：展开注册表原值
    let mut wide = raw.to_vec();
    if wide.last() != Some(&0) { wide.push(0); }
    let mut out = vec![0u16; 512];
    let n = unsafe { ExpandEnvironmentStringsW(wide.as_ptr(), out.as_mut_ptr(), out.len() as u32) };
    if n == 0 || n as usize > out.len() { return raw.to_vec(); }
    out[..(n as usize - 1)].to_vec()
}

pub fn settings_defaults() -> AppSettings {
    let groups: Vec<GroupRule> = fs_core::default_groups().iter()
        .map(|(n, e)| GroupRule { name: n.clone(), exts: e.clone() })
        .collect();
    let alpha = [("shelf", 254u32), ("clock", 250), ("sysmon", 250), ("note", 250), ("todo", 250)]
        .iter().map(|(k, v)| (k.to_string(), *v)).collect();
    AppSettings { groups, alpha, auto_watch: false, radar: RadarCfg::default(), ai: AiCfg::default() }
}

static SETTINGS: OnceLock<RwLock<AppSettings>> = OnceLock::new();
pub const SURFACES: [&str; 5] = ["shelf", "clock", "sysmon", "note", "todo"];

pub fn init_settings() {
    if SETTINGS.get().is_some() { return; }
    let path = settings_path();
    let bak = path.with_extension("json.bak");
    let parse = |p: &PathBuf| fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<AppSettings>(&s).ok());
    let base = if path.exists() {
        parse(&path).or_else(|| if bak.exists() { parse(&bak) } else { None })
            .unwrap_or_else(settings_defaults)
    } else {
        settings_defaults()
    };
    let mut s = base;
    if !s.groups.iter().any(|g| g.name == "其他") {
        s.groups.push(GroupRule { name: "其他".into(), exts: vec![] });
    }
    for k in SURFACES {
        s.alpha.entry(k.to_string()).or_insert(250);
    }
    let _ = SETTINGS.set(RwLock::new(s));
    save_settings_file();
}

pub fn current_settings() -> AppSettings {
    SETTINGS.get().map(|r| r.read().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_else(settings_defaults)
}

pub fn save_settings_file() {
    if let Some(r) = SETTINGS.get() {
        let s = r.read().unwrap_or_else(|e| e.into_inner()).clone();
        if let Ok(txt) = serde_json::to_string_pretty(&s) {
            let tmp = settings_path().with_extension("json.tmp");
            let main = settings_path();
            let bak = settings_path().with_extension("json.bak");
            // 首次运行时数据目录可能不存在（v0.9 依赖外部创建，v2 自建）
            if let Some(par) = main.parent() {
                let _ = fs::create_dir_all(par);
            }
            if fs::write(&tmp, txt).is_err() { return; }
            if main.exists() { let _ = fs::copy(&main, &bak); }
            let _ = fs::rename(&tmp, &main);
        }
    }
}

pub fn update_settings(f: impl FnOnce(&mut AppSettings)) {
    if let Some(r) = SETTINGS.get() {
        let mut w = r.write().unwrap_or_else(|e| e.into_inner());
        f(&mut w);
        drop(w);
        save_settings_file();
    }
}

/// 与 v0.9 real_cfg() 完全一致的事务配置
pub fn real_cfg() -> fs_core::Config {
    let s = current_settings();
    let groups: Vec<(String, Vec<String>)> = s.groups.into_iter().map(|g| (g.name, g.exts)).collect();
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
