use nestdesk_native::fs_core::{self, Config, Entry};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "nestdesk-{label}-{}-{nonce}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test_config(root: &Path) -> Config {
    Config {
        desktop: root.join("desktop"),
        inbox_root: root.join("inbox"),
        journal: root.join("state").join("journal.jsonl"),
        groups: Some(vec![(
            "文档".to_string(),
            vec!["txt".to_string(), "bin".to_string()],
        )]),
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, bytes).expect("write file");
}

fn sha256(path: &Path) -> String {
    let bytes = fs::read(path).expect("read file for sha256");
    format!("{:x}", Sha256::digest(bytes))
}

fn append_entry(cfg: &Config, entry: &Entry) {
    if let Some(parent) = cfg.journal.parent() {
        fs::create_dir_all(parent).expect("create journal parent");
    }
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&cfg.journal)
        .expect("open journal");
    writeln!(
        file,
        "{}",
        serde_json::to_string(entry).expect("serialize entry")
    )
    .expect("append journal entry");
    file.flush().expect("flush journal entry");
}

fn journal_entries(cfg: &Config) -> Vec<Entry> {
    fs::read_to_string(&cfg.journal)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[test]
fn ingest_journals_each_move_before_the_batch_finishes() {
    let temp = TempDir::new("journal-stream");
    let cfg = test_config(temp.path());
    let file_count = 256usize;
    let mut sources = Vec::with_capacity(file_count);
    for index in 0..file_count {
        let source = cfg.desktop.join(format!("note-{index:04}.txt"));
        write_file(&source, format!("payload-{index}").as_bytes());
        sources.push(source);
    }

    let observed_remaining = Arc::new(std::sync::Mutex::new(None::<usize>));
    let watcher_remaining = Arc::clone(&observed_remaining);
    let watcher_journal = cfg.journal.clone();
    let watcher_sources = sources.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let watcher_stop = Arc::clone(&stop);
    let watcher = thread::spawn(move || {
        while !watcher_stop.load(Ordering::Acquire) {
            if let Ok(text) = fs::read_to_string(&watcher_journal) {
                if !text.trim().is_empty() {
                    let remaining = watcher_sources
                        .iter()
                        .filter(|source| source.exists())
                        .count();
                    *watcher_remaining.lock().expect("lock observation") = Some(remaining);
                    return;
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
    });

    let paths = sources
        .iter()
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    let result = fs_core::ingest(&cfg, paths);
    stop.store(true, Ordering::Release);
    watcher.join().expect("join journal watcher");

    assert!(
        result.failed.is_empty(),
        "unexpected failures: {:?}",
        result.failed
    );
    assert_eq!(result.moved.len(), file_count);
    assert_eq!(journal_entries(&cfg).len(), file_count);
    let remaining = observed_remaining
        .lock()
        .expect("lock final observation")
        .unwrap_or(file_count);
    assert!(
        remaining > 0 && remaining < file_count,
        "journal must become visible between moves, not before the first or after the last; remaining={remaining}"
    );
}

#[test]
fn unwritable_journal_keeps_sources_and_reports_no_success() {
    let temp = TempDir::new("journal-unwritable");
    let cfg = test_config(temp.path());
    let source = cfg.desktop.join("keep-me.txt");
    write_file(&source, b"source must survive");

    // A directory at the journal path makes append/open fail deterministically on Windows.
    fs::create_dir_all(&cfg.journal).expect("create blocking journal directory");

    let result = fs_core::ingest(&cfg, vec![source.to_string_lossy().to_string()]);

    assert!(
        result.moved.is_empty(),
        "journal failure must not report a successful move: {:?}",
        result.moved
    );
    assert!(
        !result.failed.is_empty(),
        "journal failure must be reported"
    );
    assert!(
        source.exists(),
        "source file must remain after journal failure"
    );
    assert!(
        !cfg.inbox_root.join("文档").join("keep-me.txt").exists(),
        "destination must be rolled back after journal failure"
    );
}

#[test]
fn url_sentinel_undo_deletes_the_download_landing() {
    let temp = TempDir::new("url-sentinel");
    let cfg = test_config(temp.path());
    let landing = cfg.inbox_root.join("文档").join("download.bin");
    write_file(&landing, b"downloaded bytes");
    append_entry(
        &cfg,
        &Entry {
            batch: "url-batch".to_string(),
            old: "@url|https://example.test/download.bin".to_string(),
            new: landing.to_string_lossy().to_string(),
            ts: 1,
        },
    );

    let report = fs_core::undo_last(&cfg);

    assert_eq!(report.restored, 1);
    assert_eq!(report.renamed, 0);
    assert!(report.missing.is_empty());
    assert!(!landing.exists(), "URL undo must delete the landing file");
    assert!(journal_entries(&cfg).is_empty());
}

#[test]
fn undo_reports_a_missing_destination() {
    let temp = TempDir::new("undo-missing");
    let cfg = test_config(temp.path());
    let missing = cfg.inbox_root.join("文档").join("already-gone.txt");
    append_entry(
        &cfg,
        &Entry {
            batch: "missing-batch".to_string(),
            old: cfg
                .desktop
                .join("original.txt")
                .to_string_lossy()
                .to_string(),
            new: missing.to_string_lossy().to_string(),
            ts: 2,
        },
    );

    let report = fs_core::undo_last(&cfg);

    assert_eq!(report.restored, 0);
    assert_eq!(report.renamed, 0);
    assert_eq!(report.missing, vec![missing.to_string_lossy().to_string()]);
    assert_eq!(
        report.batches_left, 1,
        "missing destinations must remain journaled for retry"
    );
    assert_eq!(journal_entries(&cfg).len(), 1);
}

#[test]
fn undo_reports_conflict_and_preserves_both_files() {
    let temp = TempDir::new("undo-conflict");
    let cfg = test_config(temp.path());
    let original = cfg.desktop.join("report.txt");
    let archived = cfg.inbox_root.join("文档").join("report.txt");
    write_file(&original, b"occupant");
    write_file(&archived, b"archived");
    append_entry(
        &cfg,
        &Entry {
            batch: "conflict-batch".to_string(),
            old: original.to_string_lossy().to_string(),
            new: archived.to_string_lossy().to_string(),
            ts: 3,
        },
    );

    let report = fs_core::undo_last(&cfg);
    let restored = cfg.desktop.join("report ·复原.txt");

    assert_eq!(report.restored, 1);
    assert_eq!(report.renamed, 1);
    assert!(report.missing.is_empty());
    assert_eq!(fs::read(&original).expect("read occupant"), b"occupant");
    assert_eq!(fs::read(&restored).expect("read restored"), b"archived");
    assert!(!archived.exists());
    assert!(journal_entries(&cfg).is_empty());
}

#[test]
fn same_volume_ingest_preserves_sha_and_removes_source() {
    let temp = TempDir::new("move-invariant");
    let cfg = test_config(temp.path());
    let source = cfg.desktop.join("large.txt");
    let payload: Vec<u8> = (0..(512 * 1024)).map(|index| (index % 251) as u8).collect();
    write_file(&source, &payload);
    let before = sha256(&source);

    let result = fs_core::ingest(&cfg, vec![source.to_string_lossy().to_string()]);

    assert!(
        result.failed.is_empty(),
        "unexpected failures: {:?}",
        result.failed
    );
    assert_eq!(result.moved.len(), 1);
    assert!(!source.exists(), "same-volume move must remove the source");
    let destination = PathBuf::from(&result.moved[0].new);
    assert!(destination.exists());
    assert_eq!(sha256(&destination), before);
    assert_eq!(journal_entries(&cfg).len(), 1);
}

#[test]
fn second_undo_is_a_noop() {
    let temp = TempDir::new("undo-noop");
    let cfg = test_config(temp.path());
    let source = cfg.desktop.join("once.txt");
    write_file(&source, b"once");
    let first = fs_core::ingest(&cfg, vec![source.to_string_lossy().to_string()]);
    assert_eq!(first.moved.len(), 1);

    let undone = fs_core::undo_last(&cfg);
    let second = fs_core::undo_last(&cfg);

    assert_eq!(undone.restored, 1);
    assert_eq!(second.restored, 0);
    assert_eq!(second.renamed, 0);
    assert!(second.missing.is_empty());
    assert!(source.exists());
}
