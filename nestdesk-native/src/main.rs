// main.rs — NestDesk v2 原生壳 S1：核心模块移植 + 数据兼容 + CLI 自测。
// S2 起在此进程上接入 Win32 窗口与 tiny-skia 渲染（ARCHITECTURE-v2-native.md）。
// S1 阶段模块按 v0.9 全量移植，部分 pub API 等 S2 UI 接入后消费；届时移除本豁免。
#![allow(dead_code)]

mod fs_core;
mod disk;
mod radar;
mod ai;
mod layer;
mod settings;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        // 数据兼容自检：读取现有 %APPDATA%\NestDesk（只读，不写）
        Some("--compat") => compat_check(),
        // 归档/复原烟测（对临时沙盒，不碰真实桌面）
        Some("--selftest") => selftest(),
        _ => {
            eprintln!("NestDesk v2 native core (S1). 用法:");
            eprintln!("  nestdesk-native --compat    只读校验 %APPDATA%\\NestDesk 数据兼容");
            eprintln!("  nestdesk-native --selftest  沙盒端到端烟测（归档/复原/周报/查重/监听/AI解析）");
        }
    }
}

/// 只读校验：settings.json 可解析、journal/history 行数、real_cfg() 与 v0.9 同路径。
fn compat_check() {
    settings::init_settings();
    let s = settings::current_settings();
    let (sp, jp, hp) = settings::paths();
    println!("settings.json = {}", sp.display());
    println!("  groups = {} 条（其他兜底={}）", s.groups.len(), s.groups.iter().any(|g| g.name == "其他"));
    println!("  alpha  = {} 面板键", s.alpha.len());
    println!("  auto_watch={} radar.enabled={} ai.base_url={}", s.auto_watch, s.radar.enabled, s.ai.base_url);
    let cfg = settings::real_cfg();
    println!("real_cfg: desktop={} inbox={} journal={}", cfg.desktop.display(), cfg.inbox_root.display(), cfg.journal.display());
    for (name, p) in [("journal", &jp), ("history", &hp)] {
        if p.exists() {
            match std::fs::read_to_string(p) {
                Ok(t) => println!("  {} = {} 行, {} bytes", name, t.lines().count(), t.len()),
                Err(e) => println!("  {} 读取失败: {}", name, e),
            }
        } else {
            println!("  {} 不存在（首次运行正常）", name);
        }
    }
    // journal 若存在则必须能被 fs_core 完整解析（v0.9 数据无损验证）
    if jp.exists() {
        let entries = fs_core::read_entries(&cfg);
        println!("  journal 解析 = {} 条 Entry", entries.len());
    }
}

fn sandbox(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nestdesk-v2-selftest-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("desk")).unwrap();
    std::fs::create_dir_all(d.join("nest")).unwrap();
    d
}

fn touch(p: &PathBuf, content: &[u8]) {
    if let Some(par) = p.parent() { std::fs::create_dir_all(par).unwrap(); }
    std::fs::write(p, content).unwrap();
}

fn cfg_in(root: &PathBuf) -> fs_core::Config {
    fs_core::Config {
        desktop: root.join("desk"),
        inbox_root: root.join("nest"),
        journal: root.join("journal.jsonl"),
        groups: None,
    }
}

fn selftest() {
    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut check = |name: &str, ok: bool| {
        if ok { pass += 1; println!("  ✓ {}", name); }
        else { fail += 1; println!("  ✗ {}", name); }
    };

    // 1. 归档 + journal + 复原
    let r = sandbox("ingest");
    let cfg = cfg_in(&r);
    touch(&r.join("desk/a.png"), b"png");
    touch(&r.join("desk/b.pdf"), b"pdf");
    let res = fs_core::ingest(&cfg, vec![
        r.join("desk/a.png").to_string_lossy().into_owned(),
        r.join("desk/b.pdf").to_string_lossy().into_owned(),
    ]);
    check("归档 2 文件", res.moved.len() == 2 && res.failed.is_empty());
    check("分组正确(图片/文档)",
        res.moved.iter().any(|m| m.group == "图片") && res.moved.iter().any(|m| m.group == "文档"));
    let entries = fs_core::read_entries(&cfg);
    check("journal 记录 2 Entry", entries.len() == 2);
    let undo = fs_core::undo_all(&cfg);
    check("一键复原 restored=2 missing=0", undo.restored == 2 && undo.missing.is_empty());
    let _ = std::fs::remove_dir_all(&r);

    // 2. 周报（history.jsonl）
    let r = sandbox("weekly");
    let cfg = cfg_in(&r);
    touch(&r.join("desk/x.txt"), b"hi");
    let _ = fs_core::ingest(&cfg, vec![r.join("desk/x.txt").to_string_lossy().into_owned()]);
    let wk = fs_core::weekly_report(&cfg);
    check("周报归档事件 ≥1", wk.archived_files >= 1);
    let _ = std::fs::remove_dir_all(&r);

    // 3. 查重 + 归档重复
    let r = sandbox("dups");
    let cfg = cfg_in(&r);
    touch(&r.join("desk/d1.bin"), b"same-content");
    touch(&r.join("desk/d2.bin"), b"same-content");
    touch(&r.join("desk/uniq.bin"), b"unique");
    let sets = fs_core::find_dups(&r.join("desk")).unwrap();
    check("查重发现 1 组 2 文件", sets.len() == 1 && sets[0].paths.len() == 2);
    let res = fs_core::archive_dups(&cfg, &sets, true);
    check("归档重复 1 个", res.moved.len() == 1);
    let _ = std::fs::remove_dir_all(&r);

    // 4. 桌面监听两轮稳定 + 基线不动
    let r = sandbox("watch");
    let cfg = cfg_in(&r);
    touch(&r.join("desk/base.png"), b"baseline");
    let st = fs_core::WatchState::seed(&r.join("desk"));
    let (_, moved) = fs_core::watch_once(&cfg, &st);
    check("基线文件不被搬走", moved.is_none());
    touch(&r.join("desk/new.png"), b"new");
    let (st2, m1) = fs_core::watch_once(&cfg, &st);
    check("新文件第一轮不搬（需两轮稳定）", m1.is_none());
    let (_, m2) = fs_core::watch_once(&cfg, &st2);
    check("新文件第二轮稳定后归档", m2.map(|x| x.moved.len() == 1).unwrap_or(false));
    let _ = std::fs::remove_dir_all(&r);

    // 5. AI 响应解析（离线，无网络）
    let fenced = "```json\n[{\"path\":\"C:\\\\t\\\\a.png\",\"group\":\"测试\"}]\n```";
    let vals = ai::extract_assignments(fenced);
    let g = vals.first().and_then(|v| v.get("group")).and_then(|x| x.as_str()).map(|s| s.to_string());
    check("AI 围栏 JSON 解析", g.as_deref() == Some("测试"));
    check("safe_group 拒绝穿越", fs_core::safe_group("../../evil") == "其他");

    // 6. 设置兼容：临时 APPDATA 沙盒读写 + 自愈 + v0.9 原样格式
    let r = sandbox("settings");
    std::env::set_var("APPDATA", &r);
    settings::init_settings();
    let s1 = settings::current_settings();
    check("默认设置 groups=9 + 其他兜底", s1.groups.len() == 9 && s1.groups.iter().any(|g| g.name == "其他"));
    settings::update_settings(|s| s.auto_watch = true);
    let raw = std::fs::read_to_string(settings::settings_path()).unwrap();
    check("settings.json 落盘含 auto_watch=true", raw.contains("\"auto_watch\": true"));
    // v0.9 真实格式回放（字段名/嵌套完全一致即可解析）
    let v09 = r#"{"groups":[{"name":"图片","exts":["png"]}],"alpha":{"shelf":254},"auto_watch":false,"radar":{"enabled":false,"interval_min":60,"feeds":[],"keywords":[]},"ai":{"base_url":"http://127.0.0.1:3065","api_key":"","model":"gpt-4o-mini"}}"#;
    let parsed: Result<settings::AppSettings, _> = serde_json::from_str(v09);
    check("v0.9 settings.json 原样可解析", parsed.is_ok());
    std::env::remove_var("APPDATA");
    let _ = std::fs::remove_dir_all(&r);

    println!("\n结果: {} 通过 / {} 失败", pass, fail);
    if fail > 0 { std::process::exit(1); }
}
