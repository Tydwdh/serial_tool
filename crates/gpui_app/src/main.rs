//! Hardware Workbench · GPUI composition root.
//!
//! 双轨迁移的首版真实应用：复用 `tool-application::Workbench` 与 `DataBus`，
//! 不依赖 egui / eframe / egui_tiles。顶栏、Dock 多窗格、接收/日志/设备/发送器、
//! 真实串口枚举、连接/断开、DMT/发送与系统日志都走 Workbench 的唯一命令/事件通道。

mod config;
mod dock;
mod dynamic;
mod export;
mod layout;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use config::AppSettings;
use dock::{DockNode, DockTree, DropZone, PanelKind, TabDrag, TabPane};
use export::ExportFormat;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, Focusable, FontWeight, KeyBinding, MouseButton,
    MouseMoveEvent, Pixels, Point, Render, SharedString, Stateful, TitlebarOptions,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px, relative, size, uniform_list,
};
use gpui_platform::application;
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
    badge, card, checkbox, chip, ghost_button, icon_button, link_button, mini_button,
    primary_button, section_title,
};
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::text_input::{
    Backspace, Copy, Cut, Delete, End, Enter, Home, Left, Paste, Right, SelectAll, SelectLeft,
    SelectRight, ShowCharacterPalette,
};
use tool_ui::theme::{
    ACCENT, ACCENT_SOFT, AMBER, BG_APP, BG_ELEVATED, BORDER, BORDER_STRONG, BORDER_SUBTLE, CYAN,
    GREEN, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

const REFRESH_PORTS_INTERVAL: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(16);
const MAX_SEND_HISTORY: usize = 100;
const MAX_PERIODIC_INTERVAL_MS: f64 = 86_400_000.0;
pub(crate) const DEFAULT_WINDOW_WIDTH: f32 = 1320.0;
pub(crate) const DEFAULT_WINDOW_HEIGHT: f32 = 850.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TermFilter {
    All,
    Rx,
    Tx,
}

impl TermFilter {
    fn accepts(self, direction: Direction) -> bool {
        match self {
            Self::All => true,
            Self::Rx => direction == Direction::Rx,
            Self::Tx => direction == Direction::Tx,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Rx => "RX",
            Self::Tx => "TX",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogFilter {
    All,
    Info,
    Warn,
    Error,
}

impl LogFilter {
    fn accepts(self, level: LogLevel) -> bool {
        match self {
            Self::All => true,
            Self::Info => level == LogLevel::Info,
            Self::Warn => level == LogLevel::Warn,
            Self::Error => level == LogLevel::Error,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayPage {
    Settings,
    Plugins,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SettingsCategory {
    Workspace,
    Appearance,
    Network,
    Data,
    Plugins,
    About,
}

impl SettingsCategory {
    const ALL: [Self; 6] = [
        Self::Workspace,
        Self::Appearance,
        Self::Network,
        Self::Data,
        Self::Plugins,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Workspace => "工作区",
            Self::Appearance => "外观",
            Self::Network => "网络",
            Self::Data => "数据",
            Self::Plugins => "插件",
            Self::About => "关于",
        }
    }
}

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
    show_hex: bool,
    auto_follow: bool,
    scroll: UniformListScrollHandle,
    dirty_visible: bool,
    max_rows: usize,
    query: String,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            visible: Vec::new(),
            next_id: 1,
            filter: TermFilter::All,
            show_hex: false,
            auto_follow: true,
            scroll: UniformListScrollHandle::default(),
            dirty_visible: true,
            max_rows: config::DEFAULT_MAX_ENTRIES,
            query: String::new(),
        }
    }
}

impl TerminalState {
    fn push(&mut self, mut row: TermRow) -> bool {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        while self.rows.len() >= self.max_rows.max(1) {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
        self.dirty_visible = true;
        true
    }

    fn set_limits(&mut self, max_rows: usize) {
        if self.max_rows != max_rows {
            self.max_rows = max_rows.max(1);
            while self.rows.len() > self.max_rows {
                self.rows.pop_front();
            }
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
        self.visible.clear();
        let needle = self.query.to_lowercase();
        for (index, row) in self.rows.iter().enumerate() {
            if !self.filter.accepts(row.direction) {
                continue;
            }
            if !needle.is_empty()
                && !row.text.to_lowercase().contains(&needle)
                && !row.hex.to_lowercase().contains(&needle)
                && !row.port.to_lowercase().contains(&needle)
                && !row.timestamp.to_lowercase().contains(&needle)
            {
                continue;
            }
            self.visible.push(index);
        }
        self.dirty_visible = false;
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.visible.clear();
        self.dirty_visible = false;
    }
}

struct LogState {
    rows: VecDeque<LogRow>,
    visible: Vec<usize>,
    next_id: u64,
    filter: LogFilter,
    auto_follow: bool,
    scroll: UniformListScrollHandle,
    dirty_visible: bool,
    max_rows: usize,
    query: String,
}

impl Default for LogState {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            visible: Vec::new(),
            next_id: 1,
            filter: LogFilter::All,
            auto_follow: true,
            scroll: UniformListScrollHandle::default(),
            dirty_visible: true,
            max_rows: config::DEFAULT_MAX_ENTRIES,
            query: String::new(),
        }
    }
}

impl LogState {
    fn push(&mut self, mut row: LogRow) -> bool {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        while self.rows.len() >= self.max_rows.max(1) {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
        self.dirty_visible = true;
        true
    }

    fn set_limits(&mut self, max_rows: usize) {
        if self.max_rows != max_rows {
            self.max_rows = max_rows.max(1);
            while self.rows.len() > self.max_rows {
                self.rows.pop_front();
            }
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
        self.visible.clear();
        let needle = self.query.to_lowercase();
        for (index, row) in self.rows.iter().enumerate() {
            if !self.filter.accepts(row.level) {
                continue;
            }
            if !needle.is_empty()
                && !row.message.to_lowercase().contains(&needle)
                && !row.source.to_lowercase().contains(&needle)
                && !row.timestamp.to_lowercase().contains(&needle)
            {
                continue;
            }
            self.visible.push(index);
        }
        self.dirty_visible = false;
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.visible.clear();
        self.dirty_visible = false;
    }
}

struct SenderState {
    input: Entity<TextInput>,
    hex_mode: bool,
    line_ending: LineEnding,
    periodic_enabled: bool,
    periodic_count: u64,
    periodic_next: Option<Instant>,
    show_history: bool,
    last_enter_count: u64,
}

struct MarketplaceInstallJob {
    plugin_id: String,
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
    url: Option<String>,
}

struct UpdateCheckResult {
    version: String,
    download_url: String,
    sha256: String,
    changelog: Vec<String>,
    cached: bool,
}

#[derive(Default)]
struct UpdateRuntime {
    latest_version: Option<String>,
    changelog: Vec<String>,
    download_progress: f32,
    update_available: bool,
    downloaded: bool,
    error: Option<String>,
    checking: bool,
    downloading: bool,
    check_handle: Option<JoinHandle<Result<UpdateCheckResult, String>>>,
    download_handle: Option<JoinHandle<Result<String, String>>>,
    download_url: Option<String>,
    expected_sha256: Option<String>,
    want_restart: bool,
    force_check: bool,
    download_progress_arc: Option<Arc<AtomicU64>>,
    auto_checked: bool,
}

impl UpdateRuntime {
    fn pinned_sha256(&self) -> Option<&str> {
        self.expected_sha256
            .as_deref()
            .filter(|pin| tool_updater::update_info::is_pinned_sha256(pin))
    }
}

struct SerialUi {
    baud_rate: String,
    data_bits: String,
    stop_bits: String,
    parity: String,
    auto_reconnect: bool,
    dtr: bool,
    rts: bool,
}

#[derive(Clone, Copy)]
enum ResizeTarget {
    Sender,
    Split { id: u64, axis: dock::Axis },
}

struct ReconnectState {
    port: String,
    next: Instant,
    attempts: u8,
}

struct Showcase {
    workbench: Workbench,
    _bus: DataBus,
    rx: Subscription,
    tx: Subscription,
    system_logs: Subscription,
    ui_events: tool_application::UiEventSubscriptions,
    view: TransportView,
    selected_port: Option<String>,
    serial: SerialUi,
    settings: AppSettings,
    sender: SenderState,
    terminal: TerminalState,
    logs: LogState,
    baud_input: Entity<TextInput>,
    term_search: Entity<TextInput>,
    log_search: Entity<TextInput>,
    proxy_input: Entity<TextInput>,
    periodic_input: Entity<TextInput>,
    net_host_input: Entity<TextInput>,
    net_port_input: Entity<TextInput>,
    net_key_input: Entity<TextInput>,
    plugin_setting_inputs: HashMap<String, Entity<TextInput>>,
    plugin_confirm_uninstall: Option<String>,
    started: Instant,
    last_refresh: Instant,
    rx_bytes: u64,
    tx_bytes: u64,
    status_message: String,
    main_ratio: f32,
    sender_visible: bool,
    resize: Option<ResizeTarget>,
    dock: DockTree,
    dragging_tab: Option<TabDrag>,
    split_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    overlay: Option<OverlayPage>,
    settings_category: SettingsCategory,
    plugins_tab: usize,
    market: MarketplaceRuntime,
    update: UpdateRuntime,
    term_export_menu: bool,
    log_export_menu: bool,
    contribution_states: HashMap<String, serde_json::Value>,
    reconnect: Option<ReconnectState>,
    export_tx: std::sync::mpsc::Sender<Result<String, String>>,
    export_rx: std::sync::mpsc::Receiver<Result<String, String>>,
    dynamic: dynamic::DynamicPanels,
    file_dialog_tx: std::sync::mpsc::Sender<FileDialogResult>,
    file_dialog_rx: std::sync::mpsc::Receiver<FileDialogResult>,
    file_dialog_active: bool,
}

struct FileDialogResult {
    owner: Option<String>,
    panel_id: String,
    field_id: String,
    path: Option<PathBuf>,
}

impl Showcase {
    fn new(cx: &mut Context<Self>) -> Self {
        let saved = layout::load_layout_with_legacy();
        let settings = saved.settings.clone();
        let config = ApplicationConfig {
            selected_port: settings.selected_port.clone(),
            baud_rate: settings.baud_rate.clone(),
            data_bits: settings.data_bits.clone(),
            stop_bits: settings.stop_bits.clone(),
            parity: settings.parity.clone(),
            auto_reconnect: settings.auto_reconnect,
            terminal_merge_window_ms: settings.terminal_merge_window_ms,
            terminal_max_entries: settings.terminal_max_entries,
            log_max_entries: settings.log_max_entries,
            network_ports: settings.network_ports.clone(),
            port_aliases: settings
                .port_aliases
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            port_groups: std::collections::HashMap::new(),
            enabled_plugins: settings.enabled_plugins.clone(),
            network_proxy_url: (!settings.network_proxy_url.trim().is_empty())
                .then(|| settings.network_proxy_url.clone()),
        };

        let bus = DataBus::new();
        let rx = bus.subscribe_lossy_bounded(TopicFilter::exact(topics::SERIAL_RX), 65_536);
        let tx = bus.subscribe_lossy_bounded(TopicFilter::exact(topics::SERIAL_TX), 65_536);
        let system_logs =
            bus.subscribe_lossy_bounded(TopicFilter::exact(topics::LOG_SYSTEM), 4_096);
        let mut workbench = Workbench::new(bus.clone()).with_config(config);
        let _ = workbench.dispatch(AppCommand::RefreshPorts);
        let plugin_dir = config::user_plugins_dir();
        let _ = workbench.dispatch(AppCommand::DiscoverPlugins {
            roots: vec![plugin_dir],
        });
        let ui_events = workbench.subscribe_ui_events();
        let view = workbench.query_transport();

        let mut status_message = "已就绪".to_owned();
        if let Some(theme_choice) = settings.theme_path.as_deref()
            && let Err(error) = apply_theme_choice(theme_choice)
        {
            status_message = format!("加载主题失败：{error}");
        }

        let serial = SerialUi {
            baud_rate: settings.baud_rate.clone(),
            data_bits: settings.data_bits.clone(),
            stop_bits: settings.stop_bits.clone(),
            parity: settings.parity.clone(),
            auto_reconnect: settings.auto_reconnect,
            dtr: false,
            rts: false,
        };
        let sender_input = cx.new(|cx| {
            TextInput::new("输入指令后回车发送", "", cx)
                .mono()
                .font_size(px(12.5))
        });
        let baud_input = cx.new({
            let value = settings.baud_rate.clone();
            |cx| {
                TextInput::new("115200", value, cx)
                    .mono()
                    .font_size(px(12.))
            }
        });
        let term_search =
            cx.new(|cx| TextInput::new("搜索时间 / 端口 / 内容 / HEX", "", cx).font_size(px(11.5)));
        let log_search =
            cx.new(|cx| TextInput::new("搜索时间 / 来源 / 消息", "", cx).font_size(px(11.5)));
        let proxy_input = cx.new({
            let value = settings.network_proxy_url.clone();
            |cx| {
                TextInput::new("留空使用系统代理或直连", value, cx)
                    .mono()
                    .font_size(px(11.5))
            }
        });
        let periodic_input = cx.new({
            let value = settings.periodic_interval_ms.clone();
            |cx| TextInput::new("1000", value, cx).mono().font_size(px(11.5))
        });
        let net_host_input =
            cx.new(|cx| TextInput::new("主机，如 192.168.1.20", "", cx).font_size(px(11.5)));
        let net_port_input = cx.new(|cx| {
            TextInput::new("端口", "7125", cx)
                .mono()
                .font_size(px(11.5))
        });
        let net_key_input =
            cx.new(|cx| TextInput::new("API Key（可选）", "", cx).font_size(px(11.5)));

        let dynamic = dynamic::DynamicPanels::new(&bus);
        let (export_tx, export_rx) = std::sync::mpsc::channel();
        let (file_dialog_tx, file_dialog_rx) = std::sync::mpsc::channel();
        let mut terminal = TerminalState::default();
        terminal.set_limits(settings.terminal_max_entries);
        let mut logs = LogState::default();
        logs.set_limits(settings.log_max_entries);

        let state = Self {
            workbench,
            _bus: bus,
            rx,
            tx,
            system_logs,
            ui_events,
            view,
            selected_port: settings.selected_port.clone(),
            serial,
            settings: settings.clone(),
            sender: SenderState {
                input: sender_input,
                hex_mode: settings.sender_hex,
                line_ending: settings.line_ending,
                periodic_enabled: false,
                periodic_count: 0,
                periodic_next: None,
                show_history: false,
                last_enter_count: 0,
            },
            terminal,
            logs,
            baud_input,
            term_search,
            log_search,
            proxy_input,
            periodic_input,
            net_host_input,
            net_port_input,
            net_key_input,
            plugin_setting_inputs: HashMap::new(),
            plugin_confirm_uninstall: None,
            started: Instant::now(),
            last_refresh: Instant::now(),
            rx_bytes: 0,
            tx_bytes: 0,
            status_message,
            main_ratio: saved.main_ratio,
            sender_visible: saved.sender_visible,
            resize: None,
            dock: saved.dock,
            dragging_tab: None,
            split_bounds: Rc::new(RefCell::new(HashMap::new())),
            overlay: None,
            settings_category: SettingsCategory::Workspace,
            plugins_tab: 0,
            market: MarketplaceRuntime::default(),
            update: UpdateRuntime::default(),
            term_export_menu: false,
            log_export_menu: false,
            contribution_states: HashMap::new(),
            reconnect: None,
            export_tx,
            export_rx,
            dynamic,
            file_dialog_tx,
            file_dialog_rx,
            file_dialog_active: false,
        };
        Self::start_poll_loop(cx);
        state
    }

    fn start_poll_loop(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;
                let updated = this.update(cx, |this, cx| {
                    if this.tick(cx) {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        self.workbench.tick(self.started.elapsed().as_secs_f64());
        let mut changed = self.sync_inputs(cx);
        changed |= self.tick_plugins(cx);
        changed |= self.tick_dynamic(cx);
        changed |= self.poll_file_dialogs();
        changed |= self.tick_periodic_send(cx);
        changed |= self.tick_marketplace();
        changed |= self.tick_update(cx);

        if self.last_refresh.elapsed() >= REFRESH_PORTS_INTERVAL
            && !self
                .workbench
                .has_active_task_kind(TaskKind::RefreshPorts.as_str())
        {
            let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
            self.last_refresh = Instant::now();
        }

        let mut received_rows = false;
        while let Some(event) = self.rx.try_recv() {
            if self.ingest_serial_event(event) {
                received_rows = true;
                changed = true;
            }
        }
        while let Some(event) = self.tx.try_recv() {
            if self.ingest_serial_event(event) {
                changed = true;
            }
        }
        while let Some(event) = self.system_logs.try_recv() {
            if self.ingest_log_event(event) {
                changed = true;
            }
        }
        for closed in self.ui_events.drain_serial_disconnects(32) {
            let device_lost = closed.reason.as_str() == "device_lost";
            if device_lost && self.serial.auto_reconnect {
                self.selected_port = Some(closed.port.clone());
                self.reconnect = Some(ReconnectState {
                    port: closed.port.clone(),
                    next: Instant::now() + Duration::from_secs(2),
                    attempts: 0,
                });
                self.status_message = format!("{} 设备丢失，2 秒后自动重连", closed.port);
            } else {
                let reason = if device_lost {
                    "设备已拔出或链路失效"
                } else {
                    "用户关闭"
                };
                self.status_message = format!("{} 已断开（{reason}）", closed.port);
            }
            changed = true;
        }
        for event in self.ui_events.drain_status(16) {
            if let Payload::Json(payload) = event.payload
                && let Some(message) = payload.get("message").and_then(|value| value.as_str())
            {
                self.status_message = message.to_owned();
                changed = true;
            }
        }

        let view = self.workbench.query_transport();
        if view != self.view {
            let was_connected = self.view.connected.clone();
            let was_connecting = self.view.connecting
                || self
                    .workbench
                    .has_active_task_kind(TaskKind::ConnectSerial.as_str())
                || self
                    .workbench
                    .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
            if let Some(port) = view.connected.as_ref() {
                let port = port.as_str().to_owned();
                if was_connected
                    .as_ref()
                    .is_none_or(|previous| previous.as_str() != port)
                {
                    self.status_message = format!("已连接 {port}");
                }
                self.selected_port = Some(port);
                self.reconnect = None;
            } else if was_connected.is_some() {
                self.status_message = "端口已断开".to_owned();
            } else if was_connecting && !view.connecting {
                self.status_message = "连接失败，请查看日志".to_owned();
            }
            self.view = view;
            changed = true;
        }

        if let Some(state) = &self.reconnect {
            if self.connected_port().is_some() {
                self.reconnect = None;
            } else if Instant::now() >= state.next {
                let port = state.port.clone();
                let attempts = state.attempts;
                if attempts >= 5 {
                    self.reconnect = None;
                    self.status_message = format!("自动重连 {port} 失败");
                } else {
                    self.status_message = format!("正在重连 {port}（第 {} 次）…", attempts + 1);
                    self.connect_port(port.clone());
                    self.reconnect = Some(ReconnectState {
                        port,
                        next: Instant::now() + Duration::from_secs(2),
                        attempts: attempts + 1,
                    });
                }
                changed = true;
            }
        }
        if received_rows
            && self.terminal.auto_follow
            && self.dock.active_contains(PanelKind::Terminal)
        {
            self.terminal.scroll.scroll_to_bottom();
            changed = true;
        }
        if changed && self.terminal.dirty_visible {
            self.terminal.rebuild_visible();
        }
        if changed && self.logs.dirty_visible {
            self.logs.rebuild_visible();
        }
        changed
    }

    fn ingest_serial_event(&mut self, event: Event) -> bool {
        let direction = event.direction;
        let bytes = match &event.payload {
            Payload::Bytes(bytes) => bytes.clone(),
            Payload::Text(text) => text.as_bytes().to_vec(),
            Payload::Json(value) => value.to_string().into_bytes(),
            Payload::Empty => Vec::new(),
        };
        if bytes.is_empty() {
            return false;
        }
        if direction == Direction::Rx {
            self.rx_bytes += bytes.len() as u64;
        } else if direction == Direction::Tx {
            self.tx_bytes += bytes.len() as u64;
        }
        let port = event
            .meta_get("port")
            .and_then(|value| value.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                event
                    .source
                    .strip_prefix("serial:")
                    .unwrap_or(&event.source)
                    .to_owned()
            });
        let timestamp = format_timestamp_ms(event.timestamp_ms);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let hex = format_hex(&bytes);
        let lines: Vec<String> = if text.contains('\n') || text.contains('\r') {
            let mut lines = Vec::new();
            let mut current = String::new();
            for ch in text.chars() {
                if ch == '\n' || ch == '\r' {
                    lines.push(std::mem::take(&mut current));
                } else {
                    current.push(ch);
                }
            }
            if !current.is_empty() || lines.is_empty() {
                lines.push(current);
            }
            lines.retain(|line| !line.is_empty());
            if lines.is_empty() {
                vec![String::new()]
            } else {
                lines
            }
        } else {
            vec![text]
        };
        let mut changed = false;
        for line in lines {
            changed |= self.terminal.push(TermRow {
                id: 0,
                timestamp: timestamp.clone(),
                port: port.clone(),
                direction,
                text: line,
                hex: hex.clone(),
            });
        }
        changed
    }

    fn ingest_log_event(&mut self, event: Event) -> bool {
        let level = event
            .meta_get("level")
            .and_then(|value| value.as_str())
            .and_then(LogLevel::parse_name)
            .unwrap_or(LogLevel::Info);
        let message = event.payload.text_lossy();
        let timestamp = format_timestamp_ms(event.timestamp_ms);
        self.logs.push(LogRow {
            id: 0,
            timestamp,
            level,
            source: event.source,
            message,
        })
    }

    fn tick_dynamic(&mut self, cx: &mut Context<Self>) -> bool {
        let result = self.dynamic.tick(cx);
        let mut changed = result.changed;
        for id in result.opened {
            if self.dock.open_plugin_panel(id) {
                self.persist();
                changed = true;
            }
        }
        for id in result.closed {
            if self.dock.close_plugin_panel(id) {
                self.persist();
                changed = true;
            }
        }
        changed
    }

    fn poll_file_dialogs(&mut self) -> bool {
        let mut changed = false;
        if let Ok(result) = self.file_dialog_rx.try_recv() {
            self.file_dialog_active = false;
            if let Some(path) = result.path {
                if let Some(owner) = result.owner.as_deref() {
                    self.workbench
                        .authorize_plugin_file(owner, FileHandle::from_native_path(path.clone()));
                }
                self.workbench.publish_event(Event::new(
                    topics::UI_FORM_FILE_SELECTED,
                    "ui",
                    Direction::Internal,
                    Payload::Json(serde_json::json!({
                        "panel_id": result.panel_id,
                        "field_id": result.field_id,
                        "path": path.display().to_string(),
                    })),
                ));
                changed = true;
            }
        }
        if !self.file_dialog_active
            && let Some(event) = self.ui_events.try_file_browse()
            && let Payload::Json(value) = event.payload
        {
            self.spawn_file_dialog(&value);
        }
        changed
    }

    fn spawn_file_dialog(&mut self, value: &serde_json::Value) {
        let panel_id = value
            .get("panel_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let field_id = value
            .get("field_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let owner = self.dynamic.owner_of(&panel_id).map(str::to_owned);
        let filters: Vec<(String, Vec<String>)> = value
            .get("filters")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|filter| {
                        let name = filter
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let extensions = filter
                            .get("extensions")
                            .and_then(serde_json::Value::as_array)
                            .map(|exts| {
                                exts.iter()
                                    .filter_map(|v| v.as_str().map(str::to_owned))
                                    .collect()
                            })
                            .unwrap_or_default();
                        (name, extensions)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let tx = self.file_dialog_tx.clone();
        self.file_dialog_active = true;
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title("选择文件");
            for (name, extensions) in filters {
                if extensions.is_empty() || extensions[0] == "*" {
                    continue;
                }
                let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(name, &ext_refs);
            }
            let path = dialog.pick_file();
            let _ = tx.send(FileDialogResult {
                owner,
                panel_id,
                field_id,
                path,
            });
        });
    }

    fn persist(&self) {
        let state = layout::LayoutState {
            main_ratio: self.main_ratio,
            sender_visible: self.sender_visible,
            dock: self.dock.clone(),
            settings: self.settings.clone(),
        };
        if let Err(error) = layout::save_layout(&layout::layout_path(), &state) {
            eprintln!("保存 GPUI 布局失败：{error}");
        }
    }

    fn serial_settings(&self) -> SerialSettings {
        parse_serial_settings(
            &self.serial.baud_rate,
            &self.serial.data_bits,
            &self.serial.stop_bits,
            &self.serial.parity,
        )
    }

    fn connected_port(&self) -> Option<String> {
        self.view
            .connected
            .as_ref()
            .map(|port| port.as_str().to_owned())
            .or_else(|| self.view.open_ports.first().cloned())
    }

    fn selected_or_first_port(&self) -> Option<String> {
        self.selected_port
            .clone()
            .filter(|port| {
                self.view
                    .ports
                    .iter()
                    .any(|candidate| candidate.label == *port)
            })
            .or_else(|| self.view.ports.first().map(|port| port.label.clone()))
    }

    fn connect_port(&mut self, port_name: String) {
        self.selected_port = Some(port_name.clone());
        let settings = self.serial_settings();
        let _ = self
            .workbench
            .dispatch(AppCommand::SetSerialSettings { settings });
        match self.workbench.dispatch(AppCommand::Connect {
            port: PortId::new(port_name.clone()),
            settings,
        }) {
            Ok(_) => self.status_message = format!("正在连接 {port_name}…"),
            Err(error) => self.status_message = error.to_string(),
        }
    }

    fn disconnect_current(&mut self) {
        self.reconnect = None;
        let Some(port) = self.connected_port() else {
            self.status_message = "当前没有已打开的端口".to_owned();
            return;
        };
        match self.workbench.dispatch(AppCommand::Disconnect {
            port: PortId::new(port.clone()),
        }) {
            Ok(_) => self.status_message = format!("已请求断开 {port}"),
            Err(error) => self.status_message = error.to_string(),
        }
    }

    fn apply_serial_settings(&mut self) {
        let settings = self.serial_settings();
        if let Err(error) = self
            .workbench
            .dispatch(AppCommand::SetSerialSettings { settings })
        {
            self.status_message = error.to_string();
        }
    }

    /// 读取输入实体并同步到应用状态；返回状态是否有变化。
    fn sync_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;

        let baud = self.baud_input.read(cx).value().to_owned();
        if baud != self.serial.baud_rate
            && !baud.is_empty()
            && baud.chars().all(|ch| ch.is_ascii_digit())
            && baud.parse::<u32>().is_ok()
        {
            self.serial.baud_rate = baud.clone();
            self.settings.baud_rate = baud;
            self.apply_serial_settings();
            self.persist();
            changed = true;
        }

        let enter_count = self.sender.input.read(cx).enter_count();
        if enter_count != self.sender.last_enter_count {
            self.sender.last_enter_count = enter_count;
            if let Err(error) = self.send_from_input(cx) {
                self.status_message = error;
            }
            changed = true;
        }

        let term_query = self.term_search.read(cx).value().to_owned();
        if term_query != self.terminal.query {
            self.terminal.set_query(term_query);
            changed = true;
        }
        let log_query = self.log_search.read(cx).value().to_owned();
        if log_query != self.logs.query {
            self.logs.set_query(log_query);
            changed = true;
        }

        let proxy = self.proxy_input.read(cx).value().to_owned();
        if proxy != self.settings.network_proxy_url {
            self.settings.network_proxy_url = proxy;
            self.persist();
            changed = true;
        }

        let periodic = self.periodic_input.read(cx).value().to_owned();
        if periodic != self.settings.periodic_interval_ms {
            self.settings.periodic_interval_ms = periodic;
            if self.sender.periodic_enabled {
                self.sender.periodic_next = None;
            }
            self.persist();
            changed = true;
        }

        if self.terminal.max_rows != self.settings.terminal_max_entries {
            self.terminal.set_limits(self.settings.terminal_max_entries);
            changed = true;
        }
        if self.logs.max_rows != self.settings.log_max_entries {
            self.logs.set_limits(self.settings.log_max_entries);
            changed = true;
        }
        while let Ok(result) = self.export_rx.try_recv() {
            match result {
                Ok(message) => self.status_message = message,
                Err(error) => self.status_message = error,
            }
            changed = true;
        }
        let keys: Vec<String> = self.plugin_setting_inputs.keys().cloned().collect();
        for key in keys {
            let Some((plugin_id, setting_id)) = key.split_once('\0') else {
                continue;
            };
            let Some(entity) = self.plugin_setting_inputs.get(&key) else {
                continue;
            };
            let text = entity.read(cx).value().to_owned();
            let current = self.workbench.plugin_setting_value(
                plugin_id,
                setting_id,
                serde_json::Value::String(String::new()),
            );
            if current.as_str().unwrap_or_default() != text {
                if let Err(error) = self.workbench.set_plugin_setting(
                    plugin_id,
                    setting_id,
                    serde_json::Value::String(text),
                ) {
                    self.status_message = format!("保存插件设置失败：{error}");
                }
                changed = true;
            }
        }
        changed
    }

    fn tick_plugins(&mut self, _cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        // 恢复配置中启用的插件：初始扫描完成后只在 Discovered 状态尝试一次。
        for plugin_id in self.workbench.query_enabled_plugin_ids() {
            if self.workbench.plugin_state(&plugin_id) == Some(PluginStateView::Discovered)
                && self
                    .workbench
                    .dispatch(AppCommand::EnablePlugin { plugin_id })
                    .is_ok()
            {
                changed = true;
            }
        }
        if self.workbench.process_plugin_lifecycle() > 0 {
            changed = true;
        }
        for event in self.ui_events.drain_contribution_set_value(64) {
            if let Payload::Json(payload) = event.payload
                && payload.get("panel_id").and_then(|value| value.as_str())
                    == Some("__contribution__")
                && let Some(field_id) = payload.get("field_id").and_then(|value| value.as_str())
                && let Some(value) = payload.get("value")
            {
                let plugin_id = event
                    .source
                    .strip_prefix("plugin:")
                    .unwrap_or(&event.source);
                self.contribution_states
                    .insert(format!("{plugin_id}:{field_id}"), value.clone());
                changed = true;
            }
        }
        for plugin_id in self.workbench.take_plugin_cleanup_requests() {
            self.workbench.clear_plugin_file_authorization(&plugin_id);
            let prefix = format!("{plugin_id}:");
            self.contribution_states
                .retain(|key, _| !key.starts_with(&prefix));
            changed = true;
        }
        changed
    }

    fn periodic_interval(&self) -> Option<Duration> {
        let value = self
            .settings
            .periodic_interval_ms
            .trim()
            .parse::<f64>()
            .ok()?;
        if value.is_finite() && (1.0..=MAX_PERIODIC_INTERVAL_MS).contains(&value) {
            Duration::try_from_secs_f64(value / 1000.0).ok()
        } else {
            None
        }
    }

    fn tick_periodic_send(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.sender.periodic_enabled {
            self.sender.periodic_next = None;
            return false;
        }
        if self.connected_port().is_none() {
            self.sender.periodic_enabled = false;
            self.sender.periodic_next = None;
            self.status_message = "周期发送已停止：目标串口未打开".to_owned();
            return true;
        }
        let Some(interval) = self.periodic_interval() else {
            self.sender.periodic_enabled = false;
            self.sender.periodic_next = None;
            self.status_message = "周期发送间隔必须是 1–86400000 之间的数字".to_owned();
            return true;
        };
        let now = Instant::now();
        let Some(mut next) = self.sender.periodic_next else {
            self.sender.periodic_next = Some(now + interval);
            return true;
        };
        if now < next {
            return false;
        }
        match self.send_from_input(cx) {
            Ok(()) => {
                self.sender.periodic_count = self.sender.periodic_count.wrapping_add(1);
                next += interval;
                if next <= now {
                    next = now + interval;
                }
                self.sender.periodic_next = Some(next);
                true
            }
            Err(error) => {
                self.sender.periodic_enabled = false;
                self.sender.periodic_next = None;
                self.status_message = format!(
                    "周期发送已在第 {} 次后停止：{error}",
                    self.sender.periodic_count
                );
                true
            }
        }
    }

    fn send_from_input(&mut self, cx: &Context<Self>) -> Result<(), String> {
        let Some(port) = self.connected_port() else {
            return Err("未连接端口，无法发送".to_owned());
        };
        let text = self.sender.input.read(cx).value().to_owned();
        if text.trim().is_empty() {
            return Err("发送内容为空".to_owned());
        }
        let command = if self.sender.hex_mode {
            AppCommand::SendHex {
                port: PortId::new(port),
                hex: text.clone(),
                strict: true,
            }
        } else {
            AppCommand::SendText {
                port: PortId::new(port),
                text: format!("{text}{}", self.sender.line_ending.suffix()),
            }
        };
        self.workbench
            .dispatch(command)
            .map_err(|error| error.to_string())?;
        self.record_send_history(text, cx);
        self.status_message = "已提交发送".to_owned();
        Ok(())
    }

    fn record_send_history(&mut self, text: String, cx: &Context<Self>) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let _ = cx;
        self.settings.send_history.retain(|entry| entry != &text);
        self.settings.send_history.push(text);
        if self.settings.send_history.len() > MAX_SEND_HISTORY {
            let excess = self.settings.send_history.len() - MAX_SEND_HISTORY;
            self.settings.send_history.drain(0..excess);
        }
        self.persist();
    }

    fn submit_send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.send_from_input(cx) {
            self.status_message = error;
        }
        cx.notify();
    }

    fn network_settings(&self) -> tool_updater::NetworkSettings {
        let proxy = (!self.settings.network_proxy_url.trim().is_empty())
            .then(|| self.settings.network_proxy_url.clone());
        tool_updater::NetworkSettings::with_proxy(proxy)
    }

    fn tick_marketplace(&mut self) -> bool {
        let mut changed = false;
        if let Some(handle) = self.market.refresh_handle.take() {
            if handle.is_finished() {
                self.market.refreshing = false;
                match handle.join() {
                    Ok(Ok(fetched)) => {
                        let diagnostics = fetched.network_diagnostics.summary();
                        self.market.view = Some(MarketplaceView::from(fetched.registry.clone()));
                        self.market.registry = Some(fetched.registry);
                        self.market.error = None;
                        self.status_message = format!("市场索引已刷新（{diagnostics}）");
                    }
                    Ok(Err(error)) => {
                        self.market.error = Some(error.clone());
                        self.status_message = error;
                    }
                    Err(_) => {
                        let message = "刷新市场索引线程异常退出".to_owned();
                        self.market.error = Some(message.clone());
                        self.status_message = message;
                    }
                }
                changed = true;
            } else {
                self.market.refresh_handle = Some(handle);
            }
        }
        if let Some(mut job) = self.market.install_job.take() {
            let raw = job.progress.load(Ordering::Relaxed) as f32 / 1000.0;
            self.market.progress.insert(job.plugin_id.clone(), raw);
            if let Some(handle) = job.handle.take() {
                if handle.is_finished() {
                    let id = job.plugin_id.clone();
                    self.market.installing_ids.remove(&id);
                    self.market.progress.remove(&id);
                    match handle.join() {
                        Ok(Ok(())) => {
                            let _ = self.workbench.dispatch(AppCommand::DiscoverPlugins {
                                roots: vec![config::user_plugins_dir()],
                            });
                            self.status_message = format!("插件 {id} 安装成功，可在「已安装」启用");
                        }
                        Ok(Err(error)) => {
                            self.status_message = format!("安装 {id} 失败：{error}");
                        }
                        Err(_) => {
                            self.status_message = format!("安装 {id} 线程异常退出");
                        }
                    }
                    changed = true;
                } else {
                    job.handle = Some(handle);
                    self.market.install_job = Some(job);
                    changed = true;
                }
            }
        }
        changed
    }

    fn start_marketplace_refresh(&mut self) {
        if self.market.refresh_handle.is_some() {
            return;
        }
        self.market.refreshing = true;
        self.market.error = None;
        self.status_message = "正在刷新插件市场索引…".to_owned();
        let url = self
            .market
            .url
            .clone()
            .unwrap_or_else(|| tool_marketplace::DEFAULT_REGISTRY_URL.to_owned());
        let network = self.network_settings();
        self.market.refresh_handle = Some(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(tool_marketplace::fetch_registry(&url, &network))
        }));
    }

    fn start_marketplace_install(&mut self, plugin_id: &str) {
        if self.market.install_job.is_some() {
            self.status_message = "已有插件正在安装，请稍候".to_owned();
            return;
        }
        let Some(entry) = self
            .market
            .registry
            .as_ref()
            .and_then(|registry| registry.plugins.iter().find(|p| p.id == plugin_id))
            .cloned()
        else {
            self.status_message = "市场条目不存在，请先刷新索引".to_owned();
            return;
        };
        let was_active = matches!(
            self.workbench.plugin_state(plugin_id),
            Some(PluginStateView::Running | PluginStateView::Enabled | PluginStateView::Finished)
        );
        if was_active {
            let _ = self.workbench.dispatch(AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            });
        }
        self.market.installing_ids.insert(plugin_id.to_owned());
        self.market.progress.insert(plugin_id.to_owned(), 0.0);
        let install_dir = config::user_plugins_dir();
        let network = self.network_settings();
        let progress = Arc::new(AtomicU64::new(0));
        let progress_clone = progress.clone();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(tool_marketplace::install_plugin(
                &entry,
                &install_dir,
                &network,
                move |downloaded, total| {
                    let pct = if total > 0 {
                        ((downloaded as f64 / total as f64) * 1000.0) as u64
                    } else {
                        0
                    };
                    progress_clone.store(pct, Ordering::Relaxed);
                },
            ))
        });
        self.market.install_job = Some(MarketplaceInstallJob {
            plugin_id: plugin_id.to_owned(),
            progress,
            handle: Some(handle),
        });
    }

    fn uninstall_plugin(&mut self, plugin_id: &str) {
        let plugin_dir = config::user_plugins_dir();
        let was_active = matches!(
            self.workbench.plugin_state(plugin_id),
            Some(
                PluginStateView::Running
                    | PluginStateView::Enabled
                    | PluginStateView::Finished
                    | PluginStateView::Failed
            )
        );
        if was_active
            && let Err(error) = self.workbench.dispatch(AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            })
        {
            log::warn!("marketplace: 卸载前禁用 {plugin_id} 失败（继续卸载）：{error}");
        }
        let target = plugin_dir.join(plugin_id);
        if target.exists()
            && let Err(_remove_error) = std::fs::remove_dir_all(&target)
        {
            let old_dir = tool_marketplace::ensure_unique_dir(
                &plugin_dir.join(format!("{plugin_id}.old.{}", std::process::id())),
            );
            if let Err(error) = std::fs::rename(&target, &old_dir) {
                self.status_message = format!(
                    "卸载 {plugin_id} 失败：无法删除或暂存目录（{error}）。请先禁用该插件后重试"
                );
                return;
            }
            let _ = std::fs::remove_dir_all(&old_dir);
        }
        let _ = self.workbench.dispatch(AppCommand::DiscoverPlugins {
            roots: vec![plugin_dir],
        });
        if let Ok(enabled) = serde_json::to_value(&self.settings.enabled_plugins) {
            let _ = enabled;
        }
        self.settings.enabled_plugins.retain(|id| id != plugin_id);
        self.persist();
        self.status_message = format!("插件 {plugin_id} 已卸载");
    }

    fn set_plugin_enabled(&mut self, plugin_id: &str, enable: bool) {
        let command = if enable {
            AppCommand::EnablePlugin {
                plugin_id: plugin_id.to_owned(),
            }
        } else {
            AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            }
        };
        match self.workbench.dispatch(command) {
            Ok(_) => {
                if enable {
                    if !self
                        .settings
                        .enabled_plugins
                        .iter()
                        .any(|id| id == plugin_id)
                    {
                        self.settings.enabled_plugins.push(plugin_id.to_owned());
                    }
                    self.status_message = format!("已启用插件 {plugin_id}");
                } else {
                    self.settings.enabled_plugins.retain(|id| id != plugin_id);
                    let closed = self.dynamic.remove_by_plugin(plugin_id);
                    for id in &closed {
                        self.dock.close_plugin_panel(*id);
                    }
                    self.status_message = format!("已禁用插件 {plugin_id}");
                }
                self.persist();
            }
            Err(error) => self.status_message = error.to_string(),
        }
    }

    fn tick_update(&mut self, _cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        if let Some(progress) = &self.update.download_progress_arc {
            let raw = progress.load(Ordering::Relaxed) as f32 / 1000.0;
            if raw != self.update.download_progress {
                self.update.download_progress = raw;
                changed = true;
            }
        }
        if self.update.want_restart && !self.restart_for_update() {
            return true;
        }
        if let Some(handle) = self.update.check_handle.take() {
            if handle.is_finished() {
                self.update.checking = false;
                match handle.join() {
                    Ok(Ok(result)) => {
                        if result.cached {
                            self.update.latest_version = Some(result.version);
                        } else if result.download_url.is_empty() {
                            self.update.latest_version = Some(result.version);
                            self.status_message = "已是最新版本".to_owned();
                        } else {
                            self.update.latest_version = Some(result.version);
                            self.update.changelog = result.changelog;
                            self.update.update_available = true;
                            self.update.expected_sha256 = Some(result.sha256);
                            self.update.download_url = Some(result.download_url);
                            self.update.error = None;
                            self.status_message = "发现新版本".to_owned();
                        }
                    }
                    Ok(Err(error)) => {
                        self.update.error = Some(error.clone());
                        self.status_message = error;
                    }
                    Err(_) => {
                        self.update.error = Some("检查更新线程异常退出".into());
                    }
                }
                changed = true;
            } else {
                self.update.check_handle = Some(handle);
            }
        }
        if let Some(handle) = self.update.download_handle.take() {
            if handle.is_finished() {
                self.update.downloading = false;
                match handle.join() {
                    Ok(Ok(_)) => {
                        self.update.download_progress = 1.0;
                        self.update.downloaded = true;
                        self.update.error = None;
                        self.status_message = "更新包下载完成".to_owned();
                    }
                    Ok(Err(error)) => {
                        self.update.error = Some(error.clone());
                        self.status_message = error;
                    }
                    Err(_) => {
                        self.update.error = Some("下载更新线程异常退出".into());
                    }
                }
                changed = true;
            } else {
                self.update.download_handle = Some(handle);
            }
        }
        if !self.update.auto_checked
            && !self.update.checking
            && self.update.check_handle.is_none()
            && self.update.error.is_none()
            && self.update.latest_version.is_none()
            && !self.update.force_check
        {
            self.update.auto_checked = true;
            self.start_update_check(false);
            changed = true;
        }
        if self.update.force_check && !self.update.checking && self.update.check_handle.is_none() {
            self.start_update_check(true);
            changed = true;
        }
        changed
    }

    fn start_update_check(&mut self, force: bool) {
        self.update.checking = true;
        self.update.force_check = false;
        self.update.error = None;
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let network = self.network_settings();
        self.update.check_handle = Some(std::thread::spawn(move || {
            if let Some(cached) = cached_check_result(tool_updater::read_check_cache, force) {
                return Ok(cached);
            }
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(async {
                let info = tool_updater::update_info::fetch_update_info_with_network_settings(
                    tool_updater::UPDATE_JSON_URL,
                    &network,
                )
                .await?;
                let had_update =
                    tool_updater::update_info::is_newer_version(&info.version, &current_version);
                if let Err(error) =
                    tool_updater::write_check_cache(&info.version, had_update, &info.sha256)
                {
                    log::warn!("write_check_cache failed: {error}");
                }
                if !had_update {
                    return Ok(UpdateCheckResult {
                        version: info.version.clone(),
                        download_url: String::new(),
                        sha256: info.sha256.clone(),
                        changelog: Vec::new(),
                        cached: false,
                    });
                }
                Ok(UpdateCheckResult {
                    version: info.version.clone(),
                    download_url: info.download_url.clone(),
                    sha256: info.sha256.clone(),
                    changelog: info.changelog.clone(),
                    cached: false,
                })
            })
        }));
    }

    fn force_check_update(&mut self) {
        self.update.force_check = true;
        self.update.error = None;
        self.update.latest_version = None;
        self.update.update_available = false;
        self.update.changelog.clear();
    }

    fn start_update_download(&mut self) {
        let Some(url) = self.update.download_url.clone() else {
            self.update.error = Some("无下载 URL".into());
            return;
        };
        let Some(expected_sha256) = self.update.pinned_sha256().map(str::to_owned) else {
            self.update.error = Some("更新清单未提供合法的包摘要，已拒绝下载".into());
            return;
        };
        self.update.downloading = true;
        self.update.download_progress = 0.0;
        self.update.error = None;
        let progress = Arc::new(AtomicU64::new(0));
        let progress_clone = progress.clone();
        let network = self.network_settings();
        self.update.download_handle = Some(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(tool_updater::download_update_with_network_settings(
                &url,
                &network,
                move |downloaded, total| {
                    let pct = if total > 0 {
                        ((downloaded as f64 / total as f64) * 1000.0) as u64
                    } else {
                        0
                    };
                    progress_clone.store(pct, Ordering::Relaxed);
                },
                &expected_sha256,
            ))
        }));
        self.update.download_progress_arc = Some(progress);
    }

    fn restart_for_update(&mut self) -> bool {
        let Some((version, sha256)) = self
            .update
            .latest_version
            .as_ref()
            .zip(self.update.pinned_sha256())
            .map(|(version, pin)| (version.clone(), pin.to_owned()))
        else {
            self.update.want_restart = false;
            self.update.error = Some("更新信息不完整，请重新下载更新".into());
            return false;
        };
        self.persist();
        if let Err(error) = tool_updater::write_update_manifest(&version, &sha256) {
            self.update.want_restart = false;
            self.update.error = Some(format!("写入更新标记失败：{error}"));
            return false;
        }
        let exe_path = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.update.want_restart = false;
                self.update.error = Some(format!("定位当前程序失败：{error}"));
                return false;
            }
        };
        if let Err(error) = tool_updater::launch_update_helper(&exe_path) {
            self.update.want_restart = false;
            self.update.error = Some(format!("启动更新助手失败：{error}"));
            return false;
        }
        std::process::exit(0);
    }

    fn apply_theme_and_persist(&mut self, choice: &str) {
        match apply_theme_choice(choice) {
            Ok(()) => {
                self.settings.theme_path = Some(choice.to_owned());
                self.status_message = format!("已应用主题：{choice}");
                self.persist();
            }
            Err(error) => {
                self.status_message = format!("加载主题失败：{error}");
            }
        }
    }

    fn resolved_contributions(&self, slot: &str) -> Vec<ResolvedContribution> {
        let mut items = Vec::new();
        let plugins = self.workbench.query_plugins();
        for summary in plugins.summaries {
            if !matches!(
                summary.state,
                PluginStateView::Enabled | PluginStateView::Running
            ) {
                continue;
            }
            for contribution in &summary.contributes.ui {
                if contribution.slot != slot || !contribution.visible {
                    continue;
                }
                let command_title = contribution.command.as_ref().and_then(|command| {
                    summary
                        .contributes
                        .commands
                        .iter()
                        .find(|candidate| candidate.id == *command)
                        .map(|candidate| candidate.title.clone())
                });
                items.push(ResolvedContribution {
                    plugin_id: summary.id.clone(),
                    plugin_name: summary.name.clone(),
                    id: contribution.id.clone(),
                    slot: contribution.slot.clone(),
                    kind: contribution.kind.clone(),
                    title: contribution
                        .title
                        .clone()
                        .or(command_title)
                        .or_else(|| contribution.command.clone())
                        .unwrap_or_else(|| contribution.id.clone()),
                    command: contribution.command.clone(),
                    order: contribution.order,
                    enabled: contribution.enabled,
                    record_send_input: contribution.record_send_input,
                    default: contribution.default.clone(),
                    permissions: summary.permissions.clone(),
                });
            }
        }
        items.sort_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then_with(|| a.plugin_name.cmp(&b.plugin_name))
                .then_with(|| a.title.cmp(&b.title))
        });
        items
    }

    fn contribution_context(&self, slot: &str, cx: &Context<Self>) -> serde_json::Value {
        if !slot.starts_with("send.") {
            return serde_json::json!({ "slot": slot });
        }
        let input = self.sender.input.read(cx).value().to_owned();
        serde_json::json!({
            "slot": slot,
            "send": {
                "input": input,
                "target_port": self.connected_port(),
                "target_port_open": self.connected_port().is_some(),
                "hex_mode": self.sender.hex_mode,
                "line_ending": {
                    "label": self.sender.line_ending.label(),
                    "suffix": self.sender.line_ending.suffix(),
                },
                "periodic_enabled": self.sender.periodic_enabled,
                "periodic_interval_ms": self.settings.periodic_interval_ms,
            },
            "serial": {
                "selected_port": self.selected_port,
                "open_ports": self.workbench.open_port_names(),
            }
        })
    }

    fn publish_plugin_command_execute(
        &self,
        plugin_id: &str,
        command_id: &str,
        payload: &serde_json::Value,
    ) {
        let mut payload = payload.clone();
        if let Some(object) = payload.as_object_mut() {
            object.insert("plugin_id".into(), serde_json::json!(plugin_id));
            object.insert("command".into(), serde_json::json!(command_id));
            object.insert("origin".into(), serde_json::json!("host.command"));
        }
        self.workbench.publish_event(Event::new(
            topics::PLUGIN_COMMAND_EXECUTE,
            "plugin.command",
            Direction::Internal,
            Payload::Json(payload),
        ));
    }

    fn activate_contribution(&mut self, item: &ResolvedContribution, cx: &mut Context<Self>) {
        if item.slot.starts_with("send.") && item.record_send_input {
            let input = self.sender.input.read(cx).value().to_owned();
            self.record_send_history(input, cx);
        }
        if item.slot.starts_with("send.")
            && item
                .permissions
                .iter()
                .any(|permission| permission == "fs.read.user_selected")
        {
            let input = self.sender.input.read(cx).value().to_owned();
            let trimmed = input.trim();
            if !trimmed.is_empty()
                && !trimmed.contains('\n')
                && let Some(path) = Path::new(trimmed.trim_matches('"'))
                    .is_file()
                    .then(|| PathBuf::from(trimmed.trim_matches('"')))
            {
                self.workbench.authorize_plugin_file(
                    &item.plugin_id,
                    tool_platform::storage::FileHandle::from_native_path(path),
                );
            }
        }
        let context = self.contribution_context(&item.slot, cx);
        let payload = serde_json::json!({
            "plugin_id": item.plugin_id,
            "contribution_id": item.id,
            "slot": item.slot,
            "kind": item.kind,
            "command": item.command,
            "context": context,
        });
        if let Some(command) = item.command.as_deref() {
            self.publish_plugin_command_execute(&item.plugin_id, command, &payload);
        }
    }

    fn contribution_element(
        &self,
        item: ResolvedContribution,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state_key = format!("{}:{}", item.plugin_id, item.id);
        let state = self.contribution_states.get(&state_key);
        match item.kind.to_ascii_lowercase().as_str() {
            "separator" => div()
                .w(px(1.))
                .h(px(16.))
                .mx(px(2.))
                .bg(tool_ui::theme::c(BORDER_SUBTLE))
                .into_any_element(),
            "label" | "status" => {
                let text = state
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| item.title.clone());
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(text)
                    .into_any_element()
            }
            "progress" => {
                let raw = state
                    .and_then(|value| {
                        value
                            .get("value")
                            .and_then(|v| v.as_f64())
                            .or_else(|| value.as_f64())
                    })
                    .or_else(|| item.default.as_f64())
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0) as f32;
                let text = state
                    .and_then(|value| value.get("text").and_then(|v| v.as_str()))
                    .unwrap_or("")
                    .to_owned();
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        div()
                            .w(px(46.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                            .child(
                                div()
                                    .w(relative(raw))
                                    .h_full()
                                    .rounded_full()
                                    .bg(tool_ui::theme::c(ACCENT)),
                            ),
                    )
                    .child(text)
                    .into_any_element()
            }
            "toggle" => {
                let current = state
                    .and_then(|value| value.as_bool())
                    .unwrap_or_else(|| item.default.as_bool().unwrap_or(false));
                div()
                    .id(format!("contrib-toggle:{}", state_key))
                    .flex()
                    .items_center()
                    .px(px(7.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if current {
                        tool_ui::theme::c(ACCENT)
                    } else {
                        tool_ui::theme::c(BORDER_SUBTLE)
                    })
                    .bg(if current {
                        tool_ui::theme::a(0x7C8CFF1A)
                    } else {
                        tool_ui::theme::c(tool_ui::theme::BG_INPUT)
                    })
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = !current;
                        this.contribution_states
                            .insert(state_key.clone(), serde_json::json!(next));
                        let context = this.contribution_context(&item.slot, cx);
                        let payload = serde_json::json!({
                            "plugin_id": item.plugin_id,
                            "contribution_id": item.id,
                            "slot": item.slot,
                            "kind": "toggle",
                            "command": item.command,
                            "state": next,
                            "context": context,
                        });
                        if let Some(command) = item.command.as_deref() {
                            this.publish_plugin_command_execute(&item.plugin_id, command, &payload);
                        }
                        cx.notify();
                    }))
                    .child(item.title.clone())
                    .into_any_element()
            }
            "button" | "small_button" | "" => {
                let title = item.title.clone();
                let enabled = item.enabled;
                div()
                    .id(format!("contrib-button:{}", state_key))
                    .flex()
                    .items_center()
                    .px(px(7.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .when(enabled, |el| el.cursor_pointer())
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                    .text_size(px(10.5))
                    .text_color(if enabled {
                        tool_ui::theme::c(TEXT_SECONDARY)
                    } else {
                        tool_ui::theme::c(TEXT_FAINT)
                    })
                    .when(enabled, |el| {
                        el.hover(|style| {
                            style
                                .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                                .border_color(tool_ui::theme::c(BORDER_STRONG))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.activate_contribution(&item, cx);
                            cx.notify();
                        }))
                    })
                    .child(title)
                    .into_any_element()
            }
            other => div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(format!("不支持: {other}"))
                .into_any_element(),
        }
    }

    fn contributions_row(&self, slot: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.resolved_contributions(slot);
        div().flex().items_center().gap(px(4.)).children(
            items
                .into_iter()
                .map(|item| self.contribution_element(item, cx)),
        )
    }

    fn input_box(
        &self,
        entity: Entity<TextInput>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus_entity = entity.clone();
        div()
            .flex()
            .items_center()
            .w(width)
            .h(px(30.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_this, _, window, cx| {
                    let handle = focus_entity.focus_handle(cx);
                    window.focus(&handle, cx);
                }),
            )
            .child(entity)
    }

    fn render_overlay(&mut self, page: OverlayPage, cx: &mut Context<Self>) -> AnyElement {
        let (title, body) = match page {
            OverlayPage::Settings => ("设置", self.settings_overlay_body(cx).into_any_element()),
            OverlayPage::Plugins => ("插件", self.plugins_overlay_body(cx).into_any_element()),
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("overlay-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(tool_ui::theme::a(0x00000099))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.overlay = None;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .relative()
                    .occlude()
                    .flex()
                    .flex_col()
                    .w(px(780.))
                    .h(px(640.))
                    .rounded(px(14.))
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(46.))
                            .flex_shrink_0()
                            .px(px(16.))
                            .border_b_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .child(
                                div()
                                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                                    .text_size(px(13.))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    .child(title),
                            )
                            .child(icon_button(
                                "overlay-close",
                                icons::CLOSE,
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.overlay = None;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    fn settings_overlay_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .w(px(132.))
                    .flex_shrink_0()
                    .p(px(10.))
                    .border_r_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .bg(tool_ui::theme::a(0xFFFFFF03))
                    .children(SettingsCategory::ALL.into_iter().map(|category| {
                        let active = self.settings_category == category;
                        let id = format!("settings-nav-{:?}", category);
                        div()
                            .id(id)
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .font(tool_ui::theme::ui_font(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            }))
                            .when(active, |el| {
                                el.bg(tool_ui::theme::c(tool_ui::theme::BG_SELECTED))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            })
                            .when(!active, |el| el.text_color(tool_ui::theme::c(TEXT_MUTED)))
                            .hover(|style| {
                                style
                                    .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings_category = category;
                                cx.notify();
                            }))
                            .child(category.label())
                    })),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .child(match self.settings_category {
                        SettingsCategory::Workspace => {
                            self.settings_workspace(cx).into_any_element()
                        }
                        SettingsCategory::Appearance => {
                            self.settings_appearance(cx).into_any_element()
                        }
                        SettingsCategory::Network => self.settings_network(cx).into_any_element(),
                        SettingsCategory::Data => self.settings_data(cx).into_any_element(),
                        SettingsCategory::Plugins => self.settings_plugins(cx).into_any_element(),
                        SettingsCategory::About => self.settings_about(cx).into_any_element(),
                    }),
            )
    }

    fn config_path_row(&self, label: &'static str, path: PathBuf, cx: &mut Context<Self>) -> Div {
        let path_text = path.display().to_string();
        let copy_text = path_text.clone();
        let open_path = path.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .overflow_hidden()
                            .child(path_text),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(mini_button(
                        format!("config-copy:{label}"),
                        "复制",
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                copy_text.clone(),
                            ));
                            this.status_message = format!("已复制{label}路径");
                            cx.notify();
                        }),
                    ))
                    .child(mini_button(
                        format!("config-open:{label}"),
                        "打开",
                        false,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(parent) = open_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if let Err(error) = open::that(&open_path) {
                                this.status_message = format!("打开{label}失败：{error}");
                            }
                            cx.notify();
                        }),
                    )),
            )
    }

    fn settings_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = config::legacy_workspace_path().unwrap_or_default();
        let gpui_path = layout::layout_path();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("配置与工作区"))
            .child(self.config_path_row("配置目录 workspace.json", workspace, cx))
            .child(self.config_path_row("GPUI 布局 gpui-workspace.json", gpui_path, cx))
            .child(self.config_path_row("插件目录", config::user_plugins_dir(), cx))
            .child(self.config_path_row("主题目录", config::user_themes_dir(), cx))
            .child(self.config_path_row("插件配置目录", config::plugin_config_dir(), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(ghost_button(
                        "settings-reset-layout",
                        None,
                        "恢复默认布局",
                        cx.listener(|this, _, _, cx| {
                            this.dock.reset();
                            this.main_ratio = layout::DEFAULT_MAIN_RATIO;
                            this.sender_visible = true;
                            this.dragging_tab = None;
                            this.resize = None;
                            this.persist();
                            this.status_message = "已恢复默认布局".to_owned();
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child("仅重置面板位置，不修改主题、串口和插件状态"),
                    ),
            )
    }

    fn settings_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_dir = config::user_themes_dir();
        let _ = std::fs::create_dir_all(&theme_dir);
        let choices = tool_ui::theme::discover_themes(&theme_dir);
        let current = self.settings.theme_path.clone();
        let open_dir = theme_dir.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("界面主题"))
            .child(div().flex().flex_wrap().gap(px(6.)).children(
                choices.into_iter().enumerate().map(|(index, choice)| {
                    let value = choice
                        .path
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| choice.id.clone());
                    let selected = current.as_deref() == Some(value.as_str());
                    div()
                        .id(("theme-choice", index))
                        .px(px(9.))
                        .py(px(5.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .border_1()
                        .border_color(if selected {
                            tool_ui::theme::c(ACCENT)
                        } else {
                            tool_ui::theme::c(BORDER_SUBTLE)
                        })
                        .bg(if selected {
                            tool_ui::theme::a(0x7C8CFF1F)
                        } else {
                            tool_ui::theme::c(tool_ui::theme::BG_INPUT)
                        })
                        .text_size(px(11.))
                        .text_color(if selected {
                            tool_ui::theme::c(TEXT_PRIMARY)
                        } else {
                            tool_ui::theme::c(TEXT_SECONDARY)
                        })
                        .hover(|style| style.border_color(tool_ui::theme::c(BORDER_STRONG)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_theme_and_persist(&value);
                            cx.notify();
                        }))
                        .child(choice.name)
                }),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(ghost_button(
                        "theme-default",
                        None,
                        "恢复默认主题",
                        cx.listener(|this, _, _, cx| {
                            tool_ui::theme::reset_theme();
                            this.settings.theme_path = None;
                            this.persist();
                            this.status_message = "已恢复默认主题".to_owned();
                            cx.notify();
                        }),
                    ))
                    .child(ghost_button(
                        "theme-open-dir",
                        None,
                        "打开主题目录",
                        cx.listener(move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&open_dir);
                            if let Err(error) = open::that(&open_dir) {
                                this.status_message = format!("打开主题目录失败：{error}");
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(section_title("等宽字体大小"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(mini_button(
                        "font-minus",
                        "−",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_font_size(this.settings.monospace_font_size - 1.0);
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(format!("{:.0}px", self.settings.monospace_font_size)),
                    )
                    .child(mini_button(
                        "font-plus",
                        "+",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_font_size(this.settings.monospace_font_size + 1.0);
                            cx.notify();
                        }),
                    )),
            )
    }

    fn set_font_size(&mut self, size: f32) {
        self.settings.monospace_font_size =
            size.clamp(config::MIN_FONT_SIZE, config::MAX_FONT_SIZE);
        self.persist();
    }

    fn settings_network(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("网络代理"))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("市场刷新与自动更新使用该代理；留空时使用系统/环境代理或直连。"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.input_box(self.proxy_input.clone(), px(360.), cx)),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("当前：{}", self.settings.network_proxy_url)),
            )
    }

    fn settings_data(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let merge = self.settings.terminal_merge_window_ms;
        let terminal_max = self.settings.terminal_max_entries;
        let log_max = self.settings.log_max_entries;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("终端与日志数据"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(150.))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .child("终端空闲结束阈值"),
                    )
                    .child(mini_button(
                        "merge-minus",
                        "-5ms",
                        false,
                        cx.listener(|this, _, _, cx| {
                            let value = this.settings.terminal_merge_window_ms.saturating_sub(5);
                            this.set_merge_window(value);
                            cx.notify();
                        }),
                    ))
                    .child(value_label(format!("{merge} ms")))
                    .child(mini_button(
                        "merge-plus",
                        "+5ms",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_merge_window(this.settings.terminal_merge_window_ms + 5);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(150.))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .child("终端保留条数"),
                    )
                    .child(mini_button(
                        "term-limit-minus",
                        "-500",
                        false,
                        cx.listener(|this, _, _, cx| {
                            let value = this.settings.terminal_max_entries.saturating_sub(500);
                            this.set_terminal_limit(value);
                            cx.notify();
                        }),
                    ))
                    .child(value_label(format!("{terminal_max}")))
                    .child(mini_button(
                        "term-limit-plus",
                        "+500",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_terminal_limit(this.settings.terminal_max_entries + 500);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(150.))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .child("日志保留条数"),
                    )
                    .child(mini_button(
                        "log-limit-minus",
                        "-500",
                        false,
                        cx.listener(|this, _, _, cx| {
                            let value = this.settings.log_max_entries.saturating_sub(500);
                            this.set_log_limit(value);
                            cx.notify();
                        }),
                    ))
                    .child(value_label(format!("{log_max}")))
                    .child(mini_button(
                        "log-limit-plus",
                        "+500",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_log_limit(this.settings.log_max_entries + 500);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child("超出保留条数后丢弃最旧条目；这些设置即时生效并保存。"),
            )
    }

    fn set_merge_window(&mut self, value: u64) {
        self.settings.terminal_merge_window_ms =
            value.clamp(config::MIN_MERGE_WINDOW_MS, config::MAX_MERGE_WINDOW_MS);
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMergeWindow {
            ms: self.settings.terminal_merge_window_ms,
        });
        self.persist();
    }

    fn set_terminal_limit(&mut self, value: usize) {
        self.settings.terminal_max_entries = value.clamp(config::MIN_ENTRIES, config::MAX_ENTRIES);
        self.terminal.set_limits(self.settings.terminal_max_entries);
        self.terminal.dirty_visible = true;
        self.terminal.rebuild_visible();
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMaxEntries {
            max: self.settings.terminal_max_entries,
        });
        self.persist();
    }

    fn set_log_limit(&mut self, value: usize) {
        self.settings.log_max_entries = value.clamp(config::MIN_ENTRIES, config::MAX_ENTRIES);
        self.logs.set_limits(self.settings.log_max_entries);
        self.logs.dirty_visible = true;
        self.logs.rebuild_visible();
        self.persist();
    }

    fn settings_plugins(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = self.workbench.plugin_settings();
        let ports: Vec<String> = self
            .view
            .ports
            .iter()
            .map(|port| port.label.clone())
            .collect();
        let mut cards = Vec::new();
        for (plugin_id, plugin_name, settings) in groups {
            if settings.is_empty() {
                continue;
            }
            let mut fields = Vec::new();
            for setting in settings {
                let key = format!("{plugin_id}\0{}", setting.id);
                let current = self.workbench.plugin_setting_value(
                    &plugin_id,
                    &setting.id,
                    setting.default.clone(),
                );
                let mut children: Vec<AnyElement> = Vec::new();
                children.push(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(160.))
                                .text_size(px(11.5))
                                .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                                .child(setting.title.clone()),
                        )
                        .into_any_element(),
                );
                match setting.kind.as_str() {
                    "boolean" | "bool" | "checkbox" => {
                        let checked = current.as_bool().unwrap_or(false);
                        let pid = plugin_id.clone();
                        let sid = setting.id.clone();
                        children.push(
                            checkbox(
                                format!("plugin-setting-bool:{plugin_id}:{}", setting.id),
                                if checked { "已启用" } else { "未启用" },
                                checked,
                                cx.listener(move |this, _, _, cx| {
                                    this.set_plugin_setting_value(
                                        &pid,
                                        &sid,
                                        serde_json::Value::Bool(!checked),
                                    );
                                    cx.notify();
                                }),
                            )
                            .into_any_element(),
                        );
                    }
                    "select" | "choice" | "enum" | "dropdown" | "serial" | "serial_port"
                    | "comport" => {
                        let options: Vec<(String, serde_json::Value)> = if matches!(
                            setting.kind.as_str(),
                            "serial" | "serial_port" | "comport"
                        ) {
                            ports
                                .iter()
                                .map(|port| (port.clone(), serde_json::Value::String(port.clone())))
                                .collect()
                        } else {
                            setting
                                .options
                                .iter()
                                .map(|option| {
                                    let value = option
                                        .get("value")
                                        .cloned()
                                        .unwrap_or_else(|| option.clone());
                                    let label = option
                                        .get("label")
                                        .or_else(|| option.get("title"))
                                        .and_then(|value| value.as_str())
                                        .map(str::to_owned)
                                        .or_else(|| option.as_str().map(str::to_owned))
                                        .unwrap_or_else(|| value.to_string());
                                    (label, value)
                                })
                                .collect()
                        };
                        let mut chips = Vec::new();
                        for (index, (label, value)) in options.into_iter().enumerate() {
                            let active = value == current;
                            let pid = plugin_id.clone();
                            let sid = setting.id.clone();
                            let next = value.clone();
                            chips.push(
                                mini_button(
                                    format!("plugin-opt:{plugin_id}:{}:{index}", setting.id),
                                    label,
                                    active,
                                    cx.listener(move |this, _, _, cx| {
                                        this.set_plugin_setting_value(&pid, &sid, next.clone());
                                        cx.notify();
                                    }),
                                )
                                .into_any_element(),
                            );
                        }
                        children.push(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .children(chips)
                                .into_any_element(),
                        );
                    }
                    "number" | "slider" | "range" => {
                        let number = current.as_f64().unwrap_or_default();
                        let min = setting.min.unwrap_or(f64::NEG_INFINITY);
                        let max = setting.max.unwrap_or(f64::INFINITY).max(min);
                        let step = setting.step.filter(|step| *step > 0.0).unwrap_or(1.0);
                        let pid_dec = plugin_id.clone();
                        let sid_dec = setting.id.clone();
                        let pid_inc = plugin_id.clone();
                        let sid_inc = setting.id.clone();
                        children.push(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(mini_button(
                                    format!("plugin-num-dec:{plugin_id}:{}", setting.id),
                                    "−",
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.set_plugin_setting_value(
                                            &pid_dec,
                                            &sid_dec,
                                            serde_json::json!((number - step).clamp(min, max)),
                                        );
                                        cx.notify();
                                    }),
                                ))
                                .child(value_label(format!("{number}")))
                                .child(mini_button(
                                    format!("plugin-num-inc:{plugin_id}:{}", setting.id),
                                    "+",
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.set_plugin_setting_value(
                                            &pid_inc,
                                            &sid_inc,
                                            serde_json::json!((number + step).clamp(min, max)),
                                        );
                                        cx.notify();
                                    }),
                                ))
                                .into_any_element(),
                        );
                    }
                    _ => {
                        let text = current.as_str().unwrap_or_default().to_owned();
                        let entity = if let Some(entity) = self.plugin_setting_inputs.get(&key) {
                            entity.clone()
                        } else {
                            let title = setting.title.clone();
                            let initial = text.clone();
                            let entity =
                                cx.new(|cx| TextInput::new(title, initial, cx).font_size(px(11.5)));
                            self.plugin_setting_inputs
                                .insert(key.clone(), entity.clone());
                            entity
                        };
                        children.push(self.input_box(entity, px(260.), cx).into_any_element());
                    }
                }
                if let Some(description) = setting.description.as_deref() {
                    children.push(
                        div()
                            .pl(px(168.))
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(description.to_owned())
                            .into_any_element(),
                    );
                }
                fields.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().flex().items_center().gap(px(8.)).children(children))
                        .into_any_element(),
                );
            }
            cards.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(9.))
                    .bg(tool_ui::theme::a(0xFFFFFF04))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(format!("{plugin_name} 设置")),
                    )
                    .children(fields)
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("插件设置"))
            .when(cards.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(tool_ui::theme::c(TEXT_MUTED))
                        .child("暂无插件设置"),
                )
            })
            .children(cards)
    }

    fn set_plugin_setting_value(
        &mut self,
        plugin_id: &str,
        setting_id: &str,
        value: serde_json::Value,
    ) {
        if let Err(error) = self
            .workbench
            .set_plugin_setting(plugin_id, setting_id, value)
        {
            self.status_message = format!("保存插件设置失败：{error}");
        } else {
            self.status_message = "插件设置已保存".to_owned();
        }
    }

    fn settings_about(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let repository = env!("CARGO_PKG_REPOSITORY");
        let update = &self.update;
        let latest = update.latest_version.clone();
        let downloaded = update.downloaded;
        let available = update.update_available;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("关于"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(format!(
                                "硬件调试工作台 v{} · GPUI",
                                env!("CARGO_PKG_VERSION")
                            )),
                    )
                    .child(mini_button(
                        "about-repo",
                        "打开仓库",
                        false,
                        cx.listener(move |this, _, _, cx| {
                            if let Err(error) = open::that(repository) {
                                this.status_message = format!("打开仓库失败：{error}");
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(section_title("自动更新"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(9.))
                    .bg(tool_ui::theme::a(0xFFFFFF04))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .child(if update.checking {
                                "正在检查更新…".to_owned()
                            } else if let Some(error) = &update.error {
                                format!("更新错误：{error}")
                            } else if update.downloading {
                                format!("正在下载更新… {:.0}%", update.download_progress * 100.0)
                            } else if downloaded {
                                format!(
                                    "更新包 v{} 已下载，可重启安装",
                                    latest.clone().unwrap_or_default()
                                )
                            } else if available {
                                format!("发现新版本 v{}", latest.clone().unwrap_or_default())
                            } else if let Some(version) = &latest {
                                format!("当前已是最新版本 v{version}")
                            } else {
                                "尚未检查更新".to_owned()
                            }),
                    )
                    .children(update.changelog.iter().take(8).map(|line| {
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(format!("· {line}"))
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(ghost_button(
                                "update-check",
                                None,
                                "检查更新",
                                cx.listener(|this, _, _, cx| {
                                    this.force_check_update();
                                    cx.notify();
                                }),
                            ))
                            .when(available && !downloaded, |el| {
                                el.child(primary_button(
                                    "update-download",
                                    icons::REFRESH,
                                    "下载更新",
                                    cx.listener(|this, _, _, cx| {
                                        this.start_update_download();
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(downloaded, |el| {
                                el.child(primary_button(
                                    "update-restart",
                                    icons::REFRESH,
                                    "更新并重启",
                                    cx.listener(|this, _, _, cx| {
                                        this.update.want_restart = true;
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(section_title("恢复默认"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(ghost_button(
                        "restore-defaults",
                        None,
                        "恢复默认设置",
                        cx.listener(|this, _, window, cx| {
                            this.restore_defaults(window, cx);
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child("重置串口参数、发送设置、数据上限、字体与主题"),
                    ),
            )
    }

    fn restore_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = AppSettings {
            enabled_plugins: self.settings.enabled_plugins.clone(),
            network_ports: self.settings.network_ports.clone(),
            ..AppSettings::default()
        };
        self.settings = defaults.clone();
        self.serial.baud_rate = defaults.baud_rate.clone();
        self.serial.data_bits = defaults.data_bits.clone();
        self.serial.stop_bits = defaults.stop_bits.clone();
        self.serial.parity = defaults.parity.clone();
        self.serial.auto_reconnect = defaults.auto_reconnect;
        self.sender.hex_mode = defaults.sender_hex;
        self.sender.line_ending = defaults.line_ending;
        self.sender.periodic_enabled = false;
        self.sender.periodic_next = None;
        self.terminal.set_limits(defaults.terminal_max_entries);
        self.logs.set_limits(defaults.log_max_entries);
        self.terminal.dirty_visible = true;
        self.logs.dirty_visible = true;
        self.terminal.rebuild_visible();
        self.logs.rebuild_visible();
        self.baud_input.update(cx, |input, cx| {
            input.set_value(defaults.baud_rate.clone(), window, cx);
        });
        self.proxy_input.update(cx, |input, cx| {
            input.set_value(String::new(), window, cx);
        });
        self.periodic_input.update(cx, |input, cx| {
            input.set_value(defaults.periodic_interval_ms.clone(), window, cx);
        });
        tool_ui::theme::reset_theme();
        self.apply_serial_settings();
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMaxEntries {
            max: defaults.terminal_max_entries,
        });
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMergeWindow {
            ms: defaults.terminal_merge_window_ms,
        });
        self.persist();
        self.status_message = "已恢复默认设置".to_owned();
    }

    fn plugins_overlay_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let installed_tab = self.plugins_tab == 0;
        let plugins = self.workbench.query_plugins();
        let plugin_ids: Vec<String> = self.workbench.plugin_ids();
        let root_dir = config::user_plugins_dir();
        let root_text = root_dir.display().to_string();
        let open_root = root_dir.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(16.))
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .child(chip(
                        "plugins-tab-installed",
                        "已安装",
                        installed_tab,
                        cx.listener(|this, _, _, cx| {
                            this.plugins_tab = 0;
                            cx.notify();
                        }),
                    ))
                    .child(chip(
                        "plugins-tab-market",
                        "插件市场",
                        !installed_tab,
                        cx.listener(|this, _, _, cx| {
                            this.plugins_tab = 1;
                            cx.notify();
                        }),
                    ))
                    .child(div().flex_1())
                    .when(installed_tab, |el| {
                        el.child(ghost_button(
                            "plugins-reload",
                            None,
                            "重新扫描",
                            cx.listener(|this, _, _, cx| {
                                if let Err(error) =
                                    this.workbench.dispatch(AppCommand::ReloadPlugins)
                                {
                                    this.status_message = error.to_string();
                                }
                                this.status_message = "正在重新扫描插件…".to_owned();
                                cx.notify();
                            }),
                        ))
                    })
                    .when(!installed_tab, |el| {
                        el.child(ghost_button(
                            "market-refresh",
                            None,
                            if self.market.refreshing {
                                "刷新中…"
                            } else {
                                "刷新市场"
                            },
                            cx.listener(|this, _, _, cx| {
                                this.start_marketplace_refresh();
                                cx.notify();
                            }),
                        ))
                    })
                    .child(ghost_button(
                        "plugins-open-dir",
                        None,
                        "打开目录",
                        cx.listener(move |this, _, _, cx| {
                            let _ = std::fs::create_dir_all(&open_root);
                            if let Err(error) = open::that(&open_root) {
                                this.status_message = format!("打开插件目录失败：{error}");
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .id("plugins-overlay-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .when(installed_tab, |el| {
                        let mut cards: Vec<AnyElement> = Vec::new();
                        cards.push(
                            div()
                                .text_size(px(10.5))
                                .text_color(tool_ui::theme::c(TEXT_FAINT))
                                .child(format!("插件目录：{root_text}"))
                                .into_any_element(),
                        );
                        for diagnostic in &plugins.diagnostics {
                            cards.push(
                                div()
                                    .p(px(10.))
                                    .rounded(px(8.))
                                    .bg(tool_ui::theme::a(0xF6C45314))
                                    .border_1()
                                    .border_color(tool_ui::theme::c(AMBER))
                                    .text_size(px(11.))
                                    .text_color(tool_ui::theme::c(AMBER))
                                    .child(format!(
                                        "{} [{}] {}",
                                        diagnostic.code, diagnostic.path, diagnostic.message
                                    ))
                                    .into_any_element(),
                            );
                        }
                        if plugins.summaries.is_empty() {
                            cards.push(
                                div()
                                    .p(px(14.))
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_dashed()
                                    .border_color(tool_ui::theme::c(BORDER_STRONG))
                                    .text_size(px(11.5))
                                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                                    .child("未发现插件。点击「打开目录」放入插件后重新扫描。")
                                    .into_any_element(),
                            );
                        }
                        for summary in &plugins.summaries {
                            cards.push(self.plugin_card(summary, cx));
                        }
                        el.children(cards)
                    })
                    .when(!installed_tab, |el| {
                        let mut cards: Vec<AnyElement> = Vec::new();
                        if self.market.refreshing {
                            cards.push(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                                    .child("正在刷新插件市场索引…")
                                    .into_any_element(),
                            );
                        }
                        if let Some(error) = &self.market.error {
                            cards.push(
                                div()
                                    .p(px(10.))
                                    .rounded(px(8.))
                                    .bg(tool_ui::theme::a(0xF8717114))
                                    .text_size(px(11.))
                                    .text_color(tool_ui::theme::c(RED))
                                    .child(error.clone())
                                    .into_any_element(),
                            );
                        }
                        if let Some(view) = &self.market.view {
                            cards.push(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                                    .child(format!(
                                        "索引更新：{} · {} 个插件",
                                        view.updated,
                                        view.plugins.len()
                                    ))
                                    .into_any_element(),
                            );
                            for plugin in &view.plugins {
                                let installed = plugin_ids.contains(&plugin.id);
                                let installing = self.market.installing_ids.contains(&plugin.id);
                                let progress =
                                    self.market.progress.get(&plugin.id).copied().unwrap_or(0.0);
                                cards.push(
                                    self.market_card(plugin, installed, installing, progress, cx),
                                );
                            }
                        } else if !self.market.refreshing && self.market.error.is_none() {
                            cards.push(
                                div()
                                    .p(px(14.))
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_dashed()
                                    .border_color(tool_ui::theme::c(BORDER_STRONG))
                                    .text_size(px(11.5))
                                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                                    .child("尚未加载市场索引，点击右上角「刷新市场」。")
                                    .into_any_element(),
                            );
                        }
                        el.children(cards)
                    }),
            )
    }

    fn plugin_card(&self, summary: &PluginSummaryView, cx: &mut Context<Self>) -> AnyElement {
        let active = matches!(
            summary.state,
            PluginStateView::Enabled | PluginStateView::Running | PluginStateView::Finished
        );
        let state_label = match summary.state {
            PluginStateView::Discovered => "已发现",
            PluginStateView::Enabled => "已启用",
            PluginStateView::Running => "运行中",
            PluginStateView::Finished => "已结束",
            PluginStateView::Failed => "失败",
            PluginStateView::Disabled => "已禁用",
        };
        let plugin_id_toggle = summary.id.clone();
        let plugin_id_reload = summary.id.clone();
        let plugin_id_uninstall = summary.id.clone();
        let plugin_id_confirm = summary.id.clone();
        let path = PathBuf::from(&summary.path);
        let open_dir = if path.is_dir() {
            path
        } else {
            path.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        let confirm_uninstall =
            self.plugin_confirm_uninstall.as_deref() == Some(summary.id.as_str());
        let mut actions = vec![
            mini_button(
                format!("plugin-toggle:{}", summary.id),
                if active { "禁用" } else { "启用" },
                false,
                cx.listener(move |this, _, _, cx| {
                    this.set_plugin_enabled(&plugin_id_toggle, !active);
                    cx.notify();
                }),
            )
            .into_any_element(),
            mini_button(
                format!("plugin-reload:{}", summary.id),
                "重载",
                false,
                cx.listener(move |this, _, _, cx| {
                    if let Err(error) = this.workbench.dispatch(AppCommand::ReloadPlugins) {
                        this.status_message = error.to_string();
                    } else {
                        this.status_message = "正在重新加载插件…".to_owned();
                    }
                    let _ = &plugin_id_reload;
                    cx.notify();
                }),
            )
            .into_any_element(),
            mini_button(
                format!("plugin-uninstall:{}", summary.id),
                if confirm_uninstall {
                    "确认卸载"
                } else {
                    "卸载"
                },
                confirm_uninstall,
                cx.listener(move |this, _, _, cx| {
                    if this.plugin_confirm_uninstall.as_deref()
                        == Some(plugin_id_uninstall.as_str())
                    {
                        this.uninstall_plugin(&plugin_id_uninstall);
                        this.plugin_confirm_uninstall = None;
                    } else {
                        this.plugin_confirm_uninstall = Some(plugin_id_confirm.clone());
                        this.status_message = format!("再次点击确认卸载 {}", plugin_id_confirm);
                    }
                    cx.notify();
                }),
            )
            .into_any_element(),
            mini_button(
                format!("plugin-open-dir:{}", summary.id),
                "打开目录",
                false,
                cx.listener(move |this, _, _, cx| {
                    if let Err(error) = open::that(&open_dir) {
                        this.status_message = format!("打开插件目录失败：{error}");
                    }
                    cx.notify();
                }),
            )
            .into_any_element(),
        ];
        for command in &summary.contributes.commands {
            let plugin_id = summary.id.clone();
            let command_id = command.id.clone();
            actions.push(
                mini_button(
                    format!("plugin-command:{}:{}", summary.id, command.id),
                    command.title.clone(),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        if let Err(error) =
                            this.workbench.dispatch(AppCommand::ExecutePluginCommand {
                                plugin_id: plugin_id.clone(),
                                command_id: command_id.clone(),
                                context: serde_json::json!({ "origin": "plugins_panel" }),
                            })
                        {
                            this.status_message = error.to_string();
                        }
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.5))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(summary.name.clone()),
                    )
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(format!("v{} · {}", summary.version, summary.id)),
                    )
                    .child(badge(
                        state_label,
                        match summary.state {
                            PluginStateView::Failed => RED,
                            PluginStateView::Enabled | PluginStateView::Running => GREEN,
                            _ => TEXT_MUTED,
                        },
                        0xFFFFFF0A,
                    ))
                    .child(div().flex_1())
                    .children(actions),
            )
            .when_some(summary.description.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                        .child(text),
                )
            })
            .when_some(summary.last_error.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(RED))
                        .child(text),
                )
            })
            .child(
                div()
                    .text_size(px(10.))
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(summary.path.clone()),
            )
            .into_any_element()
    }

    fn market_card(
        &self,
        plugin: &MarketplacePluginView,
        installed: bool,
        installing: bool,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plugin_id = plugin.id.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.5))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(plugin.name.clone()),
                    )
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(format!("v{} · {}", plugin.version, plugin.id)),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(format!("{} KB", plugin.size / 1024)),
                    )
                    .child(div().flex_1())
                    .when(installed, |el| el.child(badge("已安装", GREEN, 0x3DDC971A)))
                    .when(installing, |el| {
                        el.child(
                            div()
                                .text_size(px(10.5))
                                .text_color(tool_ui::theme::c(AMBER))
                                .child(format!("安装中 {:.0}%", progress * 100.0)),
                        )
                    })
                    .when(!installed && !installing, |el| {
                        el.child(mini_button(
                            format!("market-install:{}", plugin.id),
                            "安装",
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.start_marketplace_install(&plugin_id);
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .when_some(plugin.description.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                        .child(text),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .when_some(plugin.author.clone(), |el, author| {
                        el.child(format!("作者：{author}"))
                    })
                    .when_some(plugin.category.clone(), |el, category| {
                        el.child(format!("分类：{category}"))
                    }),
            )
            .into_any_element()
    }

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = !self.view.open_ports.is_empty();
        let connecting = self.view.connecting
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
        let port_label = self
            .connected_port()
            .or_else(|| self.selected_port.clone())
            .unwrap_or_else(|| "未选择端口".to_owned());
        let settings = self.serial_settings();
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(56.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .id("top-connection")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER))
                    .hover(|style| style.border_color(tool_ui::theme::c(BORDER_STRONG)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.dock.focus_panel(PanelKind::Devices) {
                            this.persist();
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(7.))
                            .rounded_full()
                            .bg(tool_ui::theme::c(if connected {
                                GREEN
                            } else if connecting {
                                AMBER
                            } else {
                                TEXT_FAINT
                            })),
                    )
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(port_label),
                    )
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(11.))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(format!(
                                "{} {}{}{}",
                                settings.baud_rate,
                                settings.data_bits,
                                parity_label(settings.parity),
                                settings.stop_bits
                            )),
                    )
                    .child(icon(
                        icons::CHEVRON_DOWN,
                        11.0,
                        tool_ui::theme::c(TEXT_MUTED),
                    )),
            )
            .child(ghost_button(
                "top-connect",
                None,
                if connected {
                    "断开"
                } else if connecting {
                    "连接中…"
                } else {
                    "连接"
                },
                cx.listener(|this, _, _, cx| {
                    if this.connected_port().is_some() {
                        this.disconnect_current();
                    } else if let Some(port) = this.selected_or_first_port() {
                        this.connect_port(port);
                    } else {
                        this.status_message = "未发现可用串口".to_owned();
                    }
                    cx.notify();
                }),
            ))
            .child(icon_button(
                "top-refresh",
                icons::REFRESH,
                false,
                cx.listener(|this, _, _, cx| {
                    let _ = this.workbench.dispatch(AppCommand::RefreshPorts);
                    this.status_message = "正在刷新端口…".to_owned();
                    cx.notify();
                }),
            ))
            .child(self.contributions_row("top_bar.left", cx))
            .child(div().flex_1())
            .child(ghost_button(
                "top-reset-layout",
                None,
                "重置布局",
                cx.listener(|this, _, _, cx| {
                    this.dock.reset();
                    this.dragging_tab = None;
                    this.resize = None;
                    this.persist();
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "top-plugins",
                None,
                "插件",
                cx.listener(|this, _, _, cx| {
                    this.overlay = if this.overlay == Some(OverlayPage::Plugins) {
                        None
                    } else {
                        Some(OverlayPage::Plugins)
                    };
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "top-settings",
                None,
                "设置",
                cx.listener(|this, _, _, cx| {
                    this.overlay = if this.overlay == Some(OverlayPage::Settings) {
                        None
                    } else {
                        Some(OverlayPage::Settings)
                    };
                    cx.notify();
                }),
            ))
            .child(self.contributions_row("top_bar.right", cx))
    }

    fn dock_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(self.render_dock_node(&self.dock.root, cx))
            .into_any_element()
    }

    fn render_dock_node(&self, node: &DockNode, cx: &mut Context<Self>) -> AnyElement {
        match node {
            DockNode::Tabs(pane) => self.render_pane(pane, cx).into_any_element(),
            DockNode::Split(split) => {
                let id = split.id;
                let axis = split.axis;
                let ratio = split
                    .ratio
                    .clamp(dock::MIN_SPLIT_RATIO, dock::MAX_SPLIT_RATIO);
                let first = self.render_dock_node(&split.first, cx);
                let second = self.render_dock_node(&split.second, cx);
                let divider = self.split_divider(id, axis, cx);
                let bounds_map = self.split_bounds.clone();
                let observer = canvas(
                    move |bounds, _, _| {
                        bounds_map.borrow_mut().insert(id, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0();
                match axis {
                    dock::Axis::Horizontal => div()
                        .relative()
                        .flex()
                        .flex_row()
                        .size_full()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .child(observer)
                        .child(
                            div()
                                .flex_basis(relative(ratio))
                                .min_w(px(0.))
                                .h_full()
                                .flex_shrink_0()
                                .child(first),
                        )
                        .child(divider)
                        .child(div().flex_1().min_w(px(0.)).h_full().child(second))
                        .into_any_element(),
                    dock::Axis::Vertical => div()
                        .relative()
                        .flex()
                        .flex_col()
                        .size_full()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .child(observer)
                        .child(
                            div()
                                .flex_basis(relative(ratio))
                                .min_h(px(0.))
                                .w_full()
                                .flex_shrink_0()
                                .child(first),
                        )
                        .child(divider)
                        .child(div().flex_1().min_h(px(0.)).w_full().child(second))
                        .into_any_element(),
                }
            }
        }
    }

    fn render_pane(&self, pane: &TabPane, cx: &mut Context<Self>) -> Div {
        let pane_id = pane.id;
        let active = pane.active_panel().unwrap_or(PanelKind::Terminal);
        let dragging = self.dragging_tab.is_some();
        card()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(8.))
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                        this.handle_tab_drop(*drag, pane_id, DropZone::Center, cx);
                    }))
                    .child(
                        div().flex().items_center().gap(px(2.)).children(
                            pane.tabs
                                .iter()
                                .map(|panel| self.pane_tab(pane_id, *panel, *panel == active, cx)),
                        ),
                    )
                    .child(
                        div()
                            .pr(px(4.))
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(self.panel_meta(active)),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .child(self.render_panel(active, cx))
                    .when(dragging, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(
                                    self.drop_zone(pane_id, DropZone::Left, "左", cx)
                                        .left(px(0.))
                                        .top(px(0.))
                                        .bottom(px(0.))
                                        .w(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Right, "右", cx)
                                        .right(px(0.))
                                        .top(px(0.))
                                        .bottom(px(0.))
                                        .w(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Top, "上", cx)
                                        .left(px(44.))
                                        .right(px(44.))
                                        .top(px(0.))
                                        .h(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Bottom, "下", cx)
                                        .left(px(44.))
                                        .right(px(44.))
                                        .bottom(px(0.))
                                        .h(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Center, "合并", cx)
                                        .left(px(44.))
                                        .right(px(44.))
                                        .top(px(44.))
                                        .bottom(px(44.)),
                                ),
                        )
                    }),
            )
    }

    fn render_panel(&self, panel: PanelKind, cx: &mut Context<Self>) -> AnyElement {
        match panel {
            PanelKind::Terminal => self.terminal_view(cx).into_any_element(),
            PanelKind::Logs => self.logs_view(cx).into_any_element(),
            PanelKind::Devices => self.devices_view(cx).into_any_element(),
            PanelKind::Plugin(id) => {
                let ports: Vec<String> = self
                    .view
                    .ports
                    .iter()
                    .map(|port| port.label.clone())
                    .collect();
                self.dynamic.render_panel(id, &ports, cx)
            }
        }
    }

    fn panel_title(&self, panel: PanelKind) -> String {
        match panel {
            PanelKind::Plugin(id) => self.dynamic.title(id).unwrap_or("插件面板").to_owned(),
            other => other.title().to_owned(),
        }
    }

    fn panel_meta(&self, panel: PanelKind) -> String {
        match panel {
            PanelKind::Plugin(id) => self
                .dynamic
                .panel(id)
                .and_then(|entry| entry.owner.as_deref())
                .map(|owner| format!("插件 {owner}"))
                .unwrap_or_else(|| "插件面板".to_owned()),
            other => other.meta().to_owned(),
        }
    }

    fn pane_tab(
        &self,
        pane_id: u64,
        panel: PanelKind,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let drag = TabDrag { pane_id, panel };
        let weak = cx.weak_entity();
        let tab_key = match panel {
            PanelKind::Terminal => 0_u64,
            PanelKind::Logs => 1,
            PanelKind::Devices => 2,
            PanelKind::Plugin(id) => id,
        };
        let tab_title = self.panel_title(panel);
        let ghost_title = tab_title.clone();
        div()
            .id(SharedString::from(format!("dock-tab-{pane_id}-{tab_key}")))
            .relative()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(32.))
            .px(px(9.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font(tool_ui::theme::ui_font(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            }))
            .when(active, |el| {
                el.bg(tool_ui::theme::a(0x7C8CFF1A))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            })
            .when(!active, |el| el.text_color(tool_ui::theme::c(TEXT_MUTED)))
            .hover(|style| {
                style
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.dock.activate(pane_id, panel) {
                    this.persist();
                }
                this.dragging_tab = None;
                cx.notify();
            }))
            .on_drag(drag, move |info: &TabDrag, position, _, cx| {
                weak.update(cx, |this, cx| {
                    this.dragging_tab = Some(*info);
                    cx.notify();
                })
                .ok();
                cx.new(|_| TabDragGhost {
                    label: ghost_title.clone(),
                    position,
                })
            })
            .when(active, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(0.))
                        .left(px(8.))
                        .right(px(8.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(tool_ui::theme::c(ACCENT)),
                )
            })
            .child(tab_title)
    }

    fn drop_zone(
        &self,
        pane_id: u64,
        zone: DropZone,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = pane_id * 10 + zone as u64;
        div()
            .id(("dock-drop-zone", key))
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .border_1()
            .border_color(tool_ui::theme::a(0x7C8CFF33))
            .bg(tool_ui::theme::a(0x7C8CFF0D))
            .text_size(px(10.5))
            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
            .text_color(tool_ui::theme::a(0x7C8CFFB3))
            .hover(|style| {
                style
                    .bg(tool_ui::theme::a(0x7C8CFF33))
                    .border_color(tool_ui::theme::c(ACCENT))
            })
            .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                this.handle_tab_drop(*drag, pane_id, zone, cx);
            }))
            .child(label)
    }

    fn handle_tab_drop(
        &mut self,
        drag: TabDrag,
        target_pane: u64,
        zone: DropZone,
        cx: &mut Context<Self>,
    ) {
        if self.dock.drop_tab(drag, target_pane, zone) {
            self.persist();
        }
        self.dragging_tab = None;
        cx.notify();
    }

    fn split_divider(&self, id: u64, axis: dock::Axis, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = matches!(
            self.resize,
            Some(ResizeTarget::Split { id: active_id, .. }) if active_id == id
        );
        let base = div()
            .id(("dock-split-divider", id))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .hover(|style| style.bg(tool_ui::theme::a(0x7C8CFF1A)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.resize = Some(ResizeTarget::Split { id, axis });
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let base = match axis {
            dock::Axis::Horizontal => base.w(px(8.)).h_full().cursor_col_resize(),
            dock::Axis::Vertical => base.h(px(8.)).w_full().cursor_row_resize(),
        };
        base.child(
            div()
                .when(axis == dock::Axis::Horizontal, |el| el.w(px(2.)).h_full())
                .when(axis == dock::Axis::Vertical, |el| el.h(px(2.)).w_full())
                .bg(if active {
                    tool_ui::theme::c(ACCENT)
                } else {
                    tool_ui::theme::c(BORDER_SUBTLE)
                }),
        )
    }

    fn terminal_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.terminal.visible.len();
        let filter = self.terminal.filter;
        let show_hex = self.terminal.show_hex;
        let auto_follow = self.terminal.auto_follow;
        let total = self.terminal.rows.len();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .p(px(2.))
                            .rounded(px(7.))
                            .bg(tool_ui::theme::a(0xFFFFFF06))
                            .border_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .children(
                                [TermFilter::All, TermFilter::Rx, TermFilter::Tx]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, option)| {
                                        let id = match index {
                                            0 => "term-all",
                                            1 => "term-rx",
                                            _ => "term-tx",
                                        };
                                        chip(
                                            id,
                                            option.label(),
                                            filter == option,
                                            cx.listener(move |this, _, _, cx| {
                                                this.terminal.filter = option;
                                                this.terminal.dirty_visible = true;
                                                this.terminal.rebuild_visible();
                                                cx.notify();
                                            }),
                                        )
                                    }),
                            ),
                    )
                    .child(chip(
                        "term-hex",
                        "HEX",
                        show_hex,
                        cx.listener(|this, _, _, cx| {
                            this.terminal.show_hex = !this.terminal.show_hex;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(px(196.))
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                            .border_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    let handle = this.term_search.focus_handle(cx);
                                    window.focus(&handle, cx);
                                    cx.notify();
                                }),
                            )
                            .child(self.term_search.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(format!("{} 行 / 上限 {}", total, self.terminal.max_rows)),
                    )
                    .child(div().flex_1())
                    .child(chip(
                        "term-follow",
                        "跟随尾部",
                        auto_follow,
                        cx.listener(|this, _, _, cx| {
                            this.terminal.auto_follow = !this.terminal.auto_follow;
                            if this.terminal.auto_follow {
                                this.terminal.scroll.scroll_to_bottom();
                            }
                            cx.notify();
                        }),
                    ))
                    .child(chip(
                        "term-export",
                        "导出",
                        self.term_export_menu,
                        cx.listener(|this, _, _, cx| {
                            this.term_export_menu = !this.term_export_menu;
                            cx.notify();
                        }),
                    ))
                    .when(self.term_export_menu, |el| {
                        el.child(div().flex().items_center().gap(px(4.)).children(
                            ExportFormat::ALL.into_iter().map(|format| {
                                let id = match format {
                                    ExportFormat::Txt => "term-export-txt",
                                    ExportFormat::Csv => "term-export-csv",
                                    ExportFormat::Json => "term-export-json",
                                };
                                chip(
                                    id,
                                    format.label(),
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.export_terminal(format);
                                        this.term_export_menu = false;
                                        cx.notify();
                                    }),
                                )
                            }),
                        ))
                    })
                    .child(link_button(
                        "term-clear",
                        "清空",
                        cx.listener(|this, _, _, cx| {
                            this.terminal.clear();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(14.))
                    .py(px(6.))
                    .flex_shrink_0()
                    .bg(tool_ui::theme::a(0xFFFFFF04))
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(div().w(px(86.)).child("时间"))
                    .child(div().w(px(54.)).child("端口"))
                    .child(div().w(px(38.)).child("方向"))
                    .child(div().flex_1().min_w(px(0.)).child("内容")),
            )
            .child(
                div().flex().flex_col().flex_1().min_h(px(0.)).child(
                    uniform_list(
                        "hardware-terminal-list",
                        count,
                        cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                            let mut rows = Vec::with_capacity(range.len().min(96));
                            for index in range {
                                let Some(row_index) = this.terminal.visible.get(index).copied()
                                else {
                                    break;
                                };
                                let Some(row) = this.terminal.rows.get(row_index) else {
                                    break;
                                };
                                let (fg, bg, body_color) = match row.direction {
                                    Direction::Tx => (ACCENT_SOFT, 0x7C8CFF1F, ACCENT_SOFT),
                                    Direction::Rx => (CYAN, 0x5EEAD41A, TEXT_PRIMARY),
                                    Direction::Internal => (TEXT_MUTED, 0xFFFFFF0A, TEXT_SECONDARY),
                                };
                                let dir_label = match row.direction {
                                    Direction::Rx => "RX",
                                    Direction::Tx => "TX",
                                    Direction::Internal => "SYS",
                                };
                                let body = if this.terminal.show_hex {
                                    row.hex.clone()
                                } else {
                                    row.text.clone()
                                };
                                rows.push(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.))
                                        .h(px(this.settings.monospace_font_size + 15.0))
                                        .flex_shrink_0()
                                        .px(px(14.))
                                        .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF08)))
                                        .child(
                                            div()
                                                .w(px(86.))
                                                .flex_shrink_0()
                                                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(10.5))
                                                .text_color(tool_ui::theme::c(TEXT_FAINT))
                                                .child(row.timestamp.clone()),
                                        )
                                        .child(
                                            div()
                                                .w(px(54.))
                                                .flex_shrink_0()
                                                .overflow_hidden()
                                                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(10.))
                                                .text_color(tool_ui::theme::c(TEXT_MUTED))
                                                .child(short_port(&row.port)),
                                        )
                                        .child(
                                            div()
                                                .w(px(38.))
                                                .flex_shrink_0()
                                                .child(badge(dir_label, fg, bg)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .overflow_hidden()
                                                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(this.settings.monospace_font_size))
                                                .text_color(tool_ui::theme::c(body_color))
                                                .child(body),
                                        ),
                                );
                            }
                            rows
                        }),
                    )
                    .track_scroll(&self.terminal.scroll)
                    .h_full(),
                ),
            )
    }

    fn spawn_export(
        &self,
        title: &'static str,
        name_prefix: &'static str,
        format: ExportFormat,
        content: String,
        count: usize,
    ) {
        let tx = self.export_tx.clone();
        std::thread::spawn(move || {
            let Some(path) = export::pick_export_path(title, name_prefix, format) else {
                let _ = tx.send(Ok("已取消导出".to_owned()));
                return;
            };
            let result = match std::fs::write(&path, content) {
                Ok(()) => Ok(format!("已导出 {count} 条到 {}", path.display())),
                Err(error) => Err(format!("导出失败：{error}")),
            };
            let _ = tx.send(result);
        });
    }

    fn export_terminal(&mut self, format: ExportFormat) {
        let rows: Vec<export::TerminalExportRow> = self
            .terminal
            .visible
            .iter()
            .filter_map(|index| self.terminal.rows.get(*index))
            .map(|row| export::TerminalExportRow {
                time: row.timestamp.clone(),
                port: row.port.clone(),
                direction: match row.direction {
                    Direction::Rx => "RX",
                    Direction::Tx => "TX",
                    Direction::Internal => "SYS",
                },
                text: row.text.clone(),
                hex: row.hex.clone(),
            })
            .collect();
        let content = export::export_terminal(&rows, format, self.terminal.show_hex);
        self.spawn_export(
            "导出接收数据为",
            "serial-export",
            format,
            content,
            rows.len(),
        );
        self.status_message = "正在选择导出位置…".to_owned();
    }

    fn export_logs(&mut self, format: ExportFormat) {
        let rows: Vec<export::LogExportRow> = self
            .logs
            .visible
            .iter()
            .filter_map(|index| self.logs.rows.get(*index))
            .map(|row| export::LogExportRow {
                time: row.timestamp.clone(),
                level: level_label(row.level),
                source: row.source.clone(),
                message: row.message.clone(),
            })
            .collect();
        let content = export::export_logs(&rows, format);
        self.spawn_export("导出日志为", "log-export", format, content, rows.len());
        self.status_message = "正在选择导出位置…".to_owned();
    }

    fn logs_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.logs.visible.len();
        let filter = self.logs.filter;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .children(
                        [
                            (LogFilter::All, "log-all", "全部"),
                            (LogFilter::Info, "log-info", "INFO"),
                            (LogFilter::Warn, "log-warn", "WARN"),
                            (LogFilter::Error, "log-error", "ERROR"),
                        ]
                        .into_iter()
                        .map(|(option, id, label)| {
                            chip(
                                id,
                                label,
                                filter == option,
                                cx.listener(move |this, _, _, cx| {
                                    this.logs.filter = option;
                                    this.logs.dirty_visible = true;
                                    this.logs.rebuild_visible();
                                    cx.notify();
                                }),
                            )
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(px(196.))
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                            .border_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    let handle = this.log_search.focus_handle(cx);
                                    window.focus(&handle, cx);
                                    cx.notify();
                                }),
                            )
                            .child(self.log_search.clone()),
                    )
                    .child(div().flex_1())
                    .child(chip(
                        "log-follow",
                        "跟随尾部",
                        self.logs.auto_follow,
                        cx.listener(|this, _, _, cx| {
                            this.logs.auto_follow = !this.logs.auto_follow;
                            if this.logs.auto_follow {
                                this.logs.scroll.scroll_to_bottom();
                            }
                            cx.notify();
                        }),
                    ))
                    .child(chip(
                        "log-export",
                        "导出",
                        self.log_export_menu,
                        cx.listener(|this, _, _, cx| {
                            this.log_export_menu = !this.log_export_menu;
                            cx.notify();
                        }),
                    ))
                    .when(self.log_export_menu, |el| {
                        el.child(div().flex().items_center().gap(px(4.)).children(
                            ExportFormat::ALL.into_iter().map(|format| {
                                let id = match format {
                                    ExportFormat::Txt => "log-export-txt",
                                    ExportFormat::Csv => "log-export-csv",
                                    ExportFormat::Json => "log-export-json",
                                };
                                chip(
                                    id,
                                    format.label(),
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.export_logs(format);
                                        this.log_export_menu = false;
                                        cx.notify();
                                    }),
                                )
                            }),
                        ))
                    })
                    .child(link_button(
                        "log-clear",
                        "清空",
                        cx.listener(|this, _, _, cx| {
                            this.logs.clear();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(14.))
                    .py(px(6.))
                    .flex_shrink_0()
                    .bg(tool_ui::theme::a(0xFFFFFF04))
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(div().w(px(86.)).child("时间"))
                    .child(div().w(px(48.)).child("级别"))
                    .child(div().w(px(108.)).child("来源"))
                    .child(div().flex_1().min_w(px(0.)).child("消息")),
            )
            .child(
                div().flex().flex_col().flex_1().min_h(px(0.)).child(
                    uniform_list(
                        "hardware-log-list",
                        count,
                        cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                            let mut rows = Vec::with_capacity(range.len().min(96));
                            for index in range {
                                let Some(row_index) = this.logs.visible.get(index).copied() else {
                                    break;
                                };
                                let Some(row) = this.logs.rows.get(row_index) else {
                                    break;
                                };
                                let (fg, bg) = level_style(row.level);
                                rows.push(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.))
                                        .h(px(this.settings.monospace_font_size + 15.0))
                                        .flex_shrink_0()
                                        .px(px(14.))
                                        .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF08)))
                                        .child(
                                            div()
                                                .w(px(86.))
                                                .flex_shrink_0()
                                                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(10.5))
                                                .text_color(tool_ui::theme::c(TEXT_FAINT))
                                                .child(row.timestamp.clone()),
                                        )
                                        .child(div().w(px(48.)).flex_shrink_0().child(badge(
                                            level_label(row.level),
                                            fg,
                                            bg,
                                        )))
                                        .child(
                                            div()
                                                .w(px(108.))
                                                .flex_shrink_0()
                                                .overflow_hidden()
                                                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(11.))
                                                .text_color(tool_ui::theme::c(TEXT_MUTED))
                                                .child(row.source.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .overflow_hidden()
                                                .text_size(px(this.settings.monospace_font_size))
                                                .text_color(tool_ui::theme::c(
                                                    if row.level == LogLevel::Error {
                                                        RED
                                                    } else if row.level == LogLevel::Warn {
                                                        AMBER
                                                    } else {
                                                        TEXT_PRIMARY
                                                    },
                                                ))
                                                .child(row.message.clone()),
                                        ),
                                );
                            }
                            rows
                        }),
                    )
                    .track_scroll(&self.logs.scroll)
                    .h_full(),
                ),
            )
    }

    fn devices_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected_port();
        let connecting = self.view.connecting;
        let settings = self.serial_settings();
        let data_bits = self.serial.data_bits.clone();
        let stop_bits = self.serial.stop_bits.clone();
        let parity = self.serial.parity.clone();
        let auto_reconnect = self.serial.auto_reconnect;
        div()
            .id("devices-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(14.))
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(section_title("当前连接"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .p(px(12.))
                            .rounded(px(9.))
                            .bg(linear_gradient(
                                150.,
                                linear_color_stop(tool_ui::theme::a(0x1A1F33), 0.0),
                                linear_color_stop(tool_ui::theme::a(0x10131C), 1.0),
                            ))
                            .border_1()
                            .border_color(tool_ui::theme::a(0x7C8CFF2E))
                            .child(div().size(px(8.)).rounded_full().bg(tool_ui::theme::c(
                                if connected.is_some() {
                                    GREEN
                                } else if connecting {
                                    AMBER
                                } else {
                                    TEXT_FAINT
                                },
                            )))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .flex_1()
                                    .child(
                                        div()
                                            .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                                            .text_size(px(12.5))
                                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                            .child(
                                                connected
                                                    .clone()
                                                    .unwrap_or_else(|| "未连接".to_owned()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                                            .child(format!(
                                                "{} {}{}{} · {}",
                                                settings.baud_rate,
                                                settings.data_bits,
                                                parity_label(settings.parity),
                                                settings.stop_bits,
                                                if self.serial.auto_reconnect {
                                                    "自动重连开启"
                                                } else {
                                                    "自动重连关闭"
                                                }
                                            )),
                                    ),
                            )
                            .child(if let Some(port) = connected.clone() {
                                mini_button(
                                    "dev-disconnect",
                                    "断开",
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        let _ = this.workbench.dispatch(AppCommand::Disconnect {
                                            port: PortId::new(port.clone()),
                                        });
                                        cx.notify();
                                    }),
                                )
                                .into_any_element()
                            } else {
                                div().into_any_element()
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(section_title("串口参数"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                                            .child("波特率"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .w(px(126.))
                                            .h(px(30.))
                                            .px(px(9.))
                                            .rounded(px(6.))
                                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                                            .border_1()
                                            .border_color(tool_ui::theme::c(BORDER))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, window, cx| {
                                                    let handle = this.baud_input.focus_handle(cx);
                                                    window.focus(&handle, cx);
                                                    cx.notify();
                                                }),
                                            )
                                            .child(self.baud_input.clone()),
                                    ),
                            )
                            .child(cycle_field(
                                "数据位",
                                &data_bits,
                                "dev-data-bits",
                                cx,
                                |this| {
                                    this.serial.data_bits = if this.serial.data_bits == "8" {
                                        "7"
                                    } else {
                                        "8"
                                    }
                                    .to_owned();
                                    this.settings.data_bits = this.serial.data_bits.clone();
                                    this.apply_serial_settings();
                                    this.persist();
                                },
                            ))
                            .child(cycle_field(
                                "停止位",
                                &stop_bits,
                                "dev-stop-bits",
                                cx,
                                |this| {
                                    this.serial.stop_bits = if this.serial.stop_bits == "1" {
                                        "2"
                                    } else {
                                        "1"
                                    }
                                    .to_owned();
                                    this.settings.stop_bits = this.serial.stop_bits.clone();
                                    this.apply_serial_settings();
                                    this.persist();
                                },
                            ))
                            .child(cycle_field(
                                "校验",
                                parity_label_text(&parity),
                                "dev-parity",
                                cx,
                                |this| {
                                    this.serial.parity = match this.serial.parity.as_str() {
                                        "none" => "odd".to_owned(),
                                        "odd" => "even".to_owned(),
                                        _ => "none".to_owned(),
                                    };
                                    this.settings.parity = this.serial.parity.clone();
                                    this.apply_serial_settings();
                                    this.persist();
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(checkbox(
                                "dev-dtr",
                                "DTR",
                                self.serial.dtr,
                                cx.listener(|this, _, _, cx| {
                                    let value = !this.serial.dtr;
                                    if let Some(port) = this.connected_port()
                                        && this
                                            .workbench
                                            .dispatch(AppCommand::SetDtr {
                                                port: PortId::new(port),
                                                value,
                                            })
                                            .is_ok()
                                    {
                                        this.serial.dtr = value;
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(checkbox(
                                "dev-rts",
                                "RTS",
                                self.serial.rts,
                                cx.listener(|this, _, _, cx| {
                                    let value = !this.serial.rts;
                                    if let Some(port) = this.connected_port()
                                        && this
                                            .workbench
                                            .dispatch(AppCommand::SetRts {
                                                port: PortId::new(port),
                                                value,
                                            })
                                            .is_ok()
                                    {
                                        this.serial.rts = value;
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(checkbox(
                                "dev-auto-reconnect",
                                "自动重连",
                                auto_reconnect,
                                cx.listener(|this, _, _, cx| {
                                    this.serial.auto_reconnect = !this.serial.auto_reconnect;
                                    this.settings.auto_reconnect = this.serial.auto_reconnect;
                                    if !this.settings.auto_reconnect {
                                        this.reconnect = None;
                                    }
                                    this.persist();
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(section_title("可用端口"))
                    .when(self.view.ports.is_empty(), |el| {
                        el.child(
                            div()
                                .p(px(12.))
                                .rounded(px(8.))
                                .border_1()
                                .border_dashed()
                                .border_color(tool_ui::theme::c(BORDER_STRONG))
                                .text_size(px(11.5))
                                .text_color(tool_ui::theme::c(TEXT_MUTED))
                                .child("未发现串口；点击顶栏刷新按钮重新枚举（每 2 秒自动刷新）"),
                        )
                    })
                    .children(self.view.ports.iter().enumerate().map(|(index, port)| {
                        let name = port.label.clone();
                        let action_name = name.clone();
                        let status = self.port_status(&name).cloned();
                        let open = status.as_ref().is_some_and(|status| status.open)
                            || self.view.open_ports.iter().any(|open| open == &name);
                        let is_connecting = status.as_ref().is_some_and(|status| status.connecting)
                            || self.selected_port.as_deref() == Some(name.as_str())
                                && connecting
                                && !open;
                        let detail = port.detail.to_string();
                        let kind_label = match port.kind {
                            tool_platform::PortKind::Serial => "串口",
                            tool_platform::PortKind::Network => "网络",
                            tool_platform::PortKind::Unknown => "未知",
                        };
                        let kind_detail = if detail.is_empty() {
                            kind_label.to_owned()
                        } else {
                            format!("{kind_label} · {detail}")
                        };
                        let button_id = match index {
                            0 => "port-connect-0",
                            1 => "port-connect-1",
                            2 => "port-connect-2",
                            3 => "port-connect-3",
                            _ => "port-connect-more",
                        };
                        port_row(
                            &name,
                            &kind_detail,
                            open,
                            is_connecting,
                            button_id,
                            cx,
                            move |this| {
                                if open {
                                    let _ = this.workbench.dispatch(AppCommand::Disconnect {
                                        port: PortId::new(action_name.clone()),
                                    });
                                } else {
                                    this.connect_port(action_name.clone());
                                }
                            },
                        )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(section_title("网络模拟串口"))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child("WebSocket + JSON-RPC gcode 桥（如 Klipper / Moonraker）；添加后立即连接。"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(self.input_box(self.net_host_input.clone(), px(190.), cx))
                            .child(self.input_box(self.net_port_input.clone(), px(80.), cx))
                            .child(self.input_box(self.net_key_input.clone(), px(150.), cx))
                            .child(primary_button(
                                "net-add-connect",
                                icons::PLUS,
                                "添加并连接",
                                cx.listener(|this, _, _, cx| {
                                    let host = this.net_host_input.read(cx).value().trim().to_owned();
                                    let port_text =
                                        this.net_port_input.read(cx).value().trim().to_owned();
                                    let key = this.net_key_input.read(cx).value().trim().to_owned();
                                    if host.is_empty() {
                                        this.status_message = "请输入主机地址".to_owned();
                                        cx.notify();
                                        return;
                                    }
                                    let Ok(port) = port_text.parse::<u16>() else {
                                        this.status_message = "端口必须是 1–65535 的数字".to_owned();
                                        cx.notify();
                                        return;
                                    };
                                    let config = NetworkSerialConfig {
                                        host,
                                        port,
                                        api_key: (!key.is_empty()).then_some(key),
                                    };
                                    let name = config.display_name();
                                    if this
                                        .settings
                                        .network_ports
                                        .iter()
                                        .any(|existing| existing.display_name() == name)
                                    {
                                        this.status_message = format!("{name} 已存在，直接点击连接");
                                        cx.notify();
                                        return;
                                    }
                                    this.settings.network_ports.push(config.clone());
                                    this.persist();
                                    let _ = this.workbench.dispatch(AppCommand::RegisterNetworkPort {
                                        config,
                                    });
                                    let _ = this.workbench.dispatch(AppCommand::RefreshPorts);
                                    this.connect_port(name);
                                    cx.notify();
                                }),
                            )),
                    )
                    .children(
                        self.settings
                            .network_ports
                            .iter()
                            .enumerate()
                            .map(|(index, config)| {
                                let display = config.display_name();
                                let remove_name = display.clone();
                                let id = match index % 3 {
                                    0 => "net-remove-0",
                                    1 => "net-remove-1",
                                    _ => "net-remove-2",
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(10.))
                                    .py(px(6.))
                                    .rounded(px(7.))
                                    .bg(tool_ui::theme::a(0xFFFFFF04))
                                    .child(
                                        div()
                                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                            .text_size(px(11.))
                                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                                            .child(display),
                                    )
                                    .child(mini_button(
                                        id,
                                        "移除",
                                        true,
                                        cx.listener(move |this, _, _, cx| {
                                            this.settings
                                                .network_ports
                                                .retain(|item| item.display_name() != remove_name);
                                            this.persist();
                                            let _ = this.workbench.dispatch(
                                                AppCommand::RemoveNetworkPort {
                                                    port: PortId::new(remove_name.clone()),
                                                },
                                            );
                                            let _ = this
                                                .workbench
                                                .dispatch(AppCommand::RefreshPorts);
                                            this.status_message =
                                                format!("已移除 {remove_name}");
                                            cx.notify();
                                        }),
                                    ))
                            }),
                    ),
            )
    }

    fn port_status(&self, port: &str) -> Option<&PortStatusView> {
        self.view
            .statuses
            .iter()
            .find(|status| status.port_name.as_deref() == Some(port))
    }

    fn divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let resizing = matches!(self.resize, Some(ResizeTarget::Sender));
        div()
            .id("dock-divider")
            .group("dock-divider")
            .w_full()
            .h(px(layout::DIVIDER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.resize = Some(ResizeTarget::Sender);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .rounded_full()
                    .bg(if resizing {
                        tool_ui::theme::c(ACCENT)
                    } else {
                        tool_ui::theme::c(BORDER_SUBTLE)
                    })
                    .group_hover("dock-divider", |style| style.bg(tool_ui::theme::c(ACCENT))),
            )
    }

    fn collapsed_sender_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sender-expand")
            .flex()
            .items_center()
            .justify_between()
            .h(px(layout::COLLAPSED_SENDER_HEIGHT))
            .flex_shrink_0()
            .px(px(12.))
            .rounded(px(tool_ui::theme::RADIUS_MD))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                    .border_color(tool_ui::theme::c(BORDER_STRONG))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.sender_visible = true;
                this.persist();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(11.5))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(icon(icons::SEND, 12.5, tool_ui::theme::c(TEXT_MUTED)))
                    .child("发送器已折叠"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("展开")
                    .child(icon(icons::CHEVRON_UP, 11.0, tool_ui::theme::c(TEXT_MUTED))),
            )
    }

    fn sender_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sender = &self.sender;
        let target = self.connected_port().unwrap_or_else(|| "未连接".to_owned());
        let dtr = self.serial.dtr;
        let rts = self.serial.rts;
        let history_len = self.settings.send_history.len();
        let periodic_label = if sender.periodic_enabled {
            format!("周期 #{}", sender.periodic_count)
        } else {
            "周期发送".to_owned()
        };
        card()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child("发送"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .p(px(2.))
                            .rounded(px(7.))
                            .bg(tool_ui::theme::a(0xFFFFFF06))
                            .border_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .child(
                                div()
                                    .id("send-text")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .when(!sender.hex_mode, |el| {
                                        el.bg(tool_ui::theme::c(BG_ELEVATED))
                                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    })
                                    .when(sender.hex_mode, |el| {
                                        el.text_color(tool_ui::theme::c(TEXT_MUTED))
                                    })
                                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                                    .text_size(px(11.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sender.hex_mode = false;
                                        this.settings.sender_hex = false;
                                        this.persist();
                                        cx.notify();
                                    }))
                                    .child("文本"),
                            )
                            .child(
                                div()
                                    .id("send-hex")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .when(sender.hex_mode, |el| {
                                        el.bg(tool_ui::theme::c(BG_ELEVATED))
                                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    })
                                    .when(!sender.hex_mode, |el| {
                                        el.text_color(tool_ui::theme::c(TEXT_MUTED))
                                    })
                                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                                    .text_size(px(11.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sender.hex_mode = true;
                                        this.settings.sender_hex = true;
                                        this.persist();
                                        cx.notify();
                                    }))
                                    .child("HEX"),
                            ),
                    )
                    .child(chip(
                        "send-line-ending",
                        sender.line_ending.label(),
                        sender.line_ending != LineEnding::None,
                        cx.listener(|this, _, _, cx| {
                            let all = LineEnding::ALL;
                            let index = all
                                .iter()
                                .position(|ending| *ending == this.sender.line_ending)
                                .unwrap_or(0);
                            this.sender.line_ending = all[(index + 1) % all.len()];
                            this.settings.line_ending = this.sender.line_ending;
                            this.persist();
                            cx.notify();
                        }),
                    ))
                    .child(chip(
                        "send-history-toggle",
                        format!("历史 {history_len}"),
                        sender.show_history,
                        cx.listener(|this, _, _, cx| {
                            this.sender.show_history = !this.sender.show_history;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(format!("目标：{target}")),
                    )
                    .child(self.contributions_row("send.toolbar", cx))
                    .child(ghost_button(
                        "send-history-clear",
                        None,
                        "清历史",
                        cx.listener(|this, _, _, cx| {
                            this.settings.send_history.clear();
                            this.sender.show_history = false;
                            this.persist();
                            this.status_message = "已清空发送历史".to_owned();
                            cx.notify();
                        }),
                    ))
                    .child(div().flex_1())
                    .child(icon_button(
                        "send-collapse",
                        icons::CHEVRON_DOWN,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.sender_visible = false;
                            this.persist();
                            cx.notify();
                        }),
                    )),
            )
            .when(
                sender.show_history && !self.settings.send_history.is_empty(),
                |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .id("sender-history-scroll")
                            .max_h(px(92.))
                            .flex_shrink_0()
                            .overflow_y_scroll()
                            .border_b_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .bg(tool_ui::theme::a(0xFFFFFF03))
                            .children(self.settings.send_history.iter().rev().enumerate().map(
                                |(index, item)| {
                                    let value = item.clone();
                                    div()
                                        .id(("send-history-row", index))
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .px(px(14.))
                                        .py(px(5.))
                                        .cursor_pointer()
                                        .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                        .text_size(px(11.5))
                                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                                        .hover(|style| {
                                            style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.sender.input.update(cx, |input, cx| {
                                                input.set_value(value.clone(), window, cx);
                                            });
                                            this.sender.show_history = false;
                                            cx.notify();
                                        }))
                                        .child(div().flex_1().overflow_hidden().child(item.clone()))
                                },
                            )),
                    )
                },
            )
            .child(
                div()
                    .id("sender-input")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_h(px(0.))
                    .px(px(14.))
                    .py(px(10.))
                    .bg(tool_ui::theme::a(0xFFFFFF03))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            let handle = this.sender.input.focus_handle(cx);
                            window.focus(&handle, cx);
                            cx.notify();
                        }),
                    )
                    .child(self.sender.input.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_h(px(42.))
                    .flex_wrap()
                    .flex_shrink_0()
                    .px(px(12.))
                    .py(px(4.))
                    .border_t_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .bg(tool_ui::theme::a(0xFFFFFF03))
                    .child(checkbox(
                        "send-periodic",
                        periodic_label,
                        sender.periodic_enabled,
                        cx.listener(|this, _, _, cx| {
                            if this.sender.periodic_enabled {
                                this.sender.periodic_enabled = false;
                                this.sender.periodic_next = None;
                                this.status_message = "已停止周期发送".to_owned();
                                cx.notify();
                                return;
                            }
                            if this.connected_port().is_none() {
                                this.status_message = "周期发送需要已打开的端口".to_owned();
                                cx.notify();
                                return;
                            }
                            if this.sender.input.read(cx).value().trim().is_empty() {
                                this.status_message = "周期发送已停止：输入为空".to_owned();
                                cx.notify();
                                return;
                            }
                            let Some(interval) = this.periodic_interval() else {
                                this.status_message =
                                    "周期发送间隔必须是 1–86400000 之间的数字".to_owned();
                                cx.notify();
                                return;
                            };
                            this.sender.periodic_enabled = true;
                            this.sender.periodic_count = 0;
                            this.sender.periodic_next = Some(Instant::now() + interval);
                            this.status_message = "周期发送已启动".to_owned();
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .h(px(26.))
                            .px(px(7.))
                            .rounded(px(6.))
                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                            .border_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .w(px(68.))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    let handle = this.periodic_input.focus_handle(cx);
                                    window.focus(&handle, cx);
                                }),
                            )
                            .child(self.periodic_input.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child("ms"),
                    )
                    .child(checkbox(
                        "send-dtr",
                        "DTR",
                        dtr,
                        cx.listener(|this, _, _, cx| {
                            let value = !this.serial.dtr;
                            if let Some(port) = this.connected_port()
                                && this
                                    .workbench
                                    .dispatch(AppCommand::SetDtr {
                                        port: PortId::new(port),
                                        value,
                                    })
                                    .is_ok()
                            {
                                this.serial.dtr = value;
                            }
                            cx.notify();
                        }),
                    ))
                    .child(checkbox(
                        "send-rts",
                        "RTS",
                        rts,
                        cx.listener(|this, _, _, cx| {
                            let value = !this.serial.rts;
                            if let Some(port) = this.connected_port()
                                && this
                                    .workbench
                                    .dispatch(AppCommand::SetRts {
                                        port: PortId::new(port),
                                        value,
                                    })
                                    .is_ok()
                            {
                                this.serial.rts = value;
                            }
                            cx.notify();
                        }),
                    ))
                    .child(div().flex_1())
                    .child(ghost_button(
                        "send-clear",
                        None,
                        "清空",
                        cx.listener(|this, _, window, cx| {
                            this.sender
                                .input
                                .update(cx, |input, cx| input.reset(window, cx));
                            cx.notify();
                        }),
                    ))
                    .child(primary_button(
                        "send-submit",
                        icons::SEND,
                        "发送",
                        cx.listener(|this, _, window, cx| {
                            this.submit_send(window, cx);
                        }),
                    )),
            )
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected_port();
        let settings = self.serial_settings();
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .h(px(34.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_t_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(10.5))
            .text_color(tool_ui::theme::c(TEXT_MUTED))
            .child(div().size(px(6.)).rounded_full().bg(tool_ui::theme::c(
                if connected.is_some() {
                    GREEN
                } else {
                    TEXT_FAINT
                },
            )))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(if connected.is_some() {
                        GREEN
                    } else {
                        TEXT_MUTED
                    }))
                    .child(connected.unwrap_or_else(|| "未连接".to_owned())),
            )
            .child(format!(
                "{} {}{}{}",
                settings.baud_rate,
                settings.data_bits,
                parity_label(settings.parity),
                settings.stop_bits
            ))
            .child(format!("RX {}", format_bytes(self.rx_bytes)))
            .child(format!("TX {}", format_bytes(self.tx_bytes)))
            .child(format!("{} 行", self.terminal.rows.len()))
            .child(self.contributions_row("status_bar.left", cx))
            .child(div().flex_1())
            .child(
                div()
                    .max_w(px(300.))
                    .overflow_hidden()
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(self.status_message.clone()),
            )
            .child(self.contributions_row("status_bar.right", cx))
            .child("v3.0.0 · GPUI")
    }
}

impl Drop for Showcase {
    fn drop(&mut self) {
        self.workbench.shutdown_serial();
    }
}

impl Render for Showcase {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_height = window.viewport_size().height.as_f32();
        let geometry = layout::dock_geometry(viewport_height, self.main_ratio, self.sender_visible);
        let main_height = if self.sender_visible {
            geometry.main_height
        } else {
            (geometry.available - layout::COLLAPSED_SENDER_HEIGHT).max(0.0)
        };
        let overlay = self.overlay.map(|page| self.render_overlay(page, cx));
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(tool_ui::theme::c(BG_APP))
            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_tab.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(self.top_bar(cx))
            .child(
                div().flex().flex_1().min_h(px(0.)).overflow_hidden().child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .px(px(14.))
                        .py(px(layout::DOCK_V_PADDING))
                        .overflow_hidden()
                        .child(
                            div()
                                .h(px(main_height))
                                .flex_1()
                                .min_h(px(0.))
                                .child(self.dock_panel(cx)),
                        )
                        .when(self.sender_visible, |el| {
                            el.child(self.divider(cx)).child(
                                div()
                                    .h(px(geometry.sender_height))
                                    .flex_shrink_0()
                                    .child(self.sender_panel(cx)),
                            )
                        })
                        .when(!self.sender_visible, |el| {
                            el.child(self.collapsed_sender_bar(cx))
                        }),
                ),
            )
            .child(self.status_bar(cx))
            .when_some(self.resize, |el, target| {
                let column = matches!(
                    target,
                    ResizeTarget::Split {
                        axis: dock::Axis::Horizontal,
                        ..
                    }
                );
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .when(column, |it| it.cursor_col_resize())
                        .when(!column, |it| it.cursor_row_resize())
                        .on_mouse_move(cx.listener(
                            move |this, event: &MouseMoveEvent, window, cx| match target {
                                ResizeTarget::Sender => {
                                    let viewport_height = window.viewport_size().height.as_f32();
                                    this.main_ratio = layout::ratio_from_pointer(
                                        event.position.y.as_f32(),
                                        viewport_height,
                                    );
                                    cx.notify();
                                }
                                ResizeTarget::Split { id, axis } => {
                                    let bounds = this
                                        .split_bounds
                                        .borrow()
                                        .get(&id)
                                        .copied()
                                        .unwrap_or_else(Bounds::default);
                                    let width = bounds.size.width.as_f32().max(1.0);
                                    let height = bounds.size.height.as_f32().max(1.0);
                                    let ratio = match axis {
                                        dock::Axis::Horizontal => {
                                            (event.position.x - bounds.origin.x).as_f32() / width
                                        }
                                        dock::Axis::Vertical => {
                                            (event.position.y - bounds.origin.y).as_f32() / height
                                        }
                                    };
                                    if this.dock.set_split_ratio(id, ratio) {
                                        cx.notify();
                                    }
                                }
                            },
                        ))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resize = None;
                                this.persist();
                                cx.notify();
                            }),
                        ),
                )
            })
            .when_some(overlay, |el, overlay| el.child(overlay))
    }
}

fn value_label(text: String) -> Div {
    div()
        .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
        .text_size(px(11.5))
        .text_color(tool_ui::theme::c(TEXT_PRIMARY))
        .child(text)
}

fn port_row(
    name: &str,
    kind_detail: &str,
    open: bool,
    connecting: bool,
    action_id: &'static str,
    cx: &mut Context<Showcase>,
    on_action: impl Fn(&mut Showcase) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(8.))
        .bg(if open {
            tool_ui::theme::a(0x7C8CFF14)
        } else {
            tool_ui::theme::a(0xFFFFFF05)
        })
        .border_1()
        .border_color(if open {
            tool_ui::theme::a(0x7C8CFF3A)
        } else {
            tool_ui::theme::c(BORDER_SUBTLE)
        })
        .child(
            div()
                .size(px(7.))
                .rounded_full()
                .bg(tool_ui::theme::c(if open {
                    GREEN
                } else if connecting {
                    AMBER
                } else {
                    TEXT_FAINT
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .flex_1()
                .child(
                    div()
                        .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                        .text_size(px(12.))
                        .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(TEXT_MUTED))
                        .child(kind_detail.to_owned()),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(if open { GREEN } else { TEXT_MUTED }))
                .child(if open {
                    "已连接"
                } else if connecting {
                    "连接中…"
                } else {
                    "未连接"
                }),
        )
        .child(mini_button(
            action_id,
            if open { "断开" } else { "连接" },
            false,
            cx.listener(move |this, _, _, cx| {
                on_action(this);
                cx.notify();
            }),
        ))
}

fn cycle_field(
    label: &'static str,
    value: &str,
    id: &'static str,
    cx: &mut Context<Showcase>,
    on_click: impl Fn(&mut Showcase) + 'static,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(9.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                .border_1()
                .border_color(tool_ui::theme::c(BORDER))
                .cursor_pointer()
                .font(tool_ui::theme::mono_font(FontWeight::MEDIUM))
                .text_size(px(11.5))
                .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                .hover(|style| style.border_color(tool_ui::theme::c(BORDER_STRONG)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_click(this);
                    cx.notify();
                }))
                .child(value.to_owned())
                .child(icon(
                    icons::CHEVRON_DOWN,
                    10.0,
                    tool_ui::theme::c(TEXT_MUTED),
                )),
        )
}

struct TabDragGhost {
    label: String,
    position: Point<Pixels>,
}

impl Render for TabDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.position.x - px(50.))
            .pt(self.position.y - px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(11.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .bg(tool_ui::theme::c(BG_ELEVATED))
                    .border_1()
                    .border_color(tool_ui::theme::c(ACCENT))
                    .shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(6.), tool_ui::theme::a(0x00000066).into())
                            .blur_radius(px(18.)),
                    ])
                    .text_size(px(11.5))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(self.label.clone()),
            )
    }
}

fn format_timestamp_ms(ms: u64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms as i64)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| "--:--:--.---".to_owned())
}

fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let value = bytes as f64;
    if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn parity_label(parity: SerialParity) -> &'static str {
    match parity {
        SerialParity::None => "N",
        SerialParity::Odd => "O",
        SerialParity::Even => "E",
    }
}

fn parity_label_text(parity: &str) -> &'static str {
    match parity {
        "odd" => "奇校验",
        "even" => "偶校验",
        _ => "无校验",
    }
}

fn parse_serial_settings(
    baud: &str,
    data_bits: &str,
    stop_bits: &str,
    parity: &str,
) -> SerialSettings {
    let defaults = SerialSettings::default();
    SerialSettings {
        baud_rate: baud
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|value| *value > 0)
            .unwrap_or(defaults.baud_rate),
        data_bits: data_bits
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|value| matches!(*value, 5..=8))
            .unwrap_or(defaults.data_bits),
        stop_bits: stop_bits
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|value| matches!(*value, 1 | 2))
            .unwrap_or(defaults.stop_bits),
        parity: match parity.trim().to_ascii_lowercase().as_str() {
            "odd" => SerialParity::Odd,
            "even" => SerialParity::Even,
            _ => SerialParity::None,
        },
    }
}

fn short_port(port: &str) -> String {
    if port.is_empty() {
        "—".to_owned()
    } else if port.len() > 10 {
        format!("{}…", &port[..9])
    } else {
        port.to_owned()
    }
}

fn level_label(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Trace => "TRACE",
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    }
}

fn level_style(level: LogLevel) -> (u32, u32) {
    match level {
        LogLevel::Error => (RED, 0xF871711A),
        LogLevel::Warn => (AMBER, 0xF6C4531A),
        LogLevel::Info => (CYAN, 0x5EEAD41A),
        LogLevel::Debug | LogLevel::Trace => (TEXT_MUTED, 0xFFFFFF0A),
    }
}

fn apply_theme_choice(choice: &str) -> Result<(), String> {
    let path = Path::new(choice);
    if path.is_file() {
        tool_ui::theme::apply_theme_file(path)?;
        return Ok(());
    }
    if tool_ui::theme::apply_builtin_theme(choice).is_ok() {
        return Ok(());
    }
    if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        && tool_ui::theme::apply_builtin_theme(stem).is_ok()
    {
        return Ok(());
    }
    Err(format!("主题不存在：{choice}"))
}

fn cached_check_result(
    read_cache: impl FnOnce() -> Option<tool_updater::CheckCache>,
    force: bool,
) -> Option<UpdateCheckResult> {
    if force {
        return None;
    }
    let cache = read_cache().filter(|cache| {
        tool_updater::is_cache_valid(cache)
            && tool_updater::update_info::is_pinned_sha256(&cache.sha256)
    })?;
    Some(UpdateCheckResult {
        version: cache.latest_version,
        download_url: String::new(),
        sha256: cache.sha256,
        changelog: Vec::new(),
        cached: true,
    })
}

fn main() {
    application().run(|cx: &mut App| {
        cx.bind_keys([
            KeyBinding::new("backspace", Backspace, Some("TextInput")),
            KeyBinding::new("delete", Delete, Some("TextInput")),
            KeyBinding::new("left", Left, Some("TextInput")),
            KeyBinding::new("right", Right, Some("TextInput")),
            KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
            KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
            KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
            KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
            KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
            KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
            KeyBinding::new("home", Home, Some("TextInput")),
            KeyBinding::new("end", End, Some("TextInput")),
            KeyBinding::new("enter", Enter, Some("TextInput")),
            KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some("TextInput")),
        ]);
        let bounds = Bounds::centered(
            None,
            size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
            cx,
        );
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1080.0), px(700.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("硬件调试工作台")),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |_, cx| cx.new(Showcase::new),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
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
