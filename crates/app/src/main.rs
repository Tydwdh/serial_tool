//! Hardware Workbench · GPUI composition root.
//!
//! 双轨迁移的首版真实应用：复用 `tool-application::Workbench` 与 `DataBus`，
//! 不依赖 egui / eframe / egui_tiles。顶栏、Dock 多窗格、接收/日志/设备/发送器、
//! 真实串口枚举、连接/断开、DMT/发送与系统日志都走 Workbench 的唯一命令/事件通道。

#![cfg_attr(windows, windows_subsystem = "windows")]

mod app_types;
mod config;
mod contributions;
mod device_forms;
mod devices;
mod devices_network;
mod dock;
mod dock_legacy;
mod dock_panels;
mod dock_tabs;
mod dock_view;
mod dynamic;
mod entry;
mod export;
mod font_zoom;
mod fonts;
mod helpers;
mod layout;
mod layout_menu;
mod logging;
mod logs;
mod logs_menu;
mod logs_text;
mod marketplace_restore;
mod notifications;
mod plugin_dialog;
mod plugins_overlay;
mod plugins_settings;
mod port_menu;
mod port_meta;
mod render;
mod runtime;
mod runtime_inputs;
mod runtime_serial;
#[cfg(not(target_os = "linux"))]
mod runtime_update;
mod search;
mod sender;
mod serial_controls;
mod serial_ingest;
mod settings;
mod ssh_askpass;
mod ssh_dock;
mod ssh_terminal;
mod ssh_window;
mod terminal;
mod terminal_interactive;
mod terminal_selection;
mod terminal_text;
mod update_ui;
mod window_chrome;

use app_types::{
    ClosedEventAction, LogFilter, OverlayPage, SettingsCategory, TermFilter, TerminalMode,
    classify_closed_event, new_follow_list, record_row_bounds, sync_variable_list,
};
use helpers::*;
use plugin_dialog::{FileDialogResult, FileDialogState};
use serial_controls::{SerialParam, SerialUi};
use terminal_selection::{TerminalContextMenu, TerminalSelection};
use terminal_text::TerminalTextSelection;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
#[cfg(not(target_os = "linux"))]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use config::{AppSettings, ConnectionMode};
use dock::{DockNode, DockTree, DropZone, PanelKind, TabDrag, TabPane};
use export::ExportFormat;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Div, Entity, FocusHandle, Focusable,
    FollowMode, FontWeight, KeyBinding, KeyDownEvent, ListAlignment, ListState, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Role, SharedString,
    Stateful, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, canvas, div,
    linear_color_stop, linear_gradient, list, prelude::*, px, relative, size,
};
use gpui_platform::application;
use layout::{
    DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
    WindowGeometry,
};
use logs_menu::LogContextMenu;
use notifications::NotificationUi;
use tool_application::marketplace::{MarketplacePluginView, MarketplaceView};
use tool_application::query::{PluginStateView, PluginSummaryView, PortStatusView};
use tool_application::{AppCommand, ApplicationConfig, TaskKind, TransportView, Workbench};
use tool_core::topics;
use tool_core::{Direction, Event, LineEnding, LogLevel, Payload};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_platform::storage::FileHandle;
use tool_platform::{NetworkSerialConfig, PortId, SerialParity, SerialSettings};
use tool_ui::TextInput;
use tool_ui::components::{
    badge, card, checkbox, chip, empty_state, ghost_button, icon_button, link_button, mini_button,
    primary_button, section_title,
};
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::text_input::{
    Backspace, Copy, Cut, Delete, Down, End, Enter, Escape, Home, Left, Paste, Redo, Right,
    SelectAll, SelectLeft, SelectRight, ShowCharacterPalette, Submit, Undo, Up,
};
use tool_ui::theme::{
    ACCENT, ACCENT_SOFT, ACCENT_SOFT_BG, AMBER, BG_APP, BG_ELEVATED, BG_SELECTED, BORDER,
    BORDER_STRONG, BORDER_SUBTLE, CYAN, CYAN_SOFT_BG, GREEN, RED, TEXT_FAINT, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

actions!(workbench_shortcuts, [FindInPanel, OpenSettings]);

pub(crate) const CUSTOM_TITLEBAR_HEIGHT: f32 = 34.0;
pub(crate) const TITLEBAR_HEIGHT: f32 = if cfg!(target_os = "windows") {
    CUSTOM_TITLEBAR_HEIGHT
} else {
    0.0
};
pub(crate) const TOP_BAR_HEIGHT: f32 = 56.0;
pub(crate) const TERMINAL_HEX_COLUMN_WIDTH: f32 = 360.0;
const REFRESH_PORTS_INTERVAL: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(16);
pub(crate) const RECONNECT_MAX_ATTEMPTS: u32 = 10;
const MAX_PERIODIC_INTERVAL_MS: f64 = 86_400_000.0;
pub(crate) const MAX_PENDING_SERIAL_BYTES: usize = 4096;

struct TermRow {
    id: u64,
    timestamp: String,
    port: String,
    direction: Direction,
    text: String,
    hex: String,
}

struct LogRow {
    id: u64,
    timestamp: String,
    level: LogLevel,
    source: String,
    message: String,
}

struct TerminalState {
    rows: VecDeque<TermRow>,
    visible: Vec<usize>,
    next_id: u64,
    filter: TermFilter,
    view_mode: TerminalMode,
    auto_follow: bool,
    interactive: bool,
    follow_paused_by_scroll: bool,
    search_reset_pending: bool,
    scroll: ListState,
    dirty_visible: bool,
    max_rows: usize,
    query: String,
    case_sensitive: bool,
    invalid_regex: bool,
    search_escape_seen: u64,
    list_height: Rc<Cell<f32>>,
    list_width: Rc<Cell<f32>>,
    list_left: Rc<Cell<f32>>,
    char_width: Rc<Cell<f32>>,
    row_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    selection: TerminalSelection,
    text_selection: TerminalTextSelection,
    ctx_menu: Option<TerminalContextMenu>,
    nav_highlight: Option<(u64, Instant)>,
    focus: Option<FocusHandle>,
    clear_armed_at: Option<Instant>,
    truncated_pending: bool,
    limit_episode_reported: bool,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            visible: Vec::new(),
            next_id: 1,
            filter: TermFilter::All,
            view_mode: TerminalMode::Text,
            auto_follow: true,
            interactive: false,
            follow_paused_by_scroll: false,
            search_reset_pending: false,
            scroll: new_follow_list(),
            dirty_visible: true,
            max_rows: config::DEFAULT_MAX_ENTRIES,
            query: String::new(),
            case_sensitive: false,
            invalid_regex: false,
            search_escape_seen: 0,
            list_height: Rc::new(Cell::new(0.0)),
            list_width: Rc::new(Cell::new(0.0)),
            list_left: Rc::new(Cell::new(0.0)),
            char_width: Rc::new(Cell::new(0.0)),
            row_bounds: Rc::new(RefCell::new(HashMap::new())),
            selection: TerminalSelection::default(),
            text_selection: TerminalTextSelection::default(),
            ctx_menu: None,
            nav_highlight: None,
            focus: None,
            clear_armed_at: None,
            truncated_pending: false,
            limit_episode_reported: false,
        }
    }
}

impl TerminalState {
    fn push(&mut self, mut row: TermRow) -> u64 {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = row.id;
        let mut removed = 0;
        while self.rows.len() >= self.max_rows.max(1) {
            self.rows.pop_front();
            removed += 1;
        }
        self.rows.push_back(row);
        self.note_trimmed(removed);
        self.dirty_visible = true;
        id
    }

    fn append_row(&mut self, id: u64, bytes: &[u8], ending: &str) -> bool {
        let Some(row) = self.rows.iter_mut().rev().find(|row| row.id == id) else {
            return false;
        };
        row.text.push_str(&String::from_utf8_lossy(bytes));
        row.text.push_str(ending);
        let mut combined = Vec::with_capacity(bytes.len() + ending.len());
        combined.extend_from_slice(bytes);
        combined.extend_from_slice(ending.as_bytes());
        let appended = format_hex(&combined);
        if !row.hex.is_empty() && !appended.is_empty() {
            row.hex.push(' ');
        }
        row.hex.push_str(&appended);
        self.dirty_visible = true;
        if let Some(position) = self
            .visible
            .iter()
            .position(|index| self.rows.get(*index).is_some_and(|row| row.id == id))
        {
            self.scroll.remeasure_items(position..position + 1);
        }
        true
    }

    fn note_trimmed(&mut self, removed: usize) {
        if removed > 0 && !self.limit_episode_reported {
            self.limit_episode_reported = true;
            self.truncated_pending = true;
        }
        if self.rows.len() < self.max_rows {
            self.limit_episode_reported = false;
        }
    }

    fn take_truncated(&mut self) -> bool {
        std::mem::take(&mut self.truncated_pending)
    }

    fn set_limits(&mut self, max_rows: usize) {
        if self.max_rows != max_rows {
            self.max_rows = max_rows.max(1);
            let mut removed = 0;
            while self.rows.len() > self.max_rows {
                self.rows.pop_front();
                removed += 1;
            }
            self.note_trimmed(removed);
            self.dirty_visible = true;
        }
    }

    fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.dirty_visible = true;
        }
    }

    fn rebuild_visible(&mut self) {
        if !self.dirty_visible {
            return;
        }
        let old_keys = self.selection.row_keys.clone();
        self.visible.clear();
        let query = search::SearchQuery::new(&self.query, self.case_sensitive);
        self.invalid_regex = query.used_invalid_regex_fallback();
        for (index, row) in self.rows.iter().enumerate() {
            if !self.filter.accepts(row.direction) {
                continue;
            }
            if !query.is_empty() && !query.matches(&row.text) && !query.matches(&row.hex) {
                continue;
            }
            self.visible.push(index);
        }
        let keys: Vec<u64> = self
            .visible
            .iter()
            .filter_map(|index| self.rows.get(*index).map(|row| row.id))
            .collect();
        sync_variable_list(&self.scroll, &old_keys, &keys, self.auto_follow);
        self.selection.sync_rows(keys.clone());
        self.text_selection.sync_rows(&keys);
        self.dirty_visible = false;
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.scroll.reset(0);
        self.scroll.set_follow_mode(FollowMode::Tail);
        self.follow_paused_by_scroll = false;
        self.visible.clear();
        self.selection.clear();
        self.selection.sync_rows(Vec::new());
        self.text_selection.clear();
        self.row_bounds.borrow_mut().clear();
        self.ctx_menu = None;
        self.nav_highlight = None;
        self.truncated_pending = false;
        self.limit_episode_reported = false;
        self.query.clear();
        self.case_sensitive = false;
        self.invalid_regex = false;
        self.filter = TermFilter::All;
        self.view_mode = TerminalMode::Text;
        self.auto_follow = true;
        self.follow_paused_by_scroll = false;
        self.search_reset_pending = true;
        self.clear_armed_at = None;
        self.dirty_visible = false;
    }
}

struct LogState {
    rows: VecDeque<LogRow>,
    visible: Vec<usize>,
    next_id: u64,
    filter: LogFilter,
    auto_follow: bool,
    follow_paused_by_scroll: bool,
    scroll: ListState,
    dirty_visible: bool,
    max_rows: usize,
    query: String,
    case_sensitive: bool,
    invalid_regex: bool,
    search_escape_seen: u64,
    source_filter: Option<String>,
    source_menu: bool,
    source_menu_names: Vec<String>,
    nav_highlight: Option<(u64, Instant)>,
    list_height: Rc<Cell<f32>>,
    list_width: Rc<Cell<f32>>,
    clear_armed_at: Option<Instant>,
    row_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    selection: TerminalSelection,
    message_selection: TerminalTextSelection,
    focus: Option<FocusHandle>,
    ctx_menu: Option<LogContextMenu>,
    truncated_pending: bool,
    limit_episode_reported: bool,
}

impl Default for LogState {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            visible: Vec::new(),
            next_id: 1,
            filter: LogFilter::Info,
            auto_follow: true,
            follow_paused_by_scroll: false,
            scroll: new_follow_list(),
            dirty_visible: true,
            max_rows: config::DEFAULT_MAX_ENTRIES,
            query: String::new(),
            case_sensitive: false,
            invalid_regex: false,
            search_escape_seen: 0,
            source_filter: None,
            source_menu: false,
            source_menu_names: Vec::new(),
            nav_highlight: None,
            list_height: Rc::new(Cell::new(0.0)),
            list_width: Rc::new(Cell::new(0.0)),
            clear_armed_at: None,
            row_bounds: Rc::new(RefCell::new(HashMap::new())),
            selection: TerminalSelection::default(),
            message_selection: TerminalTextSelection::default(),
            focus: None,
            ctx_menu: None,
            truncated_pending: false,
            limit_episode_reported: false,
        }
    }
}

impl LogState {
    fn push(&mut self, mut row: LogRow) -> bool {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let mut removed = 0;
        while self.rows.len() >= self.max_rows.max(1) {
            self.rows.pop_front();
            removed += 1;
        }
        self.rows.push_back(row);
        self.note_trimmed(removed);
        self.dirty_visible = true;
        true
    }

    fn note_trimmed(&mut self, removed: usize) {
        if removed > 0 && !self.limit_episode_reported {
            self.limit_episode_reported = true;
            self.truncated_pending = true;
        }
        if self.rows.len() < self.max_rows {
            self.limit_episode_reported = false;
        }
    }

    fn take_truncated(&mut self) -> bool {
        std::mem::take(&mut self.truncated_pending)
    }

    fn set_limits(&mut self, max_rows: usize) {
        if self.max_rows != max_rows {
            self.max_rows = max_rows.max(1);
            let mut removed = 0;
            while self.rows.len() > self.max_rows {
                self.rows.pop_front();
                removed += 1;
            }
            self.note_trimmed(removed);
            self.dirty_visible = true;
        }
    }

    fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.dirty_visible = true;
        }
    }

    fn source_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.rows.iter().map(|row| row.source.clone()).collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn rebuild_visible(&mut self) {
        if !self.dirty_visible {
            return;
        }
        let old_keys = self.selection.row_keys.clone();
        self.visible.clear();
        let query = search::SearchQuery::new(&self.query, self.case_sensitive);
        self.invalid_regex = query.used_invalid_regex_fallback();
        for (index, row) in self.rows.iter().enumerate() {
            if !self.filter.accepts(row.level) {
                continue;
            }
            if self
                .source_filter
                .as_deref()
                .is_some_and(|source| row.source != source)
            {
                continue;
            }
            if !query.is_empty()
                && !query.matches(&row.message)
                && !query.matches(&row.source)
                && !query.matches(&row.timestamp)
            {
                continue;
            }
            self.visible.push(index);
        }
        let keys: Vec<u64> = self
            .visible
            .iter()
            .filter_map(|index| self.rows.get(*index).map(|row| row.id))
            .collect();
        sync_variable_list(&self.scroll, &old_keys, &keys, self.auto_follow);
        self.message_selection.sync_rows(&keys);
        self.selection.sync_rows(keys);
        self.dirty_visible = false;
    }

    fn clear(&mut self) {
        self.scroll.reset(0);
        self.scroll.set_follow_mode(FollowMode::Tail);
        self.rows.clear();
        self.visible.clear();
        self.selection.clear();
        self.message_selection.clear();
        self.row_bounds.borrow_mut().clear();
        self.selection.sync_rows(Vec::new());
        self.query.clear();
        self.case_sensitive = false;
        self.invalid_regex = false;
        self.source_filter = None;
        self.nav_highlight = None;
        self.ctx_menu = None;
        self.truncated_pending = false;
        self.limit_episode_reported = false;
        self.auto_follow = true;
        self.follow_paused_by_scroll = false;
        self.clear_armed_at = None;
        self.dirty_visible = false;
    }
}

struct SenderState {
    input: Entity<TextInput>,
    hex_mode: bool,
    hex_strict: bool,
    line_ending: LineEnding,
    periodic_enabled: bool,
    periodic_count: u64,
    periodic_next: Option<Instant>,
    show_history: bool,
    last_submit_count: u64,
    last_input: String,
    history_index: Option<usize>,
    history_saved_input: String,
    history_recalled_text: Option<String>,
    seen_history_up: u64,
    seen_history_down: u64,
    search_escape_seen: u64,
}

struct MarketplaceInstallJob {
    plugin_id: String,
    target_version: String,
    was_active: bool,
    progress: Arc<AtomicU64>,
    handle: Option<JoinHandle<Result<(), String>>>,
}

impl Drop for MarketplaceInstallJob {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            std::mem::forget(handle);
        }
    }
}

#[derive(Clone)]
struct ResolvedContribution {
    plugin_id: String,
    plugin_name: String,
    id: String,
    slot: String,
    kind: String,
    title: String,
    command: Option<String>,
    order: i32,
    enabled: bool,
    record_send_input: bool,
    default: serde_json::Value,
    permissions: Vec<String>,
    tooltip: Option<String>,
}

#[derive(Default)]
struct MarketplaceRuntime {
    view: Option<MarketplaceView>,
    registry: Option<tool_marketplace::Registry>,
    refreshing: bool,
    error: Option<String>,
    refresh_handle: Option<JoinHandle<Result<tool_marketplace::RegistryFetch, String>>>,
    install_job: Option<MarketplaceInstallJob>,
    installing_ids: HashSet<String>,
    progress: HashMap<String, f32>,
    pending_reenable: HashMap<String, String>,
    url: Option<String>,
}

#[cfg(not(target_os = "linux"))]
use runtime_update::UpdatePhase;

#[cfg(not(target_os = "linux"))]
struct UpdateCheckResult {
    version: String,
    download_url: String,
    sha256: String,
    changelog: Vec<String>,
    tag: Option<String>,
    cached: bool,
}

#[cfg(not(target_os = "linux"))]
#[derive(Default)]
struct UpdateRuntime {
    latest_version: Option<String>,
    latest_tag: Option<String>,
    changelog: Vec<String>,
    download_progress: f32,
    download_downloaded: u64,
    download_total: u64,
    phase: UpdatePhase,
    error: Option<String>,
    check_handle: Option<JoinHandle<Result<UpdateCheckResult, String>>>,
    download_handle: Option<JoinHandle<Result<String, String>>>,
    download_url: Option<String>,
    expected_sha256: Option<String>,
    want_restart: bool,
    force_check: bool,
    download_progress_arc: Option<Arc<AtomicU64>>,
    download_bytes_arc: Option<Arc<(AtomicU64, AtomicU64)>>,
    download_cancel: Option<Arc<AtomicBool>>,
    auto_checked: bool,
    next_auto_check: Option<Instant>,
}

#[cfg(not(target_os = "linux"))]
impl UpdateRuntime {
    fn initial() -> Self {
        Self::default()
    }

    fn pinned_sha256(&self) -> Option<&str> {
        self.expected_sha256
            .as_deref()
            .filter(|pin| tool_updater::update_info::is_pinned_sha256(pin))
    }
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct UpdateRuntime;

#[cfg(target_os = "linux")]
impl UpdateRuntime {
    fn initial() -> Self {
        Self
    }
}

#[cfg(target_os = "linux")]
impl Showcase {
    pub(crate) fn tick_update(&mut self, _cx: &mut Context<Self>) -> bool {
        false
    }
}

struct PendingSerialLine {
    bytes: Vec<u8>,
    timestamp: String,
    last_instant: Instant,
    skip_leading_lf: bool,
    partial_row_id: Option<u64>,
}

#[derive(Clone, Copy)]
enum ResizeTarget {
    Split { id: u64, axis: dock::Axis },
}

struct ReconnectState {
    port: String,
    next: Instant,
    attempts: u32,
    display_tenths: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowConfirm {
    ResetLayout,
    RestoreDefaults,
}

struct WindowUiState {
    geometry: Option<WindowGeometry>,
    dirty: bool,
    last_persist: Instant,
    confirm: Option<(WindowConfirm, Instant)>,
    layout_read_only: bool,
}

impl WindowUiState {
    fn new(geometry: Option<WindowGeometry>, layout_read_only: bool) -> Self {
        Self {
            geometry,
            dirty: false,
            last_persist: Instant::now(),
            confirm: None,
            layout_read_only,
        }
    }
}

struct Showcase {
    workbench: Workbench,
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
    device_forms: device_forms::DeviceFormInputs,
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
    window_state: WindowUiState,
    resize: Option<ResizeTarget>,
    dock: DockTree,
    ssh_panel: Entity<ssh_window::SshTerminalPanel>,
    layout_menu: layout_menu::LayoutMenuState,
    sender_panel_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    dragging_tab: Option<TabDrag>,
    split_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    root_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    focus_before_pointer_down: Option<FocusHandle>,
    focus_restore: render::FocusRestore,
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
    if !ssh_askpass::maybe_run_askpass() {
        entry::main();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_serial_settings_falls_back_and_parses_parity() {
        let parsed = parse_serial_settings("921600", "7", "2", "even");
        assert_eq!(parsed.baud_rate, 921_600);
        assert_eq!(parsed.data_bits, 7);
        assert_eq!(parsed.stop_bits, 2);
        assert_eq!(parsed.parity, SerialParity::Even);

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
    fn log_source_filter_narrows_visible_rows_and_clear_resets_filters() {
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
        assert!(logs.query.is_empty());
        assert_eq!(logs.source_filter, None);
        assert_eq!(logs.source_names(), Vec::<String>::new());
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
