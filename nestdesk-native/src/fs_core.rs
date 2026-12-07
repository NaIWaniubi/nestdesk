// fs_core.rs — 归档/分类/journal/复原核心逻辑。纯文件系统，无 tauri 依赖，可独立自测。
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_DOWNLOAD_BYTES: u64 = 100 * 1024 * 1024;
const MAX_TREE_DEPTH: usize = 64;
const MAX_TREE_NODES: u64 = 100_000;
const WINDOWS_ILLEGAL: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileExW(existing: *const u16, new_name: *const u16, flags: u32) -> i32;
    fn LockFileEx(
        file: *mut c_void,
        flags: u32,
        reserved: u32,
        bytes_low: u32,
        bytes_high: u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn UnlockFileEx(
        file: *mut c_void,
        reserved: u32,
        bytes_low: u32,
        bytes_high: u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn GetFileInformationByHandle(file: *mut c_void, info: *mut ByHandleFileInformation) -> i32;
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct ByHandleFileInformation {
    file_attributes: u32,
    creation_time: WinFileTime,
    last_access_time: WinFileTime,
    last_write_time: WinFileTime,
    volume_serial_number: u32,
    file_size_high: u32,
    file_size_low: u32,
    number_of_links: u32,
    file_index_high: u32,
    file_index_low: u32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct WinFileTime {
    dw_low_date_time: u32,
    dw_high_date_time: u32,
}

#[derive(Clone)]
pub struct Config {
    pub desktop: PathBuf,                           // 散落文件来源
    pub inbox_root: PathBuf,                        // 归档目标根（Nest/收件箱）
    pub journal: PathBuf,                           // 事务日志（JSONL，append）
    pub groups: Option<Vec<(String, Vec<String>)>>, // 控制台自定义分组表；None=内置默认
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    pub batch: String,
    pub old: String,
    pub new: String,
    pub ts: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Moved {
    pub old: String,
    pub new: String,
    pub group: String,
}
#[derive(Serialize, Clone, Debug)]
pub struct Failed {
    pub path: String,
    pub reason: String,
}
#[derive(Serialize, Clone, Debug)]
pub struct IngestResult {
    pub batch: String,
    pub moved: Vec<Moved>,
    pub failed: Vec<Failed>,
}
#[derive(Serialize, Clone, Debug)]
pub struct UndoReport {
    pub restored: usize,
    pub renamed: usize,
    pub restored_bytes: u64,
    pub missing: Vec<String>,
    pub batches_left: usize,
}

/// 内置默认分组（= 分类体系底稿，控制台可增删改）
pub fn default_groups() -> Vec<(String, Vec<String>)> {
    vec![
        (
            "图片".to_string(),
            [
                "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "tiff", "heic",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ),
        (
            "文档".to_string(),
            vec![
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "rtf", "csv",
                "epub", "odt",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ),
        (
            "压缩包".to_string(),
            ["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "iso"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        (
            "安装包".to_string(),
            ["exe", "msi", "appx", "msix"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        (
            "视频".to_string(),
            ["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        (
            "音频".to_string(),
            ["mp3", "wav", "flac", "aac", "ogg", "m4a"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
        (
            "代码".to_string(),
            vec![
                "js", "ts", "tsx", "jsx", "json", "rs", "py", "go", "java", "c", "h", "cpp", "cs",
                "html", "css", "sh", "bat", "ps1", "sql", "toml", "yaml", "yml",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ),
        ("文件夹".to_string(), vec![]),
        ("其他".to_string(), vec![]),
    ]
}

/// 按控制台配置的分组表归类；无匹配 → 「其他」（或表尾）
pub fn group_resolve(p: &Path, groups: &[(String, Vec<String>)]) -> String {
    if p.is_dir() {
        return if groups.iter().any(|(n, _)| n == "文件夹") {
            "文件夹".to_string()
        } else {
            groups
                .last()
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| "其他".into())
        };
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    if let Some(e) = ext {
        for (n, exts) in groups {
            if exts.contains(&e) {
                return n.clone();
            }
        }
    }
    if groups.iter().any(|(n, _)| n == "其他") {
        "其他".to_string()
    } else {
        groups
            .last()
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| "其他".into())
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static ID_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{prefix}-{}-{}-{}-{}",
        now_ms(),
        std::process::id(),
        nanos,
        ID_SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

fn is_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.starts_with("COM")
            && upper.len() == 4
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
        || (upper.starts_with("LPT")
            && upper.len() == 4
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

fn valid_windows_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains("..")
        && name.chars().count() <= 255
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !name
            .chars()
            .any(|c| c.is_control() || WINDOWS_ILLEGAL.contains(&c))
        && !is_reserved_device_name(name)
}

fn is_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        (meta.file_attributes() & 0x0000_0400) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// Reject reparse points in every existing component of `path`. Checking only
/// the canonicalized final directory is insufficient because canonicalization
/// follows junctions and hides the original link.
fn reject_reparse_path(path: &Path) -> std::io::Result<()> {
    let mut existing = Vec::new();
    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => existing.push((ancestor, meta)),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    for (ancestor, meta) in existing.into_iter().rev() {
        if is_reparse(&meta) {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                format!("reparse point is not allowed: {}", ancestor.display()),
            ));
        }
    }
    Ok(())
}

fn canonical_inbox(cfg: &Config) -> std::io::Result<PathBuf> {
    reject_reparse_path(&cfg.inbox_root)?;
    fs::create_dir_all(&cfg.inbox_root)?;
    reject_reparse_path(&cfg.inbox_root)?;
    let root = fs::canonicalize(&cfg.inbox_root)?;
    reject_reparse_path(&root)?;
    let meta = fs::symlink_metadata(&root)?;
    if !meta.is_dir() || is_reparse(&meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "inbox root must be a real directory",
        ));
    }
    Ok(root)
}

struct TempFile {
    path: PathBuf,
    armed: bool,
}

impl TempFile {
    fn create_near(dir: &Path, prefix: &str) -> std::io::Result<(Self, fs::File)> {
        reject_reparse_path(dir)?;
        fs::create_dir_all(dir)?;
        reject_reparse_path(dir)?;
        for _ in 0..128 {
            let path = dir.join(format!("{prefix}-{}.tmp", unique_id("tmp")));
            match fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
            {
                Ok(f) => return Ok((Self { path, armed: true }, f)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "could not allocate unique temporary file",
        ))
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn rename_no_replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    if fs::symlink_metadata(dst).is_ok() {
        return Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "destination already exists",
        ));
    }
    #[cfg(windows)]
    unsafe {
        if MoveFileExW(wide(src).as_ptr(), wide(dst).as_ptr(), 0) != 0 {
            return Ok(());
        }
        Err(std::io::Error::last_os_error())
    }
    #[cfg(not(windows))]
    {
        match fs::symlink_metadata(dst) {
            Ok(_) => Err(std::io::Error::new(
                ErrorKind::AlreadyExists,
                "destination already exists",
            )),
            Err(e) if e.kind() == ErrorKind::NotFound => fs::rename(src, dst),
            Err(e) => Err(e),
        }
    }
}

static MOVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn move_to_unique(src: &Path, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let _g = MOVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for _ in 0..10_000 {
        let dst = unique_dest(dir, name);
        match move_any(src, &dst) {
            Ok(()) => return Ok(dst),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "too many destination collisions",
    ))
}

fn download_name_from_url(url: &str) -> std::io::Result<String> {
    let no_query = url.split(['?', '#']).next().unwrap_or(url);
    let raw = no_query.split('/').rfind(|s| !s.is_empty()).unwrap_or("");
    let name = if raw.is_empty() {
        format!("download-{}.bin", unique_id("file"))
    } else {
        raw.to_string()
    };
    if !valid_windows_name(&name) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "URL filename contains forbidden or reserved characters",
        ));
    }
    Ok(name)
}

fn split_name(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

pub fn unique_dest(dir: &Path, name: &str) -> PathBuf {
    let (mut stem, ext) = split_name(name);
    let budget =
        250usize.saturating_sub(dir.to_string_lossy().chars().count() + ext.chars().count() + 10);
    if budget >= 8 && stem.chars().count() > budget {
        stem = stem.chars().take(budget).collect();
    }
    let cand = dir.join(format!("{stem}{ext}"));
    if cand.exists() {
        let mut i = 2u32;
        loop {
            if i <= 10_000 {
                let c = dir.join(format!("{stem} ({i}){ext}"));
                if !c.exists() {
                    return c;
                }
                i += 1;
            } else {
                let c = dir.join(format!("{stem}-{}{ext}", unique_id("collision")));
                if !c.exists() {
                    return c;
                }
            }
        }
    }
    cand
}

fn sha256_checked(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || is_reparse(&meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "not a regular non-reparse file",
        ));
    }
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1 << 16];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileSnapshot {
    len: u64,
    modified: Option<SystemTime>,
    sha: String,
}

fn snapshot_file(path: &Path) -> std::io::Result<FileSnapshot> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || is_reparse(&meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "source is not a regular non-reparse file",
        ));
    }
    Ok(FileSnapshot {
        len: meta.len(),
        modified: meta.modified().ok(),
        sha: sha256_checked(path)?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeEntry {
    rel: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    sha: String,
}

struct WalkBudget {
    nodes: u64,
}

#[cfg(test)]
fn hash_tree(root: &Path, base: &Path, out: &mut Vec<(PathBuf, String)>) -> std::io::Result<()> {
    let mut detailed = Vec::new();
    hash_tree_inner(root, base, 0, &mut WalkBudget { nodes: 0 }, &mut detailed)?;
    out.extend(detailed.into_iter().map(|e| (e.rel, e.sha)));
    Ok(())
}

fn hash_tree_detailed(root: &Path) -> std::io::Result<Vec<TreeEntry>> {
    let mut out = Vec::new();
    hash_tree_inner(root, root, 0, &mut WalkBudget { nodes: 0 }, &mut out)?;
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

fn hash_tree_inner(
    root: &Path,
    base: &Path,
    depth: usize,
    budget: &mut WalkBudget,
    out: &mut Vec<TreeEntry>,
) -> std::io::Result<()> {
    if depth > MAX_TREE_DEPTH {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "directory tree exceeds depth limit",
        ));
    }
    let meta = fs::symlink_metadata(root)?;
    if is_reparse(&meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "reparse points are not moved",
        ));
    }
    if meta.is_file() {
        budget.nodes += 1;
        if budget.nodes > MAX_TREE_NODES {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "directory tree exceeds node limit",
            ));
        }
        out.push(TreeEntry {
            rel: root.strip_prefix(base).unwrap_or(root).to_path_buf(),
            len: meta.len(),
            modified: meta.modified().ok(),
            sha: sha256_checked(root)?,
        });
        return Ok(());
    }
    if !meta.is_dir() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "unsupported file type",
        ));
    }
    for e in fs::read_dir(root)? {
        let e = e?;
        hash_tree_inner(&e.path(), base, depth + 1, budget, out)?;
    }
    Ok(())
}

fn copy_tree_contents(
    src: &Path,
    dst: &Path,
    depth: usize,
    budget: &mut WalkBudget,
) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if is_reparse(&meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "reparse points are not copied",
        ));
    }
    if !meta.is_dir() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "expected directory",
        ));
    }
    if depth > MAX_TREE_DEPTH {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "directory tree exceeds depth limit",
        ));
    }
    for e in fs::read_dir(src)? {
        let e = e?;
        let child_src = e.path();
        let child_dst = dst.join(e.file_name());
        let child_meta = fs::symlink_metadata(&child_src)?;
        if is_reparse(&child_meta) {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "reparse points are not copied",
            ));
        }
        if child_meta.is_dir() {
            fs::create_dir(&child_dst)?;
            copy_tree_contents(&child_src, &child_dst, depth + 1, budget)?;
        } else {
            copy_file_create_new(&child_src, &child_dst, &child_meta, budget)?;
        }
    }
    Ok(())
}

fn copy_file_create_new(
    src: &Path,
    dst: &Path,
    meta: &fs::Metadata,
    budget: &mut WalkBudget,
) -> std::io::Result<()> {
    if !meta.is_file() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "unsupported file type",
        ));
    }
    budget.nodes += 1;
    if budget.nodes > MAX_TREE_NODES {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "directory tree exceeds node limit",
        ));
    }
    let mut input = fs::File::open(src)?;
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dst)?;
    let copied = (|| {
        std::io::copy(&mut input, &mut output)?;
        if let Ok(modified) = meta.modified() {
            let times = fs::FileTimes::new().set_modified(modified);
            output.set_times(times)?;
        }
        output.sync_all()
    })();
    if let Err(e) = copied {
        drop(output);
        let _ = fs::remove_file(dst);
        return Err(e);
    }
    Ok(())
}

/// Move without ever replacing an existing destination. Cross-volume copies are verified
/// against a source snapshot and the source is hashed again immediately before deletion.
fn move_any(src: &Path, dst: &Path) -> std::io::Result<()> {
    reject_reparse_path(src)?;
    if let Some(parent) = dst.parent() {
        reject_reparse_path(parent)?;
    }
    let src_meta = fs::symlink_metadata(src)?;
    if is_reparse(&src_meta) {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "reparse points are not moved",
        ));
    }
    if fs::symlink_metadata(dst).is_ok() {
        return Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "destination already exists",
        ));
    }
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p)?;
        reject_reparse_path(p)?;
    }
    match rename_no_replace(src, dst) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(e),
        Err(_) => {}
    }

    if src_meta.is_dir() {
        let before = hash_tree_detailed(src)?;
        fs::create_dir(dst)?;
        if let Err(e) = copy_tree_contents(src, dst, 0, &mut WalkBudget { nodes: 0 }) {
            let _ = fs::remove_dir_all(dst);
            return Err(e);
        }
        let after = hash_tree_detailed(dst)?;
        if before != after {
            let _ = fs::remove_dir_all(dst);
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "tree verification failed; source kept",
            ));
        }
        if hash_tree_detailed(src)? != before {
            let _ = fs::remove_dir_all(dst);
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "source changed during copy; source kept",
            ));
        }
    } else if src_meta.is_file() {
        let before = snapshot_file(src)?;
        copy_file_create_new(src, dst, &src_meta, &mut WalkBudget { nodes: 0 })?;
        if snapshot_file(dst)? != before {
            let _ = fs::remove_file(dst);
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "hash verification failed; source kept",
            ));
        }
        if snapshot_file(src)? != before {
            let _ = fs::remove_file(dst);
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "source changed during copy; source kept",
            ));
        }
    } else {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "unsupported source type",
        ));
    }

    let removed = if src_meta.is_dir() {
        fs::remove_dir_all(src)
    } else {
        fs::remove_file(src)
    };
    removed.map_err(|e| {
        std::io::Error::new(
            e.kind(),
            format!("copy verified but source delete failed (both copies kept): {e}"),
        )
    })
}

// journal 读-改-写与并发 append 的互斥锁：undo 期间禁止新条目插入，避免整体重写丢行。
static JOURNAL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static HISTORY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct WinOverlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: *mut c_void,
}

struct FileLock {
    file: File,
    #[cfg(windows)]
    overlapped: WinOverlapped,
}
impl FileLock {
    fn acquire(path: &Path) -> std::io::Result<Self> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        #[cfg(windows)]
        {
            let mut overlapped = WinOverlapped::default();
            unsafe {
                if LockFileEx(
                    file.as_raw_handle() as *mut c_void,
                    0x0000_0002,
                    0,
                    1,
                    0,
                    &mut overlapped as *mut WinOverlapped as *mut c_void,
                ) == 0
                {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(Self { file, overlapped })
        }
        #[cfg(not(windows))]
        Ok(Self { file })
    }
}
impl Drop for FileLock {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            UnlockFileEx(
                self.file.as_raw_handle() as *mut c_void,
                0,
                1,
                0,
                &mut self.overlapped as *mut WinOverlapped as *mut c_void,
            );
        }
    }
}

fn lock_path_for(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{name}.lock"))
}

struct JournalGuard {
    _local: std::sync::MutexGuard<'static, ()>,
    _lock: FileLock,
}

fn journal_guard(path: &Path) -> std::io::Result<JournalGuard> {
    let local = JOURNAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let lock = FileLock::acquire(&lock_path_for(path))?;
    Ok(JournalGuard {
        _local: local,
        _lock: lock,
    })
}

pub fn read_entries(cfg: &Config) -> Vec<Entry> {
    match read_entries_checked(cfg) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("journal read failed ({}): {e}", cfg.journal.display());
            Vec::new()
        }
    }
}

fn read_entries_checked(cfg: &Config) -> std::io::Result<Vec<Entry>> {
    let _g = journal_guard(&cfg.journal)?;
    read_entries_unlocked(cfg)
}

fn read_entries_unlocked(cfg: &Config) -> std::io::Result<Vec<Entry>> {
    let data = match fs::read(&cfg.journal) {
        Ok(v) => v,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8(data).map_err(|e| {
        std::io::Error::new(ErrorKind::InvalidData, format!("journal is not UTF-8: {e}"))
    })?;
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let entry: Entry = serde_json::from_str(line).map_err(|e| {
            std::io::Error::new(
                ErrorKind::InvalidData,
                format!("journal line {} is invalid: {e}", idx + 1),
            )
        })?;
        out.push(entry);
    }
    Ok(out)
}

// ---------- 周报事件（独立于 journal：撤销后仍保留历史） ----------
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HistEvent {
    pub ts: u64,
    pub kind: String,
    pub count: usize,
    pub bytes: u64,
    pub group: String,
}

fn history_path(cfg: &Config) -> PathBuf {
    cfg.journal.with_file_name("history.jsonl")
}

fn append_history(cfg: &Config, events: &[HistEvent]) -> std::io::Result<()> {
    if events.is_empty() {
        return Ok(());
    }
    let _local = HISTORY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = history_path(cfg);
    let _lock = FileLock::acquire(&lock_path_for(&path))?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    for e in events {
        let line =
            serde_json::to_vec(e).map_err(|e| std::io::Error::new(ErrorKind::InvalidInput, e))?;
        f.write_all(&line)?;
        f.write_all(b"\n")?;
    }
    f.flush()?;
    f.sync_all()
}

fn read_history(cfg: &Config) -> Vec<HistEvent> {
    let Ok(data) = std::fs::read_to_string(history_path(cfg)) else {
        return Vec::new();
    };
    data.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn file_size(p: &Path) -> u64 {
    fs::symlink_metadata(p).map(|m| m.len()).unwrap_or(0)
}

#[derive(Serialize, Clone, Debug)]
pub struct WeeklyReport {
    pub since_ms: u64,
    pub archived_files: usize,
    pub archived_bytes: u64,
    pub undo_files: usize,
    pub undo_bytes: u64,
    pub dup_saved_bytes: u64,
    pub groups: Vec<(String, usize, u64)>,
    pub daily: Vec<(u64, usize, u64)>,
}

/// 近 7 天归档周报：归档数/字节/Top 分组/重复清理节省/复原数。
pub fn weekly_report(cfg: &Config) -> WeeklyReport {
    let now = now_ms();
    let since = now.saturating_sub(7 * 86_400_000);
    let mut groups: HashMap<String, (usize, u64)> = HashMap::new();
    let mut daily: std::collections::BTreeMap<u64, (usize, u64)> =
        std::collections::BTreeMap::new();
    let mut archived_files = 0usize;
    let mut archived_bytes = 0u64;
    let mut undo_files = 0usize;
    let mut undo_bytes = 0u64;
    let mut dup_saved_bytes = 0u64;
    for e in read_history(cfg) {
        if e.ts < since {
            continue;
        }
        let day = e.ts / 86_400_000;
        match e.kind.as_str() {
            "archive" | "download" | "dup" => {
                archived_files += e.count;
                archived_bytes += e.bytes;
                let g = groups.entry(e.group.clone()).or_insert((0, 0));
                g.0 += e.count;
                g.1 += e.bytes;
                let d = daily.entry(day).or_insert((0, 0));
                d.0 += e.count;
                d.1 += e.bytes;
                if e.kind == "dup" {
                    dup_saved_bytes += e.bytes;
                }
            }
            "undo" => {
                undo_files += e.count;
                undo_bytes += e.bytes;
            }
            _ => {}
        }
    }
    let mut groups: Vec<(String, usize, u64)> =
        groups.into_iter().map(|(g, (c, b))| (g, c, b)).collect();
    groups.sort_by(|a, b| b.2.cmp(&a.2));
    let daily = daily.into_iter().map(|(d, (c, b))| (d, c, b)).collect();
    WeeklyReport {
        since_ms: since,
        archived_files,
        archived_bytes,
        undo_files,
        undo_bytes,
        dup_saved_bytes,
        groups,
        daily,
    }
}

fn append_entries(cfg: &Config, entries: &[Entry]) -> std::io::Result<()> {
    let _g = journal_guard(&cfg.journal)?;
    if let Some(p) = cfg.journal.parent() {
        fs::create_dir_all(p)?;
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&cfg.journal)?;
    let original_len = f.metadata()?.len();
    for e in entries {
        let line =
            serde_json::to_vec(e).map_err(|e| std::io::Error::new(ErrorKind::InvalidInput, e))?;
        if let Err(err) = f.write_all(&line).and_then(|_| f.write_all(b"\n")) {
            let _ = f.set_len(original_len);
            return Err(err);
        }
    }
    f.flush()?;
    f.sync_all()
}

/// S-B: http(s) download-to-grid. The body is streamed to a unique create_new temp file,
/// aborted by PowerShell at 100MB, and hard-killed by Rust at 120s.
pub fn save_url(cfg: &Config, groups: &[(String, Vec<String>)], url: &str) -> IngestResult {
    let batch = unique_id("url");
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        failed.push(Failed {
            path: url.to_string(),
            reason: String::from("not an http(s) link"),
        });
        return IngestResult {
            batch,
            moved,
            failed,
        };
    }
    let name = match download_name_from_url(url) {
        Ok(n) => n,
        Err(e) => {
            failed.push(Failed {
                path: url.to_string(),
                reason: e.to_string(),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    };
    let group = group_resolve(&PathBuf::from(&name), groups);
    let inbox = match canonical_inbox(cfg) {
        Ok(p) => p,
        Err(e) => {
            failed.push(Failed {
                path: url.to_string(),
                reason: format!("invalid inbox root: {e}"),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    };
    let dest_dir = inbox.join(safe_group(&group));
    let (mut tmp, tmp_file) = match TempFile::create_near(&dest_dir, "nestdesk-download") {
        Ok(v) => v,
        Err(e) => {
            failed.push(Failed {
                path: url.to_string(),
                reason: format!("cannot create target dir/temp file: {e}"),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    };
    drop(tmp_file);
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; Add-Type -AssemblyName System.Net.Http; $u=[Console]::In.ReadLine(); $p=[Console]::In.ReadLine(); try {{ $c=New-Object System.Net.Http.HttpClient; $r=$c.GetAsync($u,[System.Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult(); if(-not $r.IsSuccessStatusCode){{exit 4}}; $i=$r.Content.ReadAsStreamAsync().GetAwaiter().GetResult(); $o=[IO.File]::Create($p); $b=New-Object byte[] 65536; $n=0; $total=0L; while(($n=$i.Read($b,0,$b.Length)) -gt 0){{ $total += $n; if($total -gt {MAX_DOWNLOAD_BYTES}){{ exit 5 }}; $o.Write($b,0,$n) }}; $o.Dispose(); $i.Dispose(); $c.Dispose() }} catch {{ exit 3 }}"
    );
    let mut child = match std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            failed.push(Failed {
                path: url.to_string(),
                reason: format!("spawn failed: {e}"),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    };
    {
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            failed.push(Failed {
                path: url.to_string(),
                reason: "stdin unavailable".into(),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        };
        if let Err(e) =
            writeln!(stdin, "{url}").and_then(|_| writeln!(stdin, "{}", tmp.path.display()))
        {
            let _ = child.kill();
            let _ = child.wait();
            failed.push(Failed {
                path: url.to_string(),
                reason: format!("write download input failed: {e}"),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    if !matches!(status, Some(s) if s.success()) {
        let reason = match status {
            None => "download timeout (120s), killed".to_string(),
            Some(s) if s.code() == Some(5) => "over 100MB, aborted".to_string(),
            Some(s) => format!("download failed (exit {:?})", s.code()),
        };
        failed.push(Failed {
            path: url.to_string(),
            reason,
        });
        return IngestResult {
            batch,
            moved,
            failed,
        };
    }
    match fs::metadata(&tmp.path) {
        Ok(m) if m.len() > MAX_DOWNLOAD_BYTES => {
            failed.push(Failed {
                path: url.to_string(),
                reason: "over 100MB, skipped".into(),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
        Ok(_) => {}
        Err(e) => {
            failed.push(Failed {
                path: url.to_string(),
                reason: format!("download output missing: {e}"),
            });
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    }
    let dest = loop {
        let candidate = unique_dest(&dest_dir, &name);
        match rename_no_replace(&tmp.path, &candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => {
                failed.push(Failed {
                    path: url.to_string(),
                    reason: format!("move into inbox failed: {e}"),
                });
                return IngestResult {
                    batch,
                    moved,
                    failed,
                };
            }
        }
    };
    tmp.disarm();
    let new = dest.to_string_lossy().to_string();
    let entry = Entry {
        batch: batch.clone(),
        old: format!("@url|{url}"),
        new: new.clone(),
        ts: now_ms(),
    };
    if let Err(e) = append_entries(cfg, std::slice::from_ref(&entry)) {
        let cleanup = fs::remove_file(&dest);
        let reason = match cleanup {
            Ok(()) => format!("downloaded but journal write failed; landing removed: {e}"),
            Err(clean) => format!("downloaded but journal write failed; landing ALSO could not be removed: {e}; cleanup: {clean}"),
        };
        failed.push(Failed { path: new, reason });
        return IngestResult {
            batch,
            moved,
            failed,
        };
    }
    moved.push(Moved {
        old: url.to_string(),
        new: new.clone(),
        group: group.clone(),
    });
    if let Err(e) = append_history(
        cfg,
        &[HistEvent {
            ts: now_ms(),
            kind: "download".into(),
            count: 1,
            bytes: file_size(&dest),
            group,
        }],
    ) {
        failed.push(Failed {
            path: new,
            reason: format!("download journaled but history append failed: {e}"),
        });
    }
    IngestResult {
        batch,
        moved,
        failed,
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewStatus {
    Ready,
    Skip,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct PreviewItem {
    pub source: String,
    pub group: Option<String>,
    pub destination: Option<String>,
    pub size_bytes: u64,
    pub status: PreviewStatus,
    pub reason: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct IngestPreview {
    pub items: Vec<PreviewItem>,
    pub ready: usize,
    pub skipped: usize,
    pub total_bytes: u64,
}

pub fn preview_directory(root: &Path, max_entries: usize) -> std::io::Result<Vec<String>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    reject_reparse_path(root)?;
    if !fs::metadata(root)?.is_dir() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "preview source must be a directory",
        ));
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if paths.len() >= max_entries {
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "preview entry limit exceeded",
            ));
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_file() && !is_reparse(&meta) {
            paths.push(path.to_string_lossy().into_owned());
        }
    }
    Ok(paths)
}

/// Read-only archive preview. This function never creates directories or writes journals.
pub fn preview_ingest(cfg: &Config, paths: &[String]) -> IngestPreview {
    let groups = cfg.groups.clone().unwrap_or_else(default_groups);
    let inbox = preview_inbox_root(&cfg.inbox_root);
    if inbox.is_none() {
        let items: Vec<_> = paths
            .iter()
            .map(|source| PreviewItem {
                source: source.clone(),
                group: None,
                destination: None,
                size_bytes: 0,
                status: PreviewStatus::Skip,
                reason: Some("归档目标路径包含重解析点或无法解析".into()),
            })
            .collect();
        return IngestPreview {
            skipped: items.len(),
            items,
            ready: 0,
            total_bytes: 0,
        };
    }
    let inbox = inbox.unwrap();
    let mut reserved = HashSet::<PathBuf>::new();
    let mut items = Vec::with_capacity(paths.len());
    let mut ready = 0usize;
    let mut skipped = 0usize;
    let mut total_bytes = 0u64;

    for source in paths {
        if let Some(url) = source.strip_prefix("@url|") {
            let name = match download_name_from_url(url) {
                Ok(name) => name,
                Err(error) => {
                    skipped += 1;
                    items.push(PreviewItem {
                        source: source.clone(),
                        group: None,
                        destination: None,
                        size_bytes: 0,
                        status: PreviewStatus::Skip,
                        reason: Some(format!("下载地址不可预演: {error}")),
                    });
                    continue;
                }
            };
            let group = group_resolve(Path::new(&name), &groups);
            let target_dir = cfg.inbox_root.join(safe_group(&group));
            if let Err(error) = reject_reparse_path(&target_dir) {
                skipped += 1;
                items.push(PreviewItem {
                    source: source.clone(),
                    group: Some(group),
                    destination: None,
                    size_bytes: 0,
                    status: PreviewStatus::Skip,
                    reason: Some(format!("归档目标路径不可安全访问: {error}")),
                });
                continue;
            }
            let destination = preview_unique_destination(&target_dir, &name, &mut reserved);
            let renamed = destination
                .file_name()
                .is_some_and(|file_name| file_name.to_string_lossy() != name);
            ready += 1;
            items.push(PreviewItem {
                source: source.clone(),
                group: Some(group),
                destination: Some(destination.to_string_lossy().into_owned()),
                size_bytes: 0,
                status: PreviewStatus::Ready,
                reason: Some(if renamed {
                    format!(
                        "在线下载，体积未知；目标重名，将另存为 {}",
                        destination
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                } else {
                    "在线下载，文件体积未知".into()
                }),
            });
            continue;
        }
        let path = PathBuf::from(source);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) => {
                skipped += 1;
                items.push(PreviewItem {
                    source: source.clone(),
                    group: None,
                    destination: None,
                    size_bytes: 0,
                    status: PreviewStatus::Skip,
                    reason: Some(format!("文件不存在或不可读取: {error}")),
                });
                continue;
            }
        };
        if is_reparse(&meta) {
            skipped += 1;
            items.push(PreviewItem {
                source: source.clone(),
                group: None,
                destination: None,
                size_bytes: 0,
                status: PreviewStatus::Skip,
                reason: Some("拒绝移动 symlink/junction/reparse point".into()),
            });
            continue;
        }
        let canonical_source = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if canonical_source.starts_with(&inbox) {
            skipped += 1;
            items.push(PreviewItem {
                source: source.clone(),
                group: None,
                destination: None,
                size_bytes: 0,
                status: PreviewStatus::Skip,
                reason: Some("文件已在归档库中".into()),
            });
            continue;
        }
        let group = group_resolve(&path, &groups);
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
        else {
            skipped += 1;
            items.push(PreviewItem {
                source: source.clone(),
                group: Some(group),
                destination: None,
                size_bytes: 0,
                status: PreviewStatus::Skip,
                reason: Some("非法路径：无法取得文件名".into()),
            });
            continue;
        };
        let target_dir = cfg.inbox_root.join(safe_group(&group));
        if let Err(error) = reject_reparse_path(&target_dir) {
            skipped += 1;
            items.push(PreviewItem {
                source: source.clone(),
                group: Some(group),
                destination: None,
                size_bytes: 0,
                status: PreviewStatus::Skip,
                reason: Some(format!("归档目标路径不可安全访问: {error}")),
            });
            continue;
        }
        let destination = preview_unique_destination(&target_dir, &name, &mut reserved);
        let renamed = destination
            .file_name()
            .is_some_and(|file_name| file_name.to_string_lossy() != name);
        let size_bytes = if meta.is_file() { meta.len() } else { 0 };
        ready += 1;
        total_bytes = total_bytes.saturating_add(size_bytes);
        items.push(PreviewItem {
            source: source.clone(),
            group: Some(group),
            destination: Some(destination.to_string_lossy().into_owned()),
            size_bytes,
            status: PreviewStatus::Ready,
            reason: renamed.then(|| {
                format!(
                    "目标重名，将另存为 {}",
                    destination
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                )
            }),
        });
    }
    IngestPreview {
        items,
        ready,
        skipped,
        total_bytes,
    }
}

fn preview_inbox_root(root: &Path) -> Option<PathBuf> {
    let mut existing = root;
    while !existing.exists() {
        existing = existing.parent()?;
    }
    if reject_reparse_path(existing).is_err() || !fs::metadata(existing).ok()?.is_dir() {
        return None;
    }
    let canonical_existing = fs::canonicalize(existing).ok()?;
    let suffix = root.strip_prefix(existing).ok()?;
    Some(canonical_existing.join(suffix))
}

fn preview_unique_destination(dir: &Path, name: &str, reserved: &mut HashSet<PathBuf>) -> PathBuf {
    let (mut stem, extension) = split_name(name);
    let budget = 250usize
        .saturating_sub(dir.to_string_lossy().chars().count() + extension.chars().count() + 10);
    if budget >= 8 && stem.chars().count() > budget {
        stem = stem.chars().take(budget).collect();
    }
    for index in 1u32..=10_000 {
        let candidate = if index == 1 {
            dir.join(format!("{stem}{extension}"))
        } else {
            dir.join(format!("{stem} ({index}){extension}"))
        };
        if !reserved.contains(&candidate) && fs::symlink_metadata(&candidate).is_err() {
            reserved.insert(candidate.clone());
            return candidate;
        }
    }
    dir.join(format!("{stem}-preview-collision{extension}"))
}

pub fn ingest(cfg: &Config, paths: Vec<String>) -> IngestResult {
    ingest_impl(cfg, paths, None)
}

/// 按调用方指定的目标分组归档（AI 语义分类建议经用户确认后走这里）。
pub fn ingest_assigned(cfg: &Config, assignments: &[(String, String)]) -> IngestResult {
    let forced: HashMap<String, String> = assignments
        .iter()
        .map(|(p, g)| (p.clone(), safe_group(g)))
        .collect();
    let paths: Vec<String> = assignments.iter().map(|(p, _)| p.clone()).collect();
    ingest_impl(cfg, paths, Some(&forced))
}

fn ingest_impl(
    cfg: &Config,
    paths: Vec<String>,
    forced: Option<&HashMap<String, String>>,
) -> IngestResult {
    let batch = unique_id("archive");
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let inbox = match canonical_inbox(cfg) {
        Ok(p) => p,
        Err(e) => {
            for p in paths {
                failed.push(Failed {
                    path: p,
                    reason: format!("invalid inbox root: {e}"),
                });
            }
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    };
    let groups = cfg.groups.clone().unwrap_or_else(default_groups);
    for p in paths {
        let src = PathBuf::from(&p);
        let name = match src.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => {
                failed.push(Failed {
                    path: p.clone(),
                    reason: "非法路径".into(),
                });
                continue;
            }
        };
        let src_meta = match fs::symlink_metadata(&src) {
            Ok(m) => m,
            Err(e) => {
                failed.push(Failed {
                    path: p.clone(),
                    reason: format!("文件不存在或不可读取: {e}"),
                });
                continue;
            }
        };
        if is_reparse(&src_meta) {
            failed.push(Failed {
                path: p.clone(),
                reason: "拒绝移动 symlink/junction/reparse point".into(),
            });
            continue;
        }
        let src_canon = fs::canonicalize(&src).unwrap_or_else(|_| src.clone());
        if src_canon.starts_with(&inbox) {
            continue;
        }
        let g = forced
            .and_then(|m| m.get(&p).cloned())
            .unwrap_or_else(|| group_resolve(&src, &groups));
        let dest_dir = inbox.join(safe_group(&g));
        let dest = match move_to_unique(&src, &dest_dir, &name) {
            Ok(d) => d,
            Err(e) => {
                failed.push(Failed {
                    path: p,
                    reason: e.to_string(),
                });
                continue;
            }
        };
        let new = dest.to_string_lossy().to_string();
        let entry = Entry {
            batch: batch.clone(),
            old: p.clone(),
            new: new.clone(),
            ts: now_ms(),
        };
        if let Err(e) = append_entries(cfg, std::slice::from_ref(&entry)) {
            match move_any(&dest, &src) {
                Ok(()) => failed.push(Failed {
                    path: p,
                    reason: format!("journal 写入失败，已回滚本次移动: {e}"),
                }),
                Err(rb) => failed.push(Failed {
                    path: p,
                    reason: format!(
                        "journal 写入失败且回滚失败（两份均保留）: {e}; rollback: {rb}"
                    ),
                }),
            }
            continue;
        }
        moved.push(Moved {
            old: p,
            new,
            group: g,
        });
    }
    let mut hist: HashMap<String, HistEvent> = HashMap::new();
    for m in &moved {
        let e = hist.entry(m.group.clone()).or_insert_with(|| HistEvent {
            ts: now_ms(),
            kind: "archive".into(),
            count: 0,
            bytes: 0,
            group: m.group.clone(),
        });
        e.count += 1;
        e.bytes += file_size(Path::new(&m.new));
    }
    if let Err(e) = append_history(cfg, &hist.into_values().collect::<Vec<_>>()) {
        failed.push(Failed {
            path: "history.jsonl".into(),
            reason: format!("archive journaled but history append failed: {e}"),
        });
    }
    IngestResult {
        batch,
        moved,
        failed,
    }
}

pub fn desktop_paths(cfg: &Config, max_entries: usize) -> std::io::Result<Vec<String>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(&cfg.desktop)? {
        let entry = entry?;
        if paths.len() >= max_entries {
            return Err(std::io::Error::new(
                ErrorKind::InvalidData,
                "desktop entry limit exceeded",
            ));
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_file() && !is_reparse(&meta) {
            paths.push(path.to_string_lossy().to_string());
        }
    }
    Ok(paths)
}

pub fn collect_desktop(cfg: &Config) -> IngestResult {
    let mut paths = Vec::new();
    if let Ok(rd) = fs::read_dir(&cfg.desktop) {
        for entry in rd.flatten() {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.is_file() && !is_reparse(&meta) {
                paths.push(entry.path().to_string_lossy().to_string());
            }
        }
    }
    ingest(cfg, paths)
}

fn write_journal_atomic(cfg: &Config, keep: &[Entry]) -> std::io::Result<()> {
    let dir = cfg.journal.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let (mut tmp, mut file) = TempFile::create_near(dir, "nestdesk-journal")?;
    for e in keep {
        let line =
            serde_json::to_vec(e).map_err(|e| std::io::Error::new(ErrorKind::InvalidInput, e))?;
        file.write_all(&line)?;
        file.write_all(b"\n")?;
    }
    file.flush()?;
    file.sync_all()?;
    drop(file);

    if cfg.journal.exists() {
        let bak = cfg.journal.with_file_name(format!(
            "{}.{}.bak",
            cfg.journal
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            unique_id("backup")
        ));
        let (mut bak_tmp, mut bak_file) = TempFile::create_near(dir, "nestdesk-journal-backup")?;
        std::io::copy(&mut fs::File::open(&cfg.journal)?, &mut bak_file)?;
        bak_file.flush()?;
        bak_file.sync_all()?;
        drop(bak_file);
        rename_no_replace(&bak_tmp.path, &bak)?;
        bak_tmp.disarm();
    }
    fs::rename(&tmp.path, &cfg.journal)?;
    tmp.disarm();
    Ok(())
}

fn undo_entries(cfg: &Config, sel: Vec<(usize, Entry)>, total: Vec<Entry>) -> UndoReport {
    let mut restored = 0usize;
    let mut renamed = 0usize;
    let mut restored_bytes = 0u64;
    let mut missing = Vec::new();
    let mut completed: HashSet<usize> = HashSet::new();
    for (idx, e) in sel.iter().rev() {
        let new_p = Path::new(&e.new);
        let new_meta = match fs::symlink_metadata(new_p) {
            Ok(m) => m,
            Err(_) => {
                missing.push(e.new.clone());
                continue;
            }
        };
        if is_reparse(&new_meta) {
            missing.push(format!("{} (reparse point; refused)", e.new));
            continue;
        }
        if e.old.starts_with("@url|") {
            let bytes = new_meta.len();
            let r = if new_meta.is_dir() {
                fs::remove_dir_all(new_p)
            } else {
                fs::remove_file(new_p)
            };
            match r {
                Ok(()) => {
                    completed.insert(*idx);
                    restored += 1;
                    restored_bytes += bytes;
                }
                Err(err) => missing.push(format!("{} ({err})", e.new)),
            }
            continue;
        }
        let old_p = Path::new(&e.old);
        if fs::symlink_metadata(old_p).is_ok() {
            let dir = old_p.parent().unwrap_or_else(|| Path::new("."));
            let name = old_p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let (stem, ext) = split_name(&name);
            let mut cand = None;
            for i in 1..=10_000 {
                let c = if i == 1 {
                    dir.join(format!("{stem} ·复原{ext}"))
                } else {
                    dir.join(format!("{stem} ·复原{i}{ext}"))
                };
                if fs::symlink_metadata(&c).is_err() {
                    cand = Some(c);
                    break;
                }
            }
            let Some(cand) = cand else {
                missing.push(e.new.clone());
                continue;
            };
            match move_any(new_p, &cand) {
                Ok(()) => {
                    completed.insert(*idx);
                    renamed += 1;
                    restored += 1;
                    restored_bytes += file_size(&cand);
                }
                Err(err) => missing.push(format!("{} ({err})", e.new)),
            }
        } else {
            match move_any(new_p, old_p) {
                Ok(()) => {
                    completed.insert(*idx);
                    restored += 1;
                    restored_bytes += file_size(old_p);
                }
                Err(err) => missing.push(format!("{} ({err})", e.new)),
            }
        }
    }
    let keep: Vec<Entry> = total
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !completed.contains(i))
        .map(|(_, e)| e)
        .collect();
    if !completed.is_empty() {
        if let Err(e) = write_journal_atomic(cfg, &keep) {
            missing.push(format!(
                "journal rewrite failed; entries retained for retry: {e}"
            ));
        }
    }
    let left: HashSet<String> = keep.iter().map(|e| e.batch.clone()).collect();
    if restored > 0 {
        if let Err(e) = append_history(
            cfg,
            &[HistEvent {
                ts: now_ms(),
                kind: "undo".into(),
                count: restored,
                bytes: restored_bytes,
                group: "复原".into(),
            }],
        ) {
            missing.push(format!("history append failed: {e}"));
        }
    }
    UndoReport {
        restored,
        renamed,
        restored_bytes,
        missing,
        batches_left: left.len(),
    }
}

pub fn undo_last(cfg: &Config) -> UndoReport {
    let _g = match journal_guard(&cfg.journal) {
        Ok(g) => g,
        Err(e) => {
            return UndoReport {
                restored: 0,
                renamed: 0,
                restored_bytes: 0,
                missing: vec![format!("journal lock failed: {e}")],
                batches_left: 0,
            }
        }
    };
    let all = match read_entries_unlocked(cfg) {
        Ok(v) => v,
        Err(e) => {
            return UndoReport {
                restored: 0,
                renamed: 0,
                restored_bytes: 0,
                missing: vec![format!("journal read failed: {e}")],
                batches_left: 0,
            }
        }
    };
    let Some(last_batch) = all.last().map(|e| e.batch.clone()) else {
        return UndoReport {
            restored: 0,
            renamed: 0,
            restored_bytes: 0,
            missing: vec![],
            batches_left: 0,
        };
    };
    let sel: Vec<(usize, Entry)> = all
        .iter()
        .enumerate()
        .filter(|(_, e)| e.batch == last_batch)
        .map(|(i, e)| (i, e.clone()))
        .collect();
    undo_entries(cfg, sel, all)
}

pub fn undo_all(cfg: &Config) -> UndoReport {
    let _g = match journal_guard(&cfg.journal) {
        Ok(g) => g,
        Err(e) => {
            return UndoReport {
                restored: 0,
                renamed: 0,
                restored_bytes: 0,
                missing: vec![format!("journal lock failed: {e}")],
                batches_left: 0,
            }
        }
    };
    let all = match read_entries_unlocked(cfg) {
        Ok(v) => v,
        Err(e) => {
            return UndoReport {
                restored: 0,
                renamed: 0,
                restored_bytes: 0,
                missing: vec![format!("journal read failed: {e}")],
                batches_left: 0,
            }
        }
    };
    undo_entries(
        cfg,
        all.iter()
            .enumerate()
            .map(|(i, e)| (i, e.clone()))
            .collect(),
        all,
    )
}

#[derive(Serialize, Clone, Debug)]
pub struct DesktopFile {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}
#[derive(Serialize, Clone, Debug)]
pub struct GroupStat {
    pub group: String,
    pub count: usize,
    pub bytes: u64,
    pub files: Vec<String>,
}
#[derive(Serialize, Clone, Debug)]
pub struct Snapshot {
    pub desktop_files: usize,
    pub desktop: Vec<DesktopFile>,
    pub inbox: Vec<GroupStat>,
    pub inbox_total: usize,
    pub journal_len: usize,
    pub journal_bytes: u64,
}

pub fn snapshot(cfg: &Config) -> Snapshot {
    let mut desktop: Vec<DesktopFile> = Vec::new();
    if let Ok(rd) = fs::read_dir(&cfg.desktop) {
        for e in rd.flatten() {
            let Ok(meta) = fs::symlink_metadata(e.path()) else {
                continue;
            };
            let is_dir = meta.is_dir();
            if is_reparse(&meta) {
                continue;
            }
            let size = if is_dir { 0 } else { meta.len() };
            desktop.push(DesktopFile {
                name: e.file_name().to_string_lossy().to_string(),
                size,
                is_dir,
            });
        }
    }
    desktop.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(b.size.cmp(&a.size)));
    let mut groups: HashMap<String, (usize, u64, Vec<String>)> = HashMap::new();
    if let Ok(rd) = fs::read_dir(&cfg.inbox_root) {
        for g in rd.flatten() {
            let gp = g.path();
            let Ok(gmeta) = fs::symlink_metadata(&gp) else {
                continue;
            };
            if !gmeta.is_dir() || is_reparse(&gmeta) {
                continue;
            }
            let name = g.file_name().to_string_lossy().to_string();
            let mut cnt = 0usize;
            let mut bytes = 0u64;
            let mut files = Vec::new();
            if let Ok(rd2) = fs::read_dir(&gp) {
                for f in rd2.flatten() {
                    let Ok(fmeta) = fs::symlink_metadata(f.path()) else {
                        continue;
                    };
                    if is_reparse(&fmeta) {
                        continue;
                    }
                    cnt += 1;
                    bytes += fmeta.len();
                    // 服务端裁剪：每格最多回传 60 条路径（UI 本来也只显示 60 条）。
                    // 2 万收件箱文件曾造成每次刷新 ~2.2MB JSON 过 IPC。
                    if files.len() < 60 {
                        files.push(f.path().to_string_lossy().to_string());
                    }
                }
            }
            files.sort();
            *groups.entry(name).or_default() = (cnt, bytes, files);
        }
    }
    let mut inbox: Vec<GroupStat> = groups
        .into_iter()
        .map(|(group, (count, bytes, files))| GroupStat {
            group,
            count,
            bytes,
            files,
        })
        .collect();
    inbox.sort_by(|a, b| b.count.cmp(&a.count));
    let journal_bytes = fs::metadata(&cfg.journal).map(|m| m.len()).unwrap_or(0);
    let journal_len = fs::File::open(&cfg.journal)
        .ok()
        .map(|f| {
            BufReader::new(f)
                .lines()
                .map_while(Result::ok)
                .filter(|l| !l.trim().is_empty())
                .count()
        })
        .unwrap_or(0);
    Snapshot {
        desktop_files: desktop.iter().filter(|d| !d.is_dir).count(),
        desktop: desktop.into_iter().take(60).collect(),
        inbox_total: inbox.iter().map(|g| g.count).sum(),
        inbox,
        journal_len,
        journal_bytes,
    }
}

// ================= v0.3 融合模块 =================

/// 领域扩展名映射（智能推荐底稿；覆盖不到的才建议新增格）
fn domain_table() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        (
            "图片",
            &[
                "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "tiff", "heic", "psd",
                "raw",
            ],
        ),
        (
            "文档",
            &[
                "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "rtf", "csv",
                "epub", "odt", "pages",
            ],
        ),
        (
            "视频",
            &[
                "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts",
            ],
        ),
        (
            "音频",
            &["mp3", "wav", "flac", "aac", "ogg", "m4a", "opus", "wma"],
        ),
        (
            "代码",
            &[
                "js", "ts", "tsx", "jsx", "json", "rs", "py", "pyw", "go", "java", "c", "h", "cpp",
                "cs", "kt", "rb", "sh", "bat", "ps1", "sql", "toml", "yaml", "yml", "xml", "html",
                "css", "vue", "svelte", "dart", "php", "lua", "asm", "pas", "gradle",
            ],
        ),
        (
            "安装包",
            &["exe", "msi", "appx", "msix", "msp", "apk", "ipa"],
        ),
        (
            "压缩包",
            &[
                "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "iso", "cab", "lzh", "tgz",
            ],
        ),
        ("CAD图纸", &["dwg", "dxf", "step", "stp", "iges", "igs"]),
        ("字体", &["ttf", "otf", "woff", "woff2", "fon"]),
        (
            "密钥与证书",
            &[
                "pfx", "key", "pem", "crt", "cert", "pub", "priv", "ssh", "asc",
            ],
        ),
        ("日志与备份", &["log", "bak", "tmp", "dump", "err", "old"]),
    ]
}

#[derive(Serialize, Clone, Debug)]
pub struct DeskItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub group: String,
}

pub fn desk_items(cfg: &Config, groups: &[(String, Vec<String>)]) -> Vec<DeskItem> {
    let mut out = Vec::new();
    let rd = |dir: &Path| -> Option<Vec<std::fs::DirEntry>> {
        std::fs::read_dir(dir)
            .ok()
            .map(|r| r.filter_map(|e| e.ok()).collect())
    };
    if let Some(es) = rd(&cfg.desktop) {
        for e in es {
            let p = e.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if is_reparse(&meta) {
                continue;
            }
            let is_dir = meta.is_dir();
            let size = if is_dir { 0 } else { meta.len() };
            out.push(DeskItem {
                path: p.to_string_lossy().to_string(),
                name: e.file_name().to_string_lossy().to_string(),
                size,
                is_dir,
                group: group_resolve(&p, groups),
            });
        }
    }
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

// ================= v0.6 桌面监听（auto-filing） =================

/// 桌面文件指纹：用来判断「文件已写完、可以搬」。
#[derive(Clone, Debug, PartialEq)]
pub struct Finger {
    pub name: String,
    pub size: u64,
    pub mtime: u64,
}

/// 不稳定/临时文件：浏览器还在写、或系统垃圾，一律不碰。
pub fn is_skip_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with('.') || lower == "desktop.ini" || lower == "thumbs.db" {
        return true;
    }
    const TAILS: [&str; 8] = [
        ".tmp",
        ".temp",
        ".part",
        ".crdownload",
        ".partial",
        ".download",
        ".!qb",
        ".aria2",
    ];
    TAILS.iter().any(|t| lower.ends_with(t))
}

/// 扫描桌面，返回 (name → Finger)，只收普通文件，并记录 Windows 稳定文件身份。
pub fn scan_desktop(desktop: &Path) -> HashMap<String, Finger> {
    let mut out = HashMap::new();
    let Ok(rd) = fs::read_dir(desktop) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = fs::symlink_metadata(&p) else {
            continue;
        };
        if !m.is_file() || is_reparse(&m) {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if is_skip_name(&name) {
            continue;
        }
        let mtime = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        remember_file_id(&p);
        out.insert(
            name.clone(),
            Finger {
                name,
                size: m.len(),
                mtime,
            },
        );
    }
    out
}

#[cfg(windows)]
fn stable_file_id(path: &Path) -> Option<(u64, u64)> {
    let file = fs::File::open(path).ok()?;
    unsafe {
        let mut info = ByHandleFileInformation::default();
        if GetFileInformationByHandle(file.as_raw_handle() as *mut c_void, &mut info) == 0 {
            return None;
        }
        Some((
            info.volume_serial_number as u64,
            ((info.file_index_high as u64) << 32) | info.file_index_low as u64,
        ))
    }
}

#[cfg(not(windows))]
fn stable_file_id(_path: &Path) -> Option<(u64, u64)> {
    None
}

static FILE_IDS: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, (u64, u64)>>> =
    std::sync::OnceLock::new();

fn remember_file_id(path: &Path) {
    let Some(id) = stable_file_id(path) else {
        return;
    };
    let ids = FILE_IDS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    if let Ok(mut ids) = ids.lock() {
        ids.insert(path.to_path_buf(), id);
    }
}

fn known_file_id(path: &Path) -> Option<(u64, u64)> {
    let ids = FILE_IDS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    ids.lock().ok().and_then(|m| m.get(path).copied())
}

/// 一次监听 tick：把「上一轮就存在且两轮指纹一致」的文件交给 ingest。
/// `prev` 由调用方保存（上一轮快照），返回本轮快照与本次收取结果。
/// 监听状态：`baseline` 是开启监听那一刻桌面上的文件（**永不自动搬走**），
/// `pending` 是之后新出现、还在等待「第二轮指纹一致」的文件。
#[derive(Clone, Debug, Default)]
pub struct WatchState {
    pub baseline: HashMap<String, Finger>,
    pub pending: HashMap<String, Finger>,
}

impl WatchState {
    /// 播种：把当前桌面全部记为基线（开启监听/重新开启时调用）。
    pub fn seed(desktop: &Path) -> Self {
        Self {
            baseline: scan_desktop(desktop),
            pending: HashMap::new(),
        }
    }
}

/// 一次监听 tick。返回新状态 + 本次收取结果（无可收时为 None）。
/// 关键不变量：**基线文件永不因为「存在且稳定」而被搬走**——只有播种后新出现的文件才会被收。
pub fn watch_once(cfg: &Config, state: &WatchState) -> (WatchState, Option<IngestResult>) {
    let cur = scan_desktop(&cfg.desktop);
    let mut next = WatchState {
        baseline: state.baseline.clone(),
        pending: HashMap::new(),
    };

    // A rename changes the directory key but not the Windows volume/file identity. Carry the
    // baseline protection to the new key; never treat a renamed baseline file as a new arrival.
    let disappeared: Vec<String> = next
        .baseline
        .keys()
        .filter(|name| !cur.contains_key(*name))
        .cloned()
        .collect();
    for new_name in cur.keys() {
        if next.baseline.contains_key(new_name) {
            continue;
        }
        let new_path = cfg.desktop.join(new_name);
        let new_id = known_file_id(&new_path);
        let mut renamed_from = None;
        for old_name in &disappeared {
            let old_id = known_file_id(&cfg.desktop.join(old_name));
            let same_identity = match (old_id, new_id) {
                (Some(a), Some(b)) => a == b && a != (0, 0),
                _ => false,
            };
            let same_fallback = (old_id.is_none() || old_id == Some((0, 0)))
                && match (state.baseline.get(old_name), cur.get(new_name)) {
                    (Some(a), Some(b)) => a.size == b.size && a.mtime == b.mtime,
                    _ => false,
                };
            if same_identity || same_fallback {
                renamed_from = Some(old_name.clone());
                break;
            }
        }
        if let Some(old_name) = renamed_from {
            if let Some(f) = next.baseline.remove(&old_name) {
                next.baseline.insert(new_name.clone(), f);
            }
        }
    }

    let mut ready: Vec<String> = Vec::new();
    for (name, f) in &cur {
        if is_skip_name(name) || next.baseline.contains_key(name) {
            continue;
        }
        match state.pending.get(name) {
            Some(old) if old.size == f.size && old.mtime == f.mtime => {
                ready.push(cfg.desktop.join(name).to_string_lossy().to_string());
            }
            _ => {
                next.pending.insert(name.clone(), f.clone());
            }
        }
    }
    if ready.is_empty() {
        return (next, None);
    }
    ready.sort();
    let res = ingest(cfg, ready);
    for m in &res.moved {
        if let Some(n) = std::path::Path::new(&m.old)
            .file_name()
            .and_then(|x| x.to_str())
        {
            next.baseline.remove(n);
            next.pending.remove(n);
        }
    }
    (next, Some(res))
}

#[derive(Serialize, Clone, Debug)]
pub struct ExtStat {
    pub ext: String,
    pub count: usize,
}
#[derive(Serialize, Clone, Debug)]
pub struct GroupRule2 {
    pub name: String,
    pub exts: Vec<String>,
}
#[derive(Serialize, Clone, Debug)]
pub struct SuggestPlan {
    pub stats: Vec<ExtStat>,
    pub suggested: Vec<GroupRule2>,
    pub reason: String,
}

/// 智能推荐：扫描桌面散落文件的扩展名分布，建议当前体系未覆盖、且达到阈值的领域格。
pub fn suggest_plan(cfg: &Config, threshold: usize) -> SuggestPlan {
    // histogram from desktop top-level files + inbox top-level files
    let mut hist: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let scan_dir = |dir: &Path, hist: &mut std::collections::BTreeMap<String, usize>| {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                let Ok(meta) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if is_reparse(&meta) {
                    continue;
                }
                if meta.is_file() {
                    if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
                        *hist.entry(ext.to_ascii_lowercase()).or_insert(0) += 1;
                    }
                }
            }
        }
    };
    scan_dir(&cfg.desktop, &mut hist);
    scan_dir(&cfg.inbox_root, &mut hist);
    let stats: Vec<ExtStat> = hist
        .into_iter()
        .map(|(e, c)| ExtStat { ext: e, count: c })
        .collect();

    // 当前体系已覆盖的扩展名集合
    let covered: std::collections::HashSet<String> = cfg
        .groups
        .clone()
        .unwrap_or_else(default_groups)
        .iter()
        .flat_map(|(_, es)| es.iter().cloned())
        .collect();
    let known_names: std::collections::HashSet<String> = cfg
        .groups
        .clone()
        .unwrap_or_else(default_groups)
        .iter()
        .map(|(n, _)| n.clone())
        .collect();

    let tbl = domain_table();
    let mut sugg: Vec<GroupRule2> = Vec::new();
    for (dom, exts) in &tbl {
        if known_names.contains(*dom) {
            continue; // 体系里已有同名格，无需推荐
        }
        let mut miss = Vec::new();
        let mut total = 0;
        for e in exts.iter() {
            if !covered.contains(*e) {
                if let Some(c) = stats.iter().find(|s| s.ext == *e) {
                    total += c.count;
                    miss.push((*e).to_string());
                }
            }
        }
        if total >= threshold && !miss.is_empty() {
            sugg.push(GroupRule2 {
                name: dom.to_string(),
                exts: miss,
            });
        }
    }
    SuggestPlan {
        suggested: sugg.clone(),
        stats,
        reason: if sugg.is_empty() {
            "当前体系已覆盖全部扩展名分布".into()
        } else {
            format!(
                "发现 {} 个未覆盖且达 {} 份的领域，建议新增格",
                sugg.len(),
                threshold
            )
        },
    }
}

// ---- journal 批次管理（勾选复原）----
#[derive(Serialize, Clone, Debug)]
pub struct BatchInfo {
    pub batch: String,
    pub ts: u64,
    pub count: usize,
    pub bytes: u64,
    pub groups: Vec<(String, usize)>,
    pub files: Vec<String>,
}

pub fn list_batches(cfg: &Config) -> Vec<BatchInfo> {
    let all = read_entries(cfg);
    let mut map: std::collections::HashMap<
        String,
        (
            u64,
            std::collections::HashMap<String, usize>,
            Vec<String>,
            u64,
        ),
    > = std::collections::HashMap::new();
    for e in &all {
        let entry = map.entry(e.batch.clone()).or_insert((
            e.ts,
            std::collections::HashMap::new(),
            Vec::new(),
            0,
        ));
        entry.0 = entry.0.max(e.ts);
        entry.3 = entry.3.saturating_add(file_size(Path::new(&e.new)));
        // 从落点路径反推真实分组（收件箱/<组>/...），而不是恒写「归档」
        let g = std::path::Path::new(&e.new)
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "归档".into());
        *entry.1.entry(g).or_insert(0) += 1;
        if entry.2.len() < 200 {
            entry.2.push(e.new.clone());
        }
    }
    let mut out: Vec<BatchInfo> = map
        .into_iter()
        .map(|(batch, (ts, groups, files, bytes))| BatchInfo {
            batch,
            ts,
            count: groups.values().sum(),
            bytes,
            groups: groups.into_iter().collect(),
            files,
        })
        .collect();
    out.sort_by(|a, b| b.ts.cmp(&a.ts));
    out
}

pub fn undo_batches(cfg: &Config, sel: Vec<String>) -> UndoReport {
    let _g = match journal_guard(&cfg.journal) {
        Ok(g) => g,
        Err(e) => {
            return UndoReport {
                restored: 0,
                renamed: 0,
                restored_bytes: 0,
                missing: vec![format!("journal lock failed: {e}")],
                batches_left: 0,
            }
        }
    };
    let all = match read_entries_unlocked(cfg) {
        Ok(v) => v,
        Err(e) => {
            return UndoReport {
                restored: 0,
                renamed: 0,
                restored_bytes: 0,
                missing: vec![format!("journal read failed: {e}")],
                batches_left: 0,
            }
        }
    };
    let sel_set: std::collections::HashSet<String> = sel.into_iter().collect();
    let chosen: Vec<(usize, Entry)> = all
        .iter()
        .enumerate()
        .filter(|(_, e)| sel_set.contains(&e.batch))
        .map(|(i, e)| (i, e.clone()))
        .collect();
    if chosen.is_empty() {
        return UndoReport {
            restored: 0,
            renamed: 0,
            restored_bytes: 0,
            missing: vec![],
            batches_left: 0,
        };
    }
    undo_entries(cfg, chosen, all)
}

// ---- 查重（Czkawka 思路：体积分组 + SHA-256）----
#[derive(Serialize, Clone, Debug)]
pub struct DupSet {
    pub sha: String,
    pub size: u64,
    pub count: usize,
    pub paths: Vec<String>,
    pub wasted: u64,
}

pub fn find_dups(root: &Path) -> Result<Vec<DupSet>, String> {
    let root_meta = fs::symlink_metadata(root).map_err(|e| format!("read_dir failed: {e}"))?;
    if !root_meta.is_dir() || is_reparse(&root_meta) {
        return Err("duplicate scan root must be a real directory".into());
    }
    fn collect_samesize(
        dir: &Path,
        depth: usize,
        nodes: &mut u64,
        sizes: &mut std::collections::HashMap<u64, Vec<String>>,
    ) -> Result<(), String> {
        if depth > MAX_TREE_DEPTH {
            return Err("directory tree exceeds depth limit".into());
        }
        let rd = fs::read_dir(dir).map_err(|e| format!("read_dir failed: {e}"))?;
        for e in rd {
            let e = e.map_err(|x| x.to_string())?;
            let p = e.path();
            if p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n == "_重复待清理")
                .unwrap_or(false)
            {
                continue;
            }
            let meta = fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
            if is_reparse(&meta) {
                continue;
            }
            if meta.is_dir() {
                collect_samesize(&p, depth + 1, nodes, sizes)?;
            } else if meta.is_file() {
                *nodes += 1;
                if *nodes > MAX_TREE_NODES {
                    return Err("directory tree exceeds node limit".into());
                }
                sizes
                    .entry(meta.len())
                    .or_default()
                    .push(p.to_string_lossy().to_string());
            }
        }
        Ok(())
    }

    let mut sizes: std::collections::HashMap<u64, Vec<String>> = HashMap::new();
    let mut nodes = 0u64;
    collect_samesize(root, 0, &mut nodes, &mut sizes)?;
    let mut sets: Vec<DupSet> = Vec::new();
    for (sz, paths) in sizes {
        if paths.len() < 2 {
            continue;
        }
        let mut by_sha: HashMap<String, Vec<String>> = HashMap::new();
        for p in &paths {
            let digest =
                sha256_checked(Path::new(p)).map_err(|e| format!("hash failed: {p}: {e}"))?;
            by_sha.entry(digest).or_default().push(p.clone());
        }
        for (sha, ps) in by_sha {
            if ps.len() < 2 {
                continue;
            }
            let wasted = ps.len().saturating_sub(1) as u64 * sz;
            sets.push(DupSet {
                sha: sha.chars().take(12).collect(),
                size: sz,
                count: ps.len(),
                paths: ps,
                wasted,
            });
        }
    }
    sets.sort_by(|a, b| b.wasted.cmp(&a.wasted));
    Ok(sets)
}

fn path_in_archive_whitelist(cfg: &Config, path: &Path) -> bool {
    let Ok(path) = fs::canonicalize(path) else {
        return false;
    };
    [&cfg.desktop, &cfg.inbox_root].into_iter().any(|root| {
        fs::canonicalize(root)
            .map(|r| path.starts_with(r))
            .unwrap_or(false)
    })
}

/// 归档重复项：移动前重新校验路径白名单、大小与完整 SHA-256；每个落点立即 journal+flush。
pub fn archive_dups(cfg: &Config, sets: &[DupSet], keep_newest: bool) -> IngestResult {
    let batch = unique_id("dup");
    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let inbox = match canonical_inbox(cfg) {
        Ok(p) => p,
        Err(e) => {
            for s in sets {
                for p in &s.paths {
                    failed.push(Failed {
                        path: p.clone(),
                        reason: format!("invalid inbox root: {e}"),
                    });
                }
            }
            return IngestResult {
                batch,
                moved,
                failed,
            };
        }
    };
    let dup_root = inbox.join("_重复待清理");
    for s in sets {
        if s.sha.is_empty() || s.sha.len() > 64 || !s.sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            for p in &s.paths {
                failed.push(Failed {
                    path: p.clone(),
                    reason: "invalid duplicate SHA token".into(),
                });
            }
            continue;
        }
        let targets: Vec<String> = if keep_newest {
            let mut sorted = s.paths.clone();
            sorted.sort_by(|a, b| {
                let ta = fs::symlink_metadata(a).and_then(|m| m.modified()).ok();
                let tb = fs::symlink_metadata(b).and_then(|m| m.modified()).ok();
                tb.cmp(&ta)
            });
            sorted.into_iter().skip(1).collect()
        } else {
            s.paths.clone()
        };
        for p in targets {
            let src = PathBuf::from(&p);
            let meta = match fs::symlink_metadata(&src) {
                Ok(m) => m,
                Err(e) => {
                    failed.push(Failed {
                        path: p.clone(),
                        reason: format!("文件已被删除或移动: {e}"),
                    });
                    continue;
                }
            };
            if !meta.is_file() || is_reparse(&meta) {
                failed.push(Failed {
                    path: p.clone(),
                    reason: "只允许普通非 reparse 文件".into(),
                });
                continue;
            }
            let src_canon = match fs::canonicalize(&src) {
                Ok(p) => p,
                Err(e) => {
                    failed.push(Failed {
                        path: p.clone(),
                        reason: e.to_string(),
                    });
                    continue;
                }
            };
            if src_canon.starts_with(&dup_root) {
                continue;
            }
            if !path_in_archive_whitelist(cfg, &src) {
                failed.push(Failed {
                    path: p.clone(),
                    reason: "路径不在 desktop/inbox 白名单内".into(),
                });
                continue;
            }
            if meta.len() != s.size {
                failed.push(Failed {
                    path: p.clone(),
                    reason: "重复项大小已变化，拒绝移动".into(),
                });
                continue;
            }
            let digest = match sha256_checked(&src) {
                Ok(d) => d,
                Err(e) => {
                    failed.push(Failed {
                        path: p.clone(),
                        reason: format!("重新计算 SHA 失败: {e}"),
                    });
                    continue;
                }
            };
            if !digest
                .to_ascii_lowercase()
                .starts_with(&s.sha.to_ascii_lowercase())
            {
                failed.push(Failed {
                    path: p.clone(),
                    reason: "重复项 SHA 已变化，拒绝移动".into(),
                });
                continue;
            }
            let name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let dest = match move_to_unique(&src, &dup_root.join(&s.sha), &name) {
                Ok(d) => d,
                Err(e) => {
                    failed.push(Failed {
                        path: p,
                        reason: e.to_string(),
                    });
                    continue;
                }
            };
            let landed_ok = fs::symlink_metadata(&dest)
                .map(|m| m.len() == s.size && !is_reparse(&m))
                .unwrap_or(false)
                && sha256_checked(&dest)
                    .map(|d| d.eq_ignore_ascii_case(&digest))
                    .unwrap_or(false);
            if !landed_ok {
                match move_any(&dest, &src) {
                    Ok(()) => failed.push(Failed {
                        path: p,
                        reason: "落点复验失败，已回滚本次移动".into(),
                    }),
                    Err(rb) => failed.push(Failed {
                        path: p,
                        reason: format!("落点复验失败且回滚失败（两份均保留）: {rb}"),
                    }),
                }
                continue;
            }
            let new = dest.to_string_lossy().to_string();
            let entry = Entry {
                batch: batch.clone(),
                old: p.clone(),
                new: new.clone(),
                ts: now_ms(),
            };
            if let Err(e) = append_entries(cfg, std::slice::from_ref(&entry)) {
                match move_any(&dest, &src) {
                    Ok(()) => failed.push(Failed {
                        path: p,
                        reason: format!("journal 写入失败，已回滚本次移动: {e}"),
                    }),
                    Err(rb) => failed.push(Failed {
                        path: p,
                        reason: format!(
                            "journal 写入失败且回滚失败（两份均保留）: {e}; rollback: {rb}"
                        ),
                    }),
                }
                continue;
            }
            moved.push(Moved {
                old: p,
                new,
                group: "_重复待清理".into(),
            });
        }
    }
    let mut hist: HashMap<String, HistEvent> = HashMap::new();
    for m in &moved {
        let e = hist.entry(m.group.clone()).or_insert_with(|| HistEvent {
            ts: now_ms(),
            kind: "dup".into(),
            count: 0,
            bytes: 0,
            group: m.group.clone(),
        });
        e.count += 1;
        e.bytes += file_size(Path::new(&m.new));
    }
    if let Err(e) = append_history(cfg, &hist.into_values().collect::<Vec<_>>()) {
        failed.push(Failed {
            path: "history.jsonl".into(),
            reason: format!("duplicate archive journaled but history append failed: {e}"),
        });
    }
    IngestResult {
        batch,
        moved,
        failed,
    }
}

// ---- YAML 导入导出（organize 常用子集）----
/// 组名安全化：Windows 文件名规则 + 路径穿越 + 保留设备名；非法名回落「其他」。
pub fn safe_group(name: &str) -> String {
    if name.ends_with(' ') || name.ends_with('.') {
        return "其他".to_string();
    }
    let n = name.trim();
    if valid_windows_name(n) {
        n.to_string()
    } else {
        "其他".to_string()
    }
}

fn yaml_scalar(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return Some(s[1..s.len() - 1].replace("''", "'"));
    }
    if s.starts_with('"') {
        return serde_json::from_str::<String>(s).ok();
    }
    Some(s.to_string())
}

fn clean_group_name(raw: &str) -> Option<String> {
    let n = yaml_scalar(raw)?;
    if valid_windows_name(&n) {
        Some(n)
    } else {
        None
    }
}

fn clean_ext_token(raw: &str) -> Option<String> {
    let e = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .trim_start_matches('.');
    if e.is_empty() || e.len() > 16 {
        return None;
    }
    if e.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        Some(e.to_ascii_lowercase())
    } else {
        None
    }
}

/// 去掉行内注释：仅当 `#` 位于引号/方括号之外且前面是空白（URL 里的 # 不受影响）。
fn strip_inline_comment(l: &str) -> &str {
    let mut in_q = false;
    let mut depth = 0i32;
    let mut cut = l.len();
    for (i, ch) in l.char_indices() {
        match ch {
            '"' | '\'' => in_q = !in_q,
            '[' if !in_q => depth += 1,
            ']' if !in_q => depth -= 1,
            '#' if !in_q && depth <= 0 => {
                let before = &l[..i];
                if before.is_empty() || before.ends_with(' ') || before.ends_with('\t') {
                    cut = i;
                    break;
                }
            }
            _ => {}
        }
    }
    l[..cut].trim_end()
}

/// 导出：NestDesk 子集格式，可直接复制回 organize CLI 的 rules
pub fn export_yaml(groups: &[(String, Vec<String>)]) -> String {
    let mut out = String::from("groups:\n");
    for (name, exts) in groups {
        let quoted = name.replace('\'', "''");
        out.push_str(&format!(
            "  - name: '{quoted}'\n    exts: [{}]\n",
            exts.join(", ")
        ));
    }
    out
}

/// 导入：容忍 NestDesk 子集与 organize CLI 两种布局的捕捉器
/// organize CLI 样式：rules: [ { folder: X, extensions: [png] }, ... ] 或 - createfolder: X / extensions  [png]
/// 与 export_yaml 严格互逆：`- name:` + `exts:` 必须能导回。
pub fn import_yaml(text: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut cur: Option<(String, Vec<String>)> = None;
    let flush = |cur: &mut Option<(String, Vec<String>)>, out: &mut Vec<(String, Vec<String>)>| {
        if let Some((name, mut exts)) = cur.take() {
            exts.sort();
            exts.dedup();
            out.push((name, exts));
        }
    };
    for raw in text.lines() {
        let l = strip_inline_comment(raw.trim());
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        // 文件夹名锚点：兼容 export 自身（`- name:`）与 organize（`- folder:` / `- createfolder:` / 裸 `name:`）
        let anchor = |l: &str| -> Option<String> {
            for prefix in [
                "- createfolder:",
                "- create_folder:",
                "- folder:",
                "- name:",
                "name:",
            ] {
                if let Some(rest) = l.strip_prefix(prefix) {
                    return clean_group_name(rest);
                }
            }
            None
        };
        if let Some(name) = anchor(l) {
            flush(&mut cur, &mut out);
            cur = Some((name, Vec::new()));
            continue;
        }
        // extensions / exts 两种键（export 用 exts）
        if let Some(arr) = l
            .strip_prefix("extensions:")
            .or_else(|| l.strip_prefix("exts:"))
        {
            let body = arr.trim();
            if body.starts_with('[') && body.ends_with(']') {
                let inner = body.trim_start_matches('[').trim_end_matches(']');
                for tok in inner.split([',', ' ']) {
                    if let Some(e) = clean_ext_token(tok) {
                        if let Some(g) = cur.as_mut() {
                            g.1.push(e);
                        }
                    }
                }
            }
            continue;
        }
        // 单项列表组件 - extension: png / - png
        if let Some(item) = l.strip_prefix("- ") {
            if let Some(e) = item
                .strip_prefix("extension:")
                .or_else(|| item.strip_prefix("ext:"))
            {
                if let Some(x) = clean_ext_token(e) {
                    if let Some(g) = cur.as_mut() {
                        g.1.push(x);
                    }
                }
            } else if !item.contains(':') && !item.starts_with('#') && !item.starts_with('-') {
                if let Some(x) = clean_ext_token(item) {
                    if let Some(g) = cur.as_mut() {
                        g.1.push(x);
                    }
                }
            }
        }
    }
    flush(&mut cur, &mut out);
    if out.is_empty() {
        return Err("未解析出任何合法归纳文件夹规则（需 name/folder 锚点；组名不允许包含 < > : \" / \\ | ? *、保留设备名、尾点/空格或控制字符）".into());
    }
    Ok(out)
}

#[cfg(test)]
mod security_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);
    impl TestDir {
        fn new(tag: &str) -> Self {
            let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "nestdesk-security-{tag}-{}-{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn cfg(&self) -> Config {
            Config {
                desktop: self.0.join("desktop"),
                inbox_root: self.0.join("inbox"),
                journal: self.0.join("journal.jsonl"),
                groups: None,
            }
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(windows)]
    fn make_junction(target: &Path, link: &Path) {
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("run mklink /J");
        assert!(
            output.status.success(),
            "mklink /J failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn safe_group_rejects_every_windows_unsafe_name() {
        for bad in [
            "a<b",
            "a>b",
            "a:b",
            "a\"b",
            "a/b",
            "a\\b",
            "a|b",
            "a?b",
            "a*b",
            "CON",
            "con.txt",
            "PRN",
            "AUX",
            "NUL",
            "COM1",
            "LPT9.log",
            "trailing.",
            "trailing ",
            "..",
            ".",
            "bad\u{0001}name",
        ] {
            assert_eq!(safe_group(bad), "其他", "unsafe group accepted: {bad:?}");
        }
        assert_eq!(safe_group("  图片"), "图片");
    }

    #[test]
    fn yaml_roundtrip_preserves_empty_extension_groups_and_quotes_hash() {
        let groups = vec![
            ("文件夹".to_string(), vec![]),
            ("#项目".to_string(), vec!["rs".to_string()]),
            ("其他".to_string(), vec![]),
        ];
        let yaml = export_yaml(&groups);
        assert!(
            yaml.contains("'#项目'"),
            "hash group must be quoted: {yaml}"
        );
        let parsed = import_yaml(&yaml).expect("export must import");
        assert_eq!(parsed, groups);
    }

    #[test]
    fn preview_reports_reparse_source_as_skipped_without_touching_it() {
        let td = TestDir::new("preview-reparse");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(cfg.inbox_root.parent().unwrap()).unwrap();
        let target = td.0.join("outside.txt");
        let link = cfg.desktop.join("linked.txt");
        fs::write(&target, b"keep outside").unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&target, &link).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let preview = preview_ingest(&cfg, &[link.to_string_lossy().into_owned()]);

        assert_eq!(preview.ready, 0);
        assert_eq!(preview.skipped, 1);
        assert!(preview.items[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("reparse point"));
        assert_eq!(fs::read(&target).unwrap(), b"keep outside");
        assert!(!cfg.journal.exists());
        assert!(!cfg.inbox_root.exists());
    }

    #[test]
    fn preview_is_read_only_and_reports_groups_collisions_and_bytes() {
        let td = TestDir::new("preview-readonly");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        let existing_group = cfg.inbox_root.join("文档");
        fs::create_dir_all(&existing_group).unwrap();
        fs::write(existing_group.join("report.txt"), b"existing").unwrap();
        let first = cfg.desktop.join("report.txt");
        let image = cfg.desktop.join("photo.png");
        fs::write(&first, b"payload").unwrap();
        fs::write(&image, b"pixels").unwrap();
        let before = fs::read(&first).unwrap();
        let journal_existed = cfg.journal.exists();
        let paths = vec![
            first.to_string_lossy().into_owned(),
            first.to_string_lossy().into_owned(),
            image.to_string_lossy().into_owned(),
        ];

        let preview = preview_ingest(&cfg, &paths);

        assert_eq!(preview.ready, 3);
        assert_eq!(preview.skipped, 0);
        assert_eq!(preview.total_bytes, 20);
        assert_eq!(preview.items[0].group.as_deref(), Some("文档"));
        assert!(preview.items[0]
            .destination
            .as_deref()
            .unwrap()
            .ends_with("report (2).txt"));
        assert!(preview.items[1]
            .destination
            .as_deref()
            .unwrap()
            .ends_with("report (3).txt"));
        assert_eq!(preview.items[2].group.as_deref(), Some("图片"));
        assert_eq!(fs::read(&first).unwrap(), before);
        assert_eq!(
            fs::read(existing_group.join("report.txt")).unwrap(),
            b"existing"
        );
        assert_eq!(cfg.journal.exists(), journal_existed);
        assert!(!cfg.inbox_root.join("图片").exists());
    }

    #[test]
    fn preview_explains_missing_source_and_does_not_create_inbox() {
        let td = TestDir::new("preview-missing");
        let cfg = td.cfg();
        let missing = td.0.join("missing.txt").to_string_lossy().into_owned();
        let preview = preview_ingest(&cfg, &[missing]);
        assert_eq!(preview.ready, 0);
        assert_eq!(preview.skipped, 1);
        assert!(preview.items[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("不存在"));
        assert!(!cfg.inbox_root.exists());
        assert!(!cfg.journal.exists());
    }

    #[test]
    fn ingest_and_undo_last_round_trip_the_file() {
        let td = TestDir::new("roundtrip");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        let src = cfg.desktop.join("a.txt");
        fs::write(&src, b"payload").unwrap();
        let ingested = ingest(&cfg, vec![src.to_string_lossy().to_string()]);
        assert_eq!(
            ingested.moved.len(),
            1,
            "ingest failed: {:?}",
            ingested.failed
        );
        assert!(!src.exists());
        let batches = list_batches(&cfg);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].bytes, 7);
        let undone = undo_last(&cfg);
        assert_eq!(undone.restored, 1, "undo failed: {:?}", undone.missing);
        assert_eq!(undone.restored_bytes, 7);
        assert_eq!(fs::read(&src).unwrap(), b"payload");
        assert!(read_entries(&cfg).is_empty());
    }

    #[test]
    fn ingest_journal_failure_rolls_back_every_move() {
        let td = TestDir::new("rollback");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        fs::create_dir_all(&cfg.journal).unwrap(); // force journal open/append failure
        let src = cfg.desktop.join("a.txt");
        fs::write(&src, b"payload").unwrap();
        let res = ingest(&cfg, vec![src.to_string_lossy().to_string()]);
        assert!(
            res.moved.is_empty(),
            "unjournaled move must not be reported as moved"
        );
        assert_eq!(res.failed.len(), 1);
        assert_eq!(
            fs::read(&src).unwrap(),
            b"payload",
            "failed transaction must restore source"
        );
    }

    #[test]
    fn move_any_never_overwrites_an_existing_destination() {
        let td = TestDir::new("no-overwrite");
        let src = td.0.join("src.txt");
        let dst = td.0.join("dst.txt");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        assert!(
            move_any(&src, &dst).is_err(),
            "existing destination must be rejected"
        );
        assert_eq!(fs::read(&dst).unwrap(), b"old");
        assert_eq!(fs::read(&src).unwrap(), b"new");
    }

    #[cfg(windows)]
    #[test]
    fn canonical_inbox_rejects_junction_root() {
        let td = TestDir::new("inbox-junction");
        let target = td.0.join("real-inbox");
        let link = td.0.join("linked-inbox");
        fs::create_dir_all(&target).unwrap();
        make_junction(&target, &link);
        let mut cfg = td.cfg();
        cfg.inbox_root = link.clone();

        let error = canonical_inbox(&cfg).expect_err("junction inbox root must be rejected");
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(error.to_string().contains("reparse"));
        let _ = fs::remove_dir(&link);
    }

    #[cfg(windows)]
    #[test]
    fn move_any_rejects_junction_destination_parent() {
        let td = TestDir::new("dst-junction");
        let target = td.0.join("real-destination");
        let link = td.0.join("linked-destination");
        fs::create_dir_all(&target).unwrap();
        make_junction(&target, &link);
        let src = td.0.join("src.txt");
        fs::write(&src, b"payload").unwrap();

        let error = move_any(&src, &link.join("landed.txt"))
            .expect_err("junction destination parent must be rejected");
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(error.to_string().contains("reparse"));
        assert_eq!(fs::read(&src).unwrap(), b"payload");
        assert!(!target.join("landed.txt").exists());
        let _ = fs::remove_dir(&link);
    }

    #[test]
    fn copy_collision_never_deletes_the_existing_destination() {
        let td = TestDir::new("copy-collision");
        let src = td.0.join("src.txt");
        let dst = td.0.join("dst.txt");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        let err = copy_file_create_new(
            &src,
            &dst,
            &fs::symlink_metadata(&src).unwrap(),
            &mut WalkBudget { nodes: 0 },
        )
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&dst).unwrap(), b"old");
    }

    #[test]
    fn archive_dups_rejects_stale_hash_and_size() {
        let td = TestDir::new("stale-dup");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        let src = td.0.join("a.txt");
        fs::write(&src, b"original").unwrap();
        let stale = DupSet {
            sha: "0123456789ab".into(),
            size: 8,
            count: 2,
            paths: vec![
                src.to_string_lossy().to_string(),
                td.0.join("b.txt").to_string_lossy().to_string(),
            ],
            wasted: 8,
        };
        fs::write(&src, b"changed after scan").unwrap();
        let res = archive_dups(&cfg, &[stale], false);
        assert!(res.moved.is_empty());
        assert_eq!(res.failed.len(), 2, "both stale paths must be rejected");
        assert!(src.exists(), "stale duplicate must not be moved");
    }

    #[test]
    fn watch_rename_keeps_renamed_baseline_protected() {
        let td = TestDir::new("watch-rename");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        let old = cfg.desktop.join("old.txt");
        fs::write(&old, b"baseline").unwrap();
        let mut state = WatchState::seed(&cfg.desktop);
        let old_id = known_file_id(&old);
        assert!(
            old_id.is_some(),
            "stable file identity must be available on Windows"
        );
        let renamed = cfg.desktop.join("new.txt");
        fs::rename(&old, &renamed).unwrap();
        let _ = scan_desktop(&cfg.desktop);
        assert_eq!(
            known_file_id(&renamed),
            old_id,
            "rename must preserve volume/file identity"
        );
        let (s1, r1) = watch_once(&cfg, &state);
        assert!(r1.is_none());
        state = s1;
        let (s2, r2) = watch_once(&cfg, &state);
        assert!(
            r2.is_none(),
            "renamed baseline file must never be auto-filed"
        );
        assert!(renamed.exists());
        assert!(s2.baseline.contains_key("new.txt"));
    }

    #[test]
    fn snapshot_counts_journal_lines_without_parsing_them() {
        let td = TestDir::new("snapshot-lines");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        fs::write(&cfg.journal, b"not-json\n{\"legacy\":true}\n").unwrap();
        let snap = snapshot(&cfg);
        assert_eq!(
            snap.journal_len, 2,
            "snapshot must count physical entries, not parse them"
        );
    }

    #[test]
    fn download_name_rejects_reserved_and_separator_characters() {
        assert_eq!(
            download_name_from_url("https://example.test/a.txt?x=1#frag").unwrap(),
            "a.txt"
        );
        for bad in [
            "https://example.test/CON.txt",
            "https://example.test/bad|name.txt",
            "https://example.test/trailing.",
        ] {
            assert!(
                download_name_from_url(bad).is_err(),
                "unsafe URL filename accepted: {bad}"
            );
        }
    }

    #[test]
    fn journal_reader_reports_the_exact_bad_line() {
        let td = TestDir::new("bad-journal");
        let cfg = td.cfg();
        fs::write(
            &cfg.journal,
            b"{\"batch\":\"b\",\"old\":\"a\",\"new\":\"c\",\"ts\":1}\nnot-json\n",
        )
        .unwrap();
        let err = read_entries_checked(&cfg).unwrap_err();
        assert!(
            err.to_string().contains("line 2"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn undo_keeps_journal_entries_that_were_not_restored() {
        let td = TestDir::new("undo-partial");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        let old1 = cfg.desktop.join("one.txt");
        let old2 = cfg.desktop.join("two.txt");
        let new1 = cfg.inbox_root.join("one.txt");
        let new2 = cfg.inbox_root.join("missing.txt");
        fs::write(&new1, b"one").unwrap();
        let entries = vec![
            Entry {
                batch: "b".into(),
                old: old1.to_string_lossy().to_string(),
                new: new1.to_string_lossy().to_string(),
                ts: 1,
            },
            Entry {
                batch: "b".into(),
                old: old2.to_string_lossy().to_string(),
                new: new2.to_string_lossy().to_string(),
                ts: 2,
            },
        ];
        append_entries(&cfg, &entries).unwrap();
        let report = undo_last(&cfg);
        assert_eq!(report.restored, 1);
        assert_eq!(fs::read(&old1).unwrap(), b"one");
        let left = read_entries(&cfg);
        assert_eq!(left.len(), 1, "only the unrestored entry may remain");
        assert_eq!(left[0].new, new2.to_string_lossy());
    }

    #[test]
    fn history_append_failure_is_returned_to_caller() {
        let td = TestDir::new("history-fail");
        let cfg = td.cfg();
        fs::create_dir_all(history_path(&cfg)).unwrap();
        let event = HistEvent {
            ts: 1,
            kind: "archive".into(),
            count: 1,
            bytes: 1,
            group: "文档".into(),
        };
        assert!(append_history(&cfg, &[event]).is_err());
    }

    #[test]
    fn valid_duplicate_archive_is_rechecked_and_journaled() {
        let td = TestDir::new("dup-valid");
        let cfg = td.cfg();
        fs::create_dir_all(&cfg.desktop).unwrap();
        fs::create_dir_all(&cfg.inbox_root).unwrap();
        let a = cfg.desktop.join("a.txt");
        let b = cfg.desktop.join("b.txt");
        fs::write(&a, b"same").unwrap();
        fs::write(&b, b"same").unwrap();
        let sets = find_dups(&cfg.desktop).unwrap();
        assert_eq!(sets.len(), 1);
        let result = archive_dups(&cfg, &sets, true);
        assert_eq!(result.moved.len(), 1, "failed: {:?}", result.failed);
        assert_eq!(read_entries(&cfg).len(), 1);
    }

    #[test]
    fn hash_tree_rejects_excessive_depth() {
        let td = TestDir::new("depth");
        let mut p = td.0.clone();
        for _ in 0..70 {
            p = p.join("d");
        }
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("leaf.txt"), b"x").unwrap();
        let mut out = Vec::new();
        assert!(
            hash_tree(&td.0, &td.0, &mut out).is_err(),
            "deep trees must hit the depth guard"
        );
    }
}
