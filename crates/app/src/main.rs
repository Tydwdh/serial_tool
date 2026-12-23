//! Hardware Workbench · GPUI composition root.
//!
//! 组合根：复用 `tool-application::Workbench` 与 `DataBus`，顶栏、Dock 多窗格、
//! 接收/日志/设备/发送器、串口/网络/SSH 与插件宿主均通过唯一命令/事件通道协作。

#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod config;
mod devices;
mod dock;
mod dynamic;
mod logs;
mod plugins;
mod runtime;
mod sender;
mod serial;
mod ssh;
mod terminal;
mod update;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Bounds, Entity, FocusHandle, Pixels, actions};
use tool_application::{TransportView, Workbench};
use tool_databus::{DataBus, Subscription};
use tool_ui::TextInput;

use app::notifications::NotificationUi;
use app::types::{OverlayPage, ResizeTarget, SettingsCategory, WindowUiState};
use config::instances::ConfigSession;
use config::layout_menu::LayoutMenuState;
use config::{AppSettings, ConnectionMode};
use devices::forms::DeviceFormInputs;
use dock::{DockTree, TabDrag};
use logs::state::LogState;
use plugins::dialog::FileDialogState;
use plugins::state::MarketplaceRuntime;
use runtime::wake::WakeSignal;
use sender::state::SenderState;
use serial::controls::{SerialParam, SerialUi};
use serial::state::{PendingSerialLine, ReconnectState};
use ssh::window::SshTerminalPanel;
use terminal::state::TerminalState;
use update::state::UpdateRuntime;

actions!(workbench_shortcuts, [FindInPanel, OpenSettings]);

pub(crate) const CUSTOM_TITLEBAR_HEIGHT: f32 = 34.0;
pub(crate) const TITLEBAR_HEIGHT: f32 = if cfg!(target_os = "windows") {
    CUSTOM_TITLEBAR_HEIGHT
} else {
    0.0
};
pub(crate) const TOP_BAR_HEIGHT: f32 = 56.0;
pub(crate) const TERMINAL_HEX_COLUMN_WIDTH: f32 = 360.0;
pub(crate) const REFRESH_PORTS_INTERVAL: Duration = Duration::from_secs(2);
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(16);
pub(crate) const RECONNECT_MAX_ATTEMPTS: u32 = 10;
pub(crate) const MAX_PERIODIC_INTERVAL_MS: f64 = 86_400_000.0;

pub(crate) struct WorkbenchApp {
    workbench: Workbench,
    wake: WakeSignal,
    scheduled_wake_deadline: Cell<Option<Instant>>,
    font_zoom_accumulator: f32,
    _bus: DataBus,
    rx: Subscription,
    tx: Subscription,
    system_logs: Subscription,
    ui_events: tool_application::UiEventSubscriptions,
    view: TransportView,
    selected_port: Option<String>,
    connection_mode: ConnectionMode,
    serial: SerialUi,
    serial_lines: HashMap<(String, bool), PendingSerialLine>,
    settings: AppSettings,
    sender: SenderState,
    sender_history_search: Entity<TextInput>,
    sender_history_scroll: usize,
    sender_history_clear_armed: Option<Instant>,
    sender_history_closed_at: Option<Instant>,
    _subscriptions: Vec<gpui::Subscription>,
    terminal: TerminalState,
    logs: LogState,
    term_search: Entity<TextInput>,
    log_search: Entity<TextInput>,
    proxy_input: Entity<TextInput>,
    periodic_input: Entity<TextInput>,
    device_forms: DeviceFormInputs,
    plugin_setting_inputs: HashMap<String, Entity<TextInput>>,
    plugin_setting_input_cache: HashMap<String, String>,
    plugin_confirm_uninstall: Option<(String, Instant)>,
    started: Instant,
    last_refresh: Instant,
    rx_bytes: u64,
    tx_bytes: u64,
    status_message: String,
    notification_ui: NotificationUi,
    sender_error: Option<String>,
    config_session: RefCell<ConfigSession>,
    window_state: WindowUiState,
    resize: Option<ResizeTarget>,
    dock: DockTree,
    ssh_panel: Entity<SshTerminalPanel>,
    layout_menu: LayoutMenuState,
    sender_panel_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    dragging_tab: Option<TabDrag>,
    split_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    root_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    focus_before_pointer_down: Option<FocusHandle>,
    focus_restore: app::render::FocusRestore,
    #[cfg(target_os = "windows")]
    titlebar_close_hovered: bool,
    overlay: Option<OverlayPage>,
    settings_category: SettingsCategory,
    plugins_tab: usize,
    market: MarketplaceRuntime,
    update: UpdateRuntime,
    term_export_menu: bool,
    log_export_menu: bool,
    port_menu_open: bool,
    port_menu_closed_at: Option<Instant>,
    port_pill_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    top_param_menu: Option<SerialParam>,
    top_param_closed_at: Option<(SerialParam, Instant)>,
    top_param_bounds: Rc<RefCell<HashMap<SerialParam, Bounds<Pixels>>>>,
    contribution_states: HashMap<String, serde_json::Value>,
    reconnect: Option<ReconnectState>,
    pending_connect_port: Option<String>,
    pending_plugin_reloads: HashSet<String>,
    plugin_restore_attempted: HashSet<String>,
    force_close_confirm: Option<(String, Instant)>,
    export_tx: std::sync::mpsc::Sender<Result<String, String>>,
    export_rx: std::sync::mpsc::Receiver<Result<String, String>>,
    dynamic: dynamic::DynamicPanels,
    file_dialog: FileDialogState,
}

fn main() {
    if !ssh::askpass::maybe_run_askpass() {
        app::entry::main();
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_os = "linux"))]
    use crate::app::helpers::cached_check_result;
    use crate::app::helpers::{format_bytes, format_hex, parse_serial_settings};
    use crate::app::types::{TermFilter, TerminalMode};
    use crate::config::AppSettings;
    use crate::logs::state::{LogRow, LogState};
    use crate::terminal::state::{TermRow, TerminalState};
    use tool_core::{Direction, LogLevel};
    use tool_platform::SerialSettings;

    #[test]
    fn parse_serial_settings_falls_back_and_parses_parity() {
        let parsed = parse_serial_settings("921600", "7", "2", "even");
        assert_eq!(parsed.baud_rate, 921_600);
        assert_eq!(parsed.data_bits, 7);
        assert_eq!(parsed.stop_bits, 2);
        assert_eq!(parsed.parity, tool_platform::SerialParity::Even);

        let fallback = parse_serial_settings("", "9", "0", "weird");
        assert_eq!(fallback, SerialSettings::default());
    }

    #[test]
    fn hex_and_byte_formatting_are_stable() {
        assert_eq!(format_hex(&[0xAA, 0x55, 0x01]), "AA 55 01");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MB");
    }

    #[test]
    fn send_history_limit_keeps_the_newest_200_entries() {
        let history: Vec<String> = (0..250).map(|index| format!("cmd-{index}")).collect();
        let settings = AppSettings {
            send_history: history,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(settings.send_history.len(), 200);
        assert_eq!(
            settings.send_history.first().map(String::as_str),
            Some("cmd-50")
        );
        assert_eq!(
            settings.send_history.last().map(String::as_str),
            Some("cmd-249")
        );
    }

    #[test]
    fn terminal_search_matches_content_only_not_time_or_port() {
        let mut terminal = TerminalState::default();
        terminal.push(TermRow {
            id: 0,
            timestamp: "12:34:56.789".into(),
            port: "COM7".into(),
            direction: Direction::Rx,
            text: "hello\n".into(),
            hex: "68 65 6C 6C 6F 0A".into(),
        });

        terminal.set_query("COM7".into());
        terminal.rebuild_visible();
        assert!(terminal.visible.is_empty());

        terminal.set_query("12:34".into());
        terminal.rebuild_visible();
        assert!(terminal.visible.is_empty());

        terminal.set_query("hello".into());
        terminal.rebuild_visible();
        assert_eq!(terminal.visible.len(), 1);

        terminal.set_query("6C 6C".into());
        terminal.rebuild_visible();
        assert_eq!(terminal.visible.len(), 1);
    }

    #[test]
    fn log_source_filter_narrows_visible_rows_and_clear_preserves_filters() {
        let mut logs = LogState::default();
        let row = |source: &str, message: &str| LogRow {
            id: 0,
            timestamp: "12:00:00.000".into(),
            level: LogLevel::Info,
            source: source.into(),
            message: message.into(),
        };
        logs.push(row("transport.serial", "opened"));
        logs.push(row("transport.network", "connected"));
        assert_eq!(
            logs.source_names(),
            vec![
                "transport.network".to_owned(),
                "transport.serial".to_owned()
            ]
        );

        logs.source_filter = Some("transport.network".into());
        logs.dirty_visible = true;
        logs.rebuild_visible();
        assert_eq!(logs.visible.len(), 1);
        let visible = logs.rows.get(logs.visible[0]).expect("visible row exists");
        assert_eq!(visible.source, "transport.network");

        logs.query = "connected".into();
        logs.dirty_visible = true;
        logs.rebuild_visible();
        assert_eq!(logs.visible.len(), 1);

        logs.clear();
        assert!(logs.rows.is_empty());
        assert!(logs.visible.is_empty());
        assert_eq!(logs.query, "connected");
        assert_eq!(logs.source_filter.as_deref(), Some("transport.network"));
        assert_eq!(logs.source_names(), Vec::<String>::new());
    }

    #[test]
    fn terminal_clear_preserves_search_filter_and_view_mode() {
        let mut terminal = TerminalState {
            query: "M114".into(),
            case_sensitive: true,
            filter: TermFilter::Rx,
            view_mode: TerminalMode::Hex,
            ..Default::default()
        };
        terminal.clear();
        assert!(terminal.rows.is_empty());
        assert_eq!(terminal.query, "M114");
        assert!(terminal.case_sensitive);
        assert_eq!(terminal.filter, TermFilter::Rx);
        assert_eq!(terminal.view_mode, TerminalMode::Hex);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn cached_update_check_requires_pinned_sha256_and_respects_force() {
        let pin = "a".repeat(64);
        let cache = |sha: &str| tool_updater::CheckCache {
            last_check_time: tool_core::now_timestamp_ms(),
            latest_version: "9.9.9".into(),
            had_update: true,
            sha256: sha.to_owned(),
        };
        assert!(cached_check_result(|| Some(cache(&pin)), false).is_some());
        assert!(cached_check_result(|| Some(cache("deadbeef")), false).is_none());
        assert!(cached_check_result(|| Some(cache(&pin)), true).is_none());
    }
}
