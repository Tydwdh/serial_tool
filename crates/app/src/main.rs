// Release 模式下不显示控制台窗口
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod bootstrap;
mod commands;
mod config;
mod logging;
mod panel_registry;
mod perf;
mod reconnect;
mod runtime;
mod shared_settings;
mod shared_shell;
mod state;
mod ui;
mod workbench_app;
pub(crate) use bootstrap::*;

use app::WorkbenchApp;
use eframe::egui;

const APP_ICON_PNG: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/app-icon-256.png"
));

/// 加载应用图标，用于运行时窗口标题栏。
fn app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(APP_ICON_PNG).ok()
}

fn main() -> eframe::Result<()> {
    logging::install();

    #[cfg(windows)]
    if handle_update_helper_args() {
        return Ok(());
    }

    if std::env::args().any(|arg| arg == "--check-update-once") {
        return check_update_once();
    }

    #[cfg(windows)]
    if apply_pending_update_before_startup() {
        return Ok(());
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_app_id("hardware-workbench")
        .with_inner_size([DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT]);
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        persist_window: true,
        // 阻止 persist_window 恢复最大化：winit 在 Windows 上最大化窗口
        // 会导致短暂消失再出现。保留位置和大小记忆，最大化由用户手动触发。
        window_builder: Some(Box::new(|builder| builder.with_maximized(false))),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "硬件调试工作台",
        options,
        Box::new(|cc| Ok(Box::new(WorkbenchApp::new(cc)))),
    )
}

#[cfg(windows)]
fn handle_update_helper_args() -> bool {
    let mut args = std::env::args_os();
    let _program = args.next();
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--apply-pending-update")) {
        return false;
    }
    let Some(target_exe) = args.next() else {
        eprintln!("missing target exe for --apply-pending-update");
        std::process::exit(2);
    };
    if let Err(error) = tool_updater::run_update_helper(std::path::Path::new(&target_exe)) {
        eprintln!("{error}");
        std::process::exit(2);
    }
    true
}

fn check_update_once() -> eframe::Result<()> {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("failed to create tokio runtime: {error}");
            std::process::exit(2);
        }
    };
    match runtime.block_on(tool_updater::update_info::fetch_update_info(
        tool_updater::UPDATE_JSON_URL,
    )) {
        Ok(info) => {
            println!(
                "update check ok: version={} date={} download_url={}",
                info.version, info.date, info.download_url
            );
            Ok(())
        }
        Err(error) => {
            eprintln!("update check failed: {error}");
            std::process::exit(2);
        }
    }
}

#[cfg(windows)]
fn apply_pending_update_before_startup() -> bool {
    // 启动时检查并应用待更新（在 eframe 启动前，exe 尚未被锁定）
    let exe_path = std::env::current_exe().unwrap_or_default();
    match tool_updater::apply_pending_update(&exe_path) {
        Ok(true) => {
            // 兼容旧版遗留标记：更新已应用，启动新版本后退出
            let _ = std::process::Command::new(&exe_path).spawn();
            true
        }
        Ok(false) => false,
        Err(error) => {
            eprintln!("apply pending update failed: {error}");
            false
        }
    }
}
