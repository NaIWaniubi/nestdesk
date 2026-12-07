// SPDX-License-Identifier: MIT
// Adapted from WIN MAC (MIT, Copyright (c) 2026 Jayson Christopher Lim).
// Source: https://github.com/Maxodus126/WinMac at 6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a.
// main.rs — NestDesk v2 composition root + CLI self-test entry.
use std::io::BufRead;
use std::path::{Path, PathBuf};

const USAGE: &str = "NestDesk v2 native. 用法:\n  nestdesk-native --compat-readonly [--data-dir <dir>]  只读校验共享数据兼容\n  nestdesk-native --compat-selftest                      运行 v0.9/bundle/恢复回归自测\n  nestdesk-native --selftest                             沙盒端到端烟测\n  nestdesk-native --doctor [--data-dir <dir>]            只读诊断数据、显示器与运行环境\n  nestdesk-native --export-bundle <dir> [--data-dir <dir>]\n  nestdesk-native --import-bundle <dir> [--data-dir <dir>]\n  nestdesk-native --organize <path> [--data-dir <dir>]\n  nestdesk-native --launch-legacy [--legacy-exe <path>]\n  nestdesk-native --ui [--data-dir <dir>]\n    UI 可选: --smoke-exit-after-ms 1500 --metrics target/metrics.json --screenshot target/shot.png";

#[derive(Debug)]
enum CliCommand {
    CompatReadonly,
    CompatSelftest,
    Selftest,
    Doctor,
    ExportBundle(PathBuf),
    ImportBundle(PathBuf),
    Organize(PathBuf),
    LaunchLegacy,
    Ui,
    Help,
}

#[derive(Debug)]
struct Cli {
    command: CliCommand,
    data_dir: PathBuf,
    data_dir_explicit: bool,
    legacy_exe: Option<PathBuf>,
    original_args: Vec<String>,
}

fn main() {
    nestdesk_native::window_host::ensure_dpi_awareness();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_cli(&args) {
        Ok(cli) => std::process::exit(run_cli(cli)),
        Err(error) => {
            eprintln!("参数错误: {error}\n{USAGE}");
            std::process::exit(2);
        }
    }
}

fn parse_cli(args: &[String]) -> Result<Cli, String> {
    let mut data_dir = default_data_dir();
    let mut data_dir_explicit = false;
    let mut legacy_exe = None;
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--data-dir" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--data-dir 需要 <dir>".to_string())?;
                if value.starts_with("--") {
                    return Err("--data-dir 需要 <dir>".into());
                }
                data_dir = PathBuf::from(value);
                data_dir_explicit = true;
                index += 2;
            }
            "--legacy-exe" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--legacy-exe 需要 <path>".to_string())?;
                if value.starts_with("--") {
                    return Err("--legacy-exe 需要 <path>".into());
                }
                legacy_exe = Some(PathBuf::from(value));
                index += 2;
            }
            _ => index += 1,
        }
    }

    let mut command = None;
    for index in 0..args.len() {
        let candidate = match args[index].as_str() {
            "--compat" | "--compat-readonly" => CliCommand::CompatReadonly,
            "--compat-selftest" => CliCommand::CompatSelftest,
            "--selftest" => CliCommand::Selftest,
            "--doctor" => CliCommand::Doctor,
            "--export-bundle" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--export-bundle 需要 <dir>".to_string())?;
                if value.starts_with("--") {
                    return Err("--export-bundle 需要 <dir>".into());
                }
                CliCommand::ExportBundle(PathBuf::from(value))
            }
            "--import-bundle" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--import-bundle 需要 <dir>".to_string())?;
                if value.starts_with("--") {
                    return Err("--import-bundle 需要 <dir>".into());
                }
                CliCommand::ImportBundle(PathBuf::from(value))
            }
            "--organize" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--organize 需要 <path>".to_string())?;
                if value.starts_with("--") {
                    return Err("--organize 需要 <path>".into());
                }
                CliCommand::Organize(PathBuf::from(value))
            }
            "--launch-legacy" => CliCommand::LaunchLegacy,
            "--ui" => CliCommand::Ui,
            "--help" | "-h" => CliCommand::Help,
            _ => continue,
        };
        if command.is_some() {
            return Err("一次只能指定一个命令".into());
        }
        command = Some(candidate);
    }

    let command = command.unwrap_or(CliCommand::Help);
    if legacy_exe.is_some() && !matches!(&command, CliCommand::LaunchLegacy) {
        return Err("--legacy-exe 需要与 --launch-legacy 一起使用".into());
    }
    Ok(Cli {
        command,
        data_dir,
        data_dir_explicit,
        legacy_exe,
        original_args: args.to_vec(),
    })
}

fn run_cli(cli: Cli) -> i32 {
    let result = match cli.command {
        CliCommand::CompatReadonly => compat_check_readonly(&cli.data_dir),
        CliCommand::CompatSelftest => compat_selftest(),
        CliCommand::Selftest => {
            selftest();
            0
        }
        CliCommand::Doctor => doctor(&cli.data_dir),
        CliCommand::ExportBundle(destination) => {
            let destination = resolve_export_destination(&destination);
            match nestdesk_native::store::Store::new(cli.data_dir).export_bundle(&destination) {
                Ok(()) => {
                    println!("bundle exported: {}", destination.display());
                    0
                }
                Err(error) => {
                    eprintln!("导出失败: {error}");
                    1
                }
            }
        }
        CliCommand::ImportBundle(source) => {
            match nestdesk_native::store::Store::new(cli.data_dir).import_bundle(&source) {
                Ok(report) => {
                    println!("bundle imported: {} files", report.imported.len());
                    println!("backup: {}", report.backup_dir.display());
                    if !report.skipped.is_empty() {
                        println!("skipped: {}", report.skipped.join(", "));
                    }
                    0
                }
                Err(error) => {
                    eprintln!("导入失败: {error}");
                    1
                }
            }
        }
        CliCommand::Organize(path) => organize_path(&cli.data_dir, &path),
        CliCommand::LaunchLegacy => launch_legacy(cli.legacy_exe.as_deref()),
        CliCommand::Ui => {
            if let Err(error) = prepare_ui_data_dir(&cli.data_dir, cli.data_dir_explicit) {
                eprintln!("{error}");
                return 2;
            }
            if let Some(path) = cli.legacy_exe.as_deref() {
                if let Err(error) = validate_legacy_exe(path) {
                    eprintln!("{error}");
                    return 2;
                }
            }
            match nestdesk_native::composition::run_ui(&cli.original_args) {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("NestDesk 原生窗口启动失败: {error}");
                    1
                }
            }
        }
        CliCommand::Help => {
            println!("{USAGE}");
            0
        }
    };
    result
}

fn default_data_dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("NestDesk")
}

fn doctor(data_dir: &Path) -> i32 {
    let report = doctor_report(data_dir);
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into())
    );
    if report.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        0
    } else {
        1
    }
}

fn doctor_report(data_dir: &Path) -> serde_json::Value {
    let data_dir_exists = data_dir.is_dir();
    let settings_path = data_dir.join("settings.json");
    let settings_present = settings_path.is_file();
    let settings = nestdesk_native::settings::load_settings_read_only(&settings_path);
    let settings_parse_ok = !settings_present
        || std::fs::read(&settings_path)
            .map(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).is_ok())
            .unwrap_or(false);

    let journal_path = data_dir.join("journal.jsonl");
    let journal_lines = std::fs::File::open(&journal_path)
        .map(|file| {
            std::io::BufReader::new(file)
                .lines()
                .map_while(Result::ok)
                .count()
        })
        .ok();

    let native_settings_path = data_dir.join("native-settings.json");
    let native_settings_parse_ok = if native_settings_path.is_file() {
        std::fs::read(&native_settings_path)
            .map(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).is_ok())
            .unwrap_or(false)
    } else {
        true
    };

    let files = [
        "settings.json",
        "config.json",
        "journal.jsonl",
        "history.jsonl",
        "note.txt",
        "todo.json",
        "radar.json",
        "layout.json",
        "native-settings.json",
        "native-layout.json",
    ]
    .into_iter()
    .filter_map(|name| {
        let path = data_dir.join(name);
        let metadata = std::fs::metadata(&path).ok()?;
        Some(serde_json::json!({
            "name": name,
            "path": path,
            "bytes": metadata.len(),
            "modified_ms": metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis()),
        }))
    })
    .collect::<Vec<_>>();

    let monitors = nestdesk_native::ui::layout::monitor_snapshot();
    let executable = std::env::current_exe().ok();
    let ok = data_dir_exists && settings_parse_ok && native_settings_parse_ok;
    serde_json::json!({
        "ok": ok,
        "version": env!("CARGO_PKG_VERSION"),
        "executable": executable,
        "data_dir": data_dir,
        "data_dir_exists": data_dir_exists,
        "settings_present": settings_present,
        "settings_parse_ok": settings_parse_ok,
        "settings_groups": settings.groups.len(),
        "native_settings_parse_ok": native_settings_parse_ok,
        "journal_lines": journal_lines,
        "system_dpi_scale": nestdesk_native::window_host::current_scale(),
        "monitors": monitors,
        "files": files,
        "read_only": true,
    })
}

fn prepare_ui_data_dir(data_dir: &Path, explicit: bool) -> Result<(), String> {
    if !explicit {
        return Ok(());
    }
    if data_dir.file_name().and_then(|name| name.to_str()) == Some("NestDesk") {
        if let Some(parent) = data_dir.parent() {
            std::env::set_var("APPDATA", parent);
            return Ok(());
        }
    }
    Err(format!(
        "--ui --data-dir 仅支持名为 NestDesk 的目录（当前 {}）。CLI 数据命令支持任意 --data-dir；UI 请通过 APPDATA 指向其父目录。",
        data_dir.display()
    ))
}

fn compat_check_readonly(data_dir: &Path) -> i32 {
    nestdesk_native::settings::set_read_only_mode(true);
    let path = data_dir.join("settings.json");
    let settings = nestdesk_native::settings::load_settings_read_only(&path);
    let journal = data_dir.join("journal.jsonl");
    let history = data_dir.join("history.jsonl");
    println!("settings.json = {}", path.display());
    println!(
        "  groups = {} 条（其他兜底={}）",
        settings.groups.len(),
        settings.groups.iter().any(|group| group.name == "其他")
    );
    println!("  alpha  = {} 面板键", settings.alpha.len());
    println!(
        "  auto_watch={} radar.enabled={} ai.base_url={}",
        settings.auto_watch, settings.radar.enabled, settings.ai.base_url
    );
    let cfg = nestdesk_native::fs_core::Config {
        desktop: nestdesk_native::settings::desktop_dir(),
        inbox_root: PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into()))
            .join("Nest")
            .join("收件箱"),
        journal: journal.clone(),
        groups: Some(
            settings
                .groups
                .into_iter()
                .map(|group| (group.name, group.exts))
                .collect(),
        ),
    };
    println!(
        "real_cfg: desktop={} inbox={} journal={}",
        cfg.desktop.display(),
        cfg.inbox_root.display(),
        cfg.journal.display()
    );
    for (name, path) in [("journal", &journal), ("history", &history)] {
        if path.exists() {
            match std::fs::read_to_string(path) {
                Ok(text) => println!(
                    "  {name} = {} 行, {} bytes",
                    text.lines().count(),
                    text.len()
                ),
                Err(error) => println!("  {name} 读取失败: {error}"),
            }
        } else {
            println!("  {name} 不存在（首次运行正常）");
        }
    }
    if journal.exists() {
        let entries = nestdesk_native::fs_core::read_entries(&cfg);
        println!("  journal 解析 = {} 条 Entry", entries.len());
    }
    0
}

fn resolve_export_destination(requested: &Path) -> PathBuf {
    let requested = if requested.as_os_str().is_empty() {
        Path::new(".")
    } else {
        requested
    };
    let text = requested.as_os_str().to_string_lossy();
    let trailing_separator = text.ends_with('/') || text.ends_with('\\');
    let existing_directory = requested.exists() && requested.is_dir();
    if trailing_separator || existing_directory || requested.file_name().is_none() {
        let base = requested.join(format!("nestdesk-export-{}", settings_timestamp()));
        unique_path(base)
    } else {
        requested.to_path_buf()
    }
}

fn settings_timestamp() -> String {
    nestdesk_native::settings::utc_timestamp()
}

fn unique_path(base: PathBuf) -> PathBuf {
    if !base.exists() {
        return base;
    }
    for index in 1..1000 {
        let candidate = PathBuf::from(format!("{}-{index}", base.display()));
        if !candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(format!("{}-{}", base.display(), std::process::id()))
}

fn organize_path(data_dir: &Path, path: &Path) -> i32 {
    let mut cfg = nestdesk_native::settings::real_cfg();
    cfg.journal = data_dir.join("journal.jsonl");
    let settings =
        nestdesk_native::settings::load_settings_read_only(&data_dir.join("settings.json"));
    cfg.groups = Some(
        settings
            .groups
            .iter()
            .map(|group| (group.name.clone(), group.exts.clone()))
            .collect(),
    );
    let result = nestdesk_native::fs_core::ingest(&cfg, vec![path.to_string_lossy().into_owned()]);
    for moved in &result.moved {
        println!("organized: {} -> {}", moved.old, moved.new);
    }
    for failed in &result.failed {
        eprintln!("failed: {}: {}", failed.path, failed.reason);
    }
    if result.failed.is_empty() {
        0
    } else {
        1
    }
}

fn launch_legacy(configured: Option<&Path>) -> i32 {
    let default = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|parent| parent.join("nestdesk-app.exe")));
    let path = configured
        .map(Path::to_path_buf)
        .or(default)
        .unwrap_or_else(|| PathBuf::from("nestdesk-app.exe"));
    if let Err(error) = validate_legacy_exe(&path) {
        eprintln!("{error}");
        return 1;
    }
    match std::process::Command::new(&path).spawn() {
        Ok(_) => {
            println!("legacy launched: {}", path.display());
            0
        }
        Err(error) => {
            eprintln!(
                "legacy 启动失败: {} ({error})。请用 --legacy-exe <path> 指定 v0.9 的 nestdesk-app.exe。",
                path.display()
            );
            1
        }
    }
}

fn validate_legacy_exe(path: &Path) -> Result<(), String> {
    if path.is_file() {
        return Ok(());
    }
    Err(format!(
        "找不到 legacy 可执行文件: {}。请用 --legacy-exe <path> 指定 v0.9 的 nestdesk-app.exe，或将它放在当前 native exe 同目录。",
        path.display()
    ))
}

fn sandbox(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("nestdesk-v2-selftest-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("desk")).unwrap();
    std::fs::create_dir_all(dir.join("nest")).unwrap();
    dir
}

fn touch(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

fn cfg_in(root: &Path) -> nestdesk_native::fs_core::Config {
    nestdesk_native::fs_core::Config {
        desktop: root.join("desk"),
        inbox_root: root.join("nest"),
        journal: root.join("journal.jsonl"),
        groups: None,
    }
}

fn selftest() {
    use nestdesk_native::{ai, fs_core, settings};
    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut check = |name: &str, ok: bool| {
        if ok {
            pass += 1;
            println!("PASS {name}");
        } else {
            fail += 1;
            println!("FAIL {name}");
        }
    };

    let root = sandbox("ingest");
    let cfg = cfg_in(&root);
    touch(&root.join("desk/a.png"), b"png");
    touch(&root.join("desk/b.pdf"), b"pdf");
    let result = fs_core::ingest(
        &cfg,
        vec![
            root.join("desk/a.png").to_string_lossy().into_owned(),
            root.join("desk/b.pdf").to_string_lossy().into_owned(),
        ],
    );
    check(
        "归档 2 文件",
        result.moved.len() == 2 && result.failed.is_empty(),
    );
    check(
        "分组正确(图片/文档)",
        result.moved.iter().any(|item| item.group == "图片")
            && result.moved.iter().any(|item| item.group == "文档"),
    );
    let entries = fs_core::read_entries(&cfg);
    check("journal 记录 2 Entry", entries.len() == 2);
    let undo = fs_core::undo_all(&cfg);
    check(
        "一键复原 restored=2 missing=0",
        undo.restored == 2 && undo.missing.is_empty(),
    );
    let _ = std::fs::remove_dir_all(&root);

    let root = sandbox("weekly");
    let cfg = cfg_in(&root);
    touch(&root.join("desk/x.txt"), b"hi");
    let _ = fs_core::ingest(
        &cfg,
        vec![root.join("desk/x.txt").to_string_lossy().into_owned()],
    );
    let weekly = fs_core::weekly_report(&cfg);
    check("周报归档事件 ≥1", weekly.archived_files >= 1);
    let _ = std::fs::remove_dir_all(&root);

    let root = sandbox("dups");
    let cfg = cfg_in(&root);
    touch(&root.join("desk/d1.bin"), b"same-content");
    touch(&root.join("desk/d2.bin"), b"same-content");
    touch(&root.join("desk/uniq.bin"), b"unique");
    let sets = fs_core::find_dups(&root.join("desk")).unwrap();
    check(
        "查重发现 1 组 2 文件",
        sets.len() == 1 && sets[0].paths.len() == 2,
    );
    let result = fs_core::archive_dups(&cfg, &sets, true);
    check("归档重复 1 个", result.moved.len() == 1);
    let _ = std::fs::remove_dir_all(&root);

    let root = sandbox("watch");
    let cfg = cfg_in(&root);
    touch(&root.join("desk/base.png"), b"baseline");
    let state = fs_core::WatchState::seed(&root.join("desk"));
    let (_, moved) = fs_core::watch_once(&cfg, &state);
    check("基线文件不被搬走", moved.is_none());
    touch(&root.join("desk/new.png"), b"new");
    let (state2, first) = fs_core::watch_once(&cfg, &state);
    check("新文件第一轮不搬（需两轮稳定）", first.is_none());
    let (_, second) = fs_core::watch_once(&cfg, &state2);
    check(
        "新文件第二轮稳定后归档",
        second.map(|item| item.moved.len() == 1).unwrap_or(false),
    );
    let _ = std::fs::remove_dir_all(&root);

    let fenced = "```json\n[{\"path\":\"C:\\\\t\\\\a.png\",\"group\":\"测试\"}]\n```";
    let values = ai::extract_assignments(fenced);
    let group = values
        .first()
        .and_then(|value| value.get("group"))
        .and_then(|value| value.as_str())
        .map(str::to_string);
    check("AI 围栏 JSON 解析", group.as_deref() == Some("测试"));
    check(
        "safe_group 拒绝穿越",
        fs_core::safe_group("../../evil") == "其他",
    );

    let root = sandbox("settings");
    std::env::set_var("APPDATA", &root);
    settings::init_settings();
    let settings1 = settings::current_settings();
    check(
        "默认设置 groups=9 + 其他兜底",
        settings1.groups.len() == 9 && settings1.groups.iter().any(|group| group.name == "其他"),
    );
    settings::update_settings(|value| value.auto_watch = true);
    let raw = std::fs::read_to_string(settings::settings_path()).unwrap();
    check(
        "settings.json 落盘含 auto_watch=true",
        raw.contains("\"auto_watch\": true"),
    );
    let v09 = r#"{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}"#;
    let parsed: Result<settings::AppSettings, _> = serde_json::from_str(v09);
    check("v0.9 settings.json 原样可解析", parsed.is_ok());
    std::env::remove_var("APPDATA");
    let _ = std::fs::remove_dir_all(&root);

    println!("\n结果: {pass} 通过 / {fail} 失败");
    if fail > 0 {
        std::process::exit(1);
    }
}

fn compat_selftest() -> i32 {
    use nestdesk_native::settings::{self, AppSettings, SettingsRecovery};
    use nestdesk_native::store::Store;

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

    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut check = |name: &str, ok: bool| {
        if ok {
            pass += 1;
            println!("PASS {name}");
        } else {
            fail += 1;
            println!("FAIL {name}");
        }
    };

    let root = sandbox("compat");
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let v09 = serde_json::json!({
        "groups": [{"name": "图片", "exts": ["png"]}],
        "alpha": {"shelf": 254},
        "auto_watch": false,
        "radar": {"enabled": false, "interval_min": 60, "feeds": [], "keywords": []},
        "ai": {"base_url": "http://127.0.0.1:3065", "api_key": "", "model": "gpt-4o-mini"}
    });
    std::fs::write(
        data.join("settings.json"),
        serde_json::to_vec_pretty(&v09).unwrap(),
    )
    .unwrap();
    std::fs::write(
        data.join("config.json"),
        br#"{"theme":"cyber","player":"default","unknown_keep":true}"#,
    )
    .unwrap();
    std::fs::write(data.join("note.txt"), b"v0.9 note").unwrap();
    std::fs::write(
        data.join("todo.json"),
        br#"[{"text":"v0.9 todo","done":false,"created":1}]"#,
    )
    .unwrap();
    std::fs::write(
        data.join("radar.json"),
        br#"{"items":[],"last_fetch":0,"last_error":"","fetch_count":0}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("layout.json"),
        br#"{"main":{"x":10,"y":20,"w":800,"h":600}}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("native-settings.json"),
        serde_json::to_vec(&nestdesk_native::app::NativeSettings::default()).unwrap(),
    )
    .unwrap();
    std::fs::write(
        data.join("native-layout.json"),
        serde_json::to_vec(&nestdesk_native::app::NativeLayout::default()).unwrap(),
    )
    .unwrap();
    std::fs::write(
        data.join("journal.jsonl"),
        br#"{"batch":"b1","old":"C:\\old\\a.png","new":"C:\\new\\a.png","ts":1}"#,
    )
    .unwrap();
    std::fs::write(
        data.join("history.jsonl"),
        "{\"ts\":1,\"kind\":\"archive\",\"count\":1,\"bytes\":3,\"group\":\"图片\"}".as_bytes(),
    )
    .unwrap();

    let store = Store::new(data.clone());
    let loaded = store.load_settings();
    check(
        "v0.9 settings 加载并补其他组",
        loaded.groups.len() == 2 && loaded.groups.iter().any(|group| group.name == "其他"),
    );
    let layout_before = std::fs::read(data.join("layout.json")).unwrap();
    let legacy = store.load_legacy_layout();
    check(
        "legacy layout 只读迁移且 hash 不变",
        legacy.contains_key("main")
            && std::fs::read(data.join("layout.json")).unwrap() == layout_before,
    );
    store.save_settings(&loaded).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(data.join("settings.json")).unwrap()).unwrap();
    let mut keys: Vec<&str> = saved
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    check(
        "settings 保存后仍只有 v0.9 五组字段",
        keys == ["ai", "alpha", "auto_watch", "groups", "radar"],
    );

    let bundle = root.join("bundle");
    let export_result = store.export_bundle(&bundle);
    check(
        "bundle 导出含 manifest",
        export_result.is_ok() && bundle.join("manifest.json").is_file(),
    );
    let import_data = root.join("import-data");
    let import_result = Store::new(import_data.clone()).import_bundle(&bundle);
    check(
        "bundle 导入成功且创建 backup",
        import_result
            .as_ref()
            .map(|report| report.backup_dir.exists())
            .unwrap_or(false),
    );
    let mut roundtrip = import_result.is_ok();
    for name in BUNDLE_FILES {
        if std::fs::read(data.join(name)).ok() != std::fs::read(import_data.join(name)).ok() {
            roundtrip = false;
        }
    }
    check("bundle 往返后 10 个共享文件字节一致", roundtrip);

    let bad_bundle = root.join("bad-bundle");
    copy_dir_all(&bundle, &bad_bundle).unwrap();
    std::fs::write(bad_bundle.join("settings.json"), b"{broken").unwrap();
    let bad_target = root.join("bad-target");
    std::fs::create_dir_all(&bad_target).unwrap();
    let sentinel = b"{\"sentinel\":true}";
    std::fs::write(bad_target.join("settings.json"), sentinel).unwrap();
    let bad_import = Store::new(bad_target.clone()).import_bundle(&bad_bundle);
    check(
        "损坏 bundle 整包拒绝且当前数据不变",
        bad_import.is_err() && std::fs::read(bad_target.join("settings.json")).unwrap() == sentinel,
    );

    let recovery = root.join("recovery");
    std::fs::create_dir_all(&recovery).unwrap();
    let recovery_main = recovery.join("settings.json");
    let recovery_backup = recovery.join("settings.json.bak");
    std::fs::write(&recovery_main, b"{broken-main").unwrap();
    std::fs::write(
        &recovery_backup,
        serde_json::to_vec(&AppSettings::default()).unwrap(),
    )
    .unwrap();
    let recovered = settings::load_settings_with_recovery(&recovery_main);
    let recovery_ok = match &recovered {
        Ok(result) => {
            result.settings == AppSettings::default()
                && match &result.recovery {
                    SettingsRecovery::RecoveredFromBackup { corrupt_path } => {
                        corrupt_path.is_file()
                            && std::fs::read_to_string(corrupt_path).unwrap() == "{broken-main"
                    }
                    _ => false,
                }
                && settings::load_settings_read_only(&recovery_main) == AppSettings::default()
                && settings::load_settings_read_only(&recovery_backup) == AppSettings::default()
        }
        Err(_) => false,
    };
    check(
        "settings 从 .bak 恢复并保留 corrupt/重写双文件",
        recovery_ok,
    );

    let defaults = root.join("defaults");
    std::fs::create_dir_all(&defaults).unwrap();
    let defaults_main = defaults.join("settings.json");
    let defaults_backup = defaults.join("settings.json.bak");
    std::fs::write(&defaults_main, b"{broken-main").unwrap();
    std::fs::write(&defaults_backup, b"{broken-backup").unwrap();
    let defaults_result = settings::load_settings_with_recovery(&defaults_main);
    let defaults_ok = match &defaults_result {
        Ok(result) => {
            result.settings == AppSettings::default()
                && match &result.recovery {
                    SettingsRecovery::RecoveredToDefaults { corrupt_path } => {
                        corrupt_path.is_file()
                    }
                    _ => false,
                }
                && settings::load_settings_read_only(&defaults_main) == AppSettings::default()
                && settings::load_settings_read_only(&defaults_backup) == AppSettings::default()
        }
        Err(_) => false,
    };
    check("settings 双损坏保留 corrupt 并恢复默认", defaults_ok);

    let readonly = root.join("readonly");
    std::fs::create_dir_all(&readonly).unwrap();
    let readonly_main = readonly.join("settings.json");
    let readonly_backup = readonly.join("settings.json.bak");
    std::fs::write(&readonly_main, b"{broken-main").unwrap();
    std::fs::write(
        &readonly_backup,
        serde_json::to_vec(&AppSettings::default()).unwrap(),
    )
    .unwrap();
    let before_main = std::fs::read(&readonly_main).unwrap();
    let before_backup = std::fs::read(&readonly_backup).unwrap();
    let _ = settings::load_settings_read_only(&readonly_main);
    check(
        "read-only 加载不修复/不旋转 settings",
        std::fs::read(&readonly_main).unwrap() == before_main
            && std::fs::read(&readonly_backup).unwrap() == before_backup
            && std::fs::read_dir(&readonly).unwrap().count() == 2,
    );

    let _ = std::fs::remove_dir_all(&root);
    println!("\ncompat selftest: {pass} passed / {fail} failed");
    if fail > 0 {
        1
    } else {
        0
    }
}

fn copy_dir_all(source: &Path, destination: &Path) -> Result<(), String> {
    std::fs::create_dir_all(destination)
        .map_err(|error| format!("create {} failed: {error}", destination.display()))?;
    for entry in std::fs::read_dir(source)
        .map_err(|error| format!("read {} failed: {error}", source.display()))?
    {
        let entry = entry.map_err(|error| format!("read directory entry failed: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("inspect {} failed: {error}", entry.path().display()))?;
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), target)
                .map_err(|error| format!("copy {} failed: {error}", entry.path().display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_destination_uses_timestamp_child_for_nonempty_parent() {
        let root = std::env::temp_dir().join(format!(
            "nestdesk-export-destination-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("keep.txt"), b"keep").unwrap();

        let resolved = resolve_export_destination(&root);

        assert_eq!(resolved.parent(), Some(root.as_path()));
        assert!(resolved
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.starts_with("nestdesk-export-"))
            .unwrap_or(false));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn export_destination_uses_timestamp_child_for_empty_parent() {
        let root =
            std::env::temp_dir().join(format!("nestdesk-export-empty-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let resolved = resolve_export_destination(&root);

        assert_eq!(resolved.parent(), Some(root.as_path()));
        assert!(resolved
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.starts_with("nestdesk-export-"))
            .unwrap_or(false));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cli_parses_organize_for_explorer_context_menu() {
        let args = vec![
            "--organize".to_string(),
            "D:\\tmp\\a.txt".to_string(),
            "--data-dir".to_string(),
            "D:\\tmp\\nest".to_string(),
        ];
        let cli = parse_cli(&args).unwrap();
        assert_eq!(cli.data_dir, PathBuf::from("D:\\tmp\\nest"));
        assert!(matches!(cli.command, CliCommand::Organize(path) if path == *"D:\\tmp\\a.txt"));
    }

    #[test]
    fn cli_parses_doctor_command() {
        let cli = parse_cli(&[
            "--doctor".to_string(),
            "--data-dir".to_string(),
            "D:\\tmp\\nest".to_string(),
        ])
        .unwrap();
        assert_eq!(cli.data_dir, PathBuf::from("D:\\tmp\\nest"));
        assert!(matches!(cli.command, CliCommand::Doctor));
    }

    #[test]
    fn doctor_report_is_read_only_and_reports_journal_lines() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "nestdesk-doctor-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("settings.json"), b"{\"groups\":[],\"alpha\":{},\"auto_watch\":false,\"radar\":{\"enabled\":false,\"interval_min\":60,\"feeds\":[],\"keywords\":[]},\"ai\":{\"base_url\":\"\",\"api_key\":\"\",\"model\":\"\"}}").unwrap();
        std::fs::write(root.join("journal.jsonl"), b"{}\n{}\n").unwrap();
        let before = std::fs::read_dir(&root).unwrap().count();

        let report = doctor_report(&root);

        assert_eq!(report["ok"].as_bool(), Some(true));
        assert_eq!(report["journal_lines"].as_u64(), Some(2));
        assert_eq!(report["read_only"].as_bool(), Some(true));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn cli_parses_global_data_dir_before_command() {
        let args = vec![
            "--data-dir".to_string(),
            "D:\\tmp\\nest".to_string(),
            "--export-bundle".to_string(),
            "D:\\tmp\\bundle".to_string(),
        ];
        let cli = parse_cli(&args).unwrap();
        assert_eq!(cli.data_dir, PathBuf::from("D:\\tmp\\nest"));
        assert!(matches!(cli.command, CliCommand::ExportBundle(_)));
    }
}
