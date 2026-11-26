// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[allow(unused_variables)]
    let args: Vec<String> = std::env::args().collect();
    // 资源管理器右键入口：release 也保留（无 GUI，归档后弹结果框）
    if let Some(i) = args.iter().position(|a| a == "--organize") {
        let paths = args.iter().skip(i + 1).cloned().collect();
        nestdesk_app_lib::organize_cli(paths);
        return;
    }
    if args.iter().any(|a| a == "--undo-all-offline") {
        // 一次性救援入口：不启 GUI，直接用 journal 复原
        nestdesk_app_lib::rescue_undo_all();
        return;
    }
    #[cfg(any(debug_assertions, feature = "harness"))]
    {
        if args.iter().any(|a| a == "--selftest") {
            nestdesk_app_lib::selftest();
            return;
        }
        if args.iter().any(|a| a == "--demo") {
            nestdesk_app_lib::demo_run();
            return;
        }
    }
    nestdesk_app_lib::run()
}
