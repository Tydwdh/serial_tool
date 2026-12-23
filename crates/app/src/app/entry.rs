use gpui::{
    App, Bounds, KeyBinding, Pixels, SharedString, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions, prelude::*, px, size,
};
use gpui_platform::application;
use tool_ui::text_input::{
    Backspace, Copy, Cut, Delete, Down, End, Enter, Escape, Home, Left, Paste, Redo, Right,
    SelectAll, SelectLeft, SelectRight, ShowCharacterPalette, Submit, Undo, Up,
};

use crate::app::fonts;
use crate::app::logging;
use crate::config::instances::ConfigSession;
use crate::config::layout::{
    DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
    WindowGeometry,
};
use crate::{FindInPanel, OpenSettings, WorkbenchApp};

pub(crate) fn main() {
    logging::install();
    if std::env::args().any(|arg| arg == "--check-update-once") {
        check_update_once();
        return;
    }
    if handle_update_helper_args() {
        return;
    }
    #[cfg(not(target_os = "linux"))]
    if apply_pending_update_before_startup() {
        return;
    }
    run_gpui();
}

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

fn check_update_once() {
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
        Ok(info) => println!(
            "update check ok: version={} date={} download_url={}",
            info.version, info.date, info.download_url
        ),
        Err(error) => {
            eprintln!("update check failed: {error}");
            std::process::exit(2);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn apply_pending_update_before_startup() -> bool {
    let exe_path = std::env::current_exe().unwrap_or_default();
    match tool_updater::apply_pending_update(&exe_path) {
        Ok(true) => {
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

fn run_gpui() {
    application().run(|cx: &mut App| {
        fonts::install(cx);
        let mut config_session = ConfigSession::acquire();
        let saved = config_session.load();
        let window_bounds = restore_window_bounds(saved.window.as_ref(), cx);
        let (window_background, _) = crate::app::titlebar::resolve_window_appearance(
            saved.settings.window_material,
            true,
            cfg!(target_os = "windows"),
        );
        cx.bind_keys([
            KeyBinding::new("backspace", Backspace, Some("TextInput")),
            KeyBinding::new("delete", Delete, Some("TextInput")),
            KeyBinding::new("left", Left, Some("TextInput")),
            KeyBinding::new("right", Right, Some("TextInput")),
            KeyBinding::new("up", Up, Some("TextInput")),
            KeyBinding::new("down", Down, Some("TextInput")),
            KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
            KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
            KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
            KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
            KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
            KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
            KeyBinding::new("ctrl-z", Undo, Some("TextInput")),
            KeyBinding::new("ctrl-y", Redo, Some("TextInput")),
            KeyBinding::new("ctrl-shift-z", Redo, Some("TextInput")),
            KeyBinding::new("home", Home, Some("TextInput")),
            KeyBinding::new("end", End, Some("TextInput")),
            KeyBinding::new("enter", Enter, Some("TextInput")),
            KeyBinding::new("ctrl-enter", Submit, Some("TextInput")),
            KeyBinding::new("ctrl-f", FindInPanel, None),
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some("TextInput")),
            KeyBinding::new("escape", Escape, Some("TextInput")),
        ]);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("硬件调试工作台")),
                    appears_transparent: cfg!(any(target_os = "windows", target_os = "linux")),
                    traffic_light_position: None,
                }),
                window_background,
                window_decorations: cfg!(any(target_os = "windows", target_os = "linux"))
                    .then_some(WindowDecorations::Client),
                app_id: Some("hardware-workbench".to_owned()),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| WorkbenchApp::new(window, saved, config_session, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

/// 优先恢复到与上次窗口重叠最多的显示器；全部断开时回到主显示器居中默认尺寸。
fn restore_window_bounds(saved: Option<&WindowGeometry>, cx: &App) -> WindowBounds {
    let default = || {
        WindowBounds::centered(
            None,
            size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
            cx,
        )
    };
    let Some(saved) = saved else {
        return default();
    };
    let mut best: Option<Bounds<Pixels>> = None;
    let mut best_area = 0.0;
    for display in cx.displays() {
        let visible = display.visible_bounds();
        let area = saved.overlap_area(visible);
        if area > best_area {
            best_area = area;
            best = Some(visible);
        }
    }
    best.map_or_else(default, |visible| saved.fit_to_visible(visible))
}
