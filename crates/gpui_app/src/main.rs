//! Hardware Workbench · GPUI composition root.
//!
//! 双轨迁移的首版真实应用：复用 `tool-application::Workbench` 与 `DataBus`，
//! 不依赖 egui / eframe / egui_tiles。顶栏、Dock 多窗格、接收/日志/设备/发送器、
//! 真实串口枚举、连接/断开、DMT/发送与系统日志都走 Workbench 的唯一命令/事件通道。

mod dock;
mod layout;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use dock::{DockNode, DockTree, DropZone, PanelKind, TabDrag, TabPane};
use gpui::{
    AnyElement, App, Bounds, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseMoveEvent, Pixels, Point, Render, SharedString, Stateful, TitlebarOptions,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px, relative, size, uniform_list,
};
use gpui_platform::application;
use tool_application::query::PortStatusView;
use tool_application::{AppCommand, ApplicationConfig, TaskKind, TransportView, Workbench};
use tool_core::topics;
use tool_core::{Direction, Event, LogLevel, Payload};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_platform::{PortId, SerialParity, SerialSettings};
use tool_ui::components::{
    badge, card, checkbox, chip, ghost_button, icon_button, link_button, mini_button,
    primary_button, section_title,
};
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::{
    ACCENT, ACCENT_SOFT, AMBER, BG_APP, BG_ELEVATED, BORDER, BORDER_STRONG, BORDER_SUBTLE, CYAN,
    GREEN, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

const TERMINAL_MAX_ROWS: usize = 5_000;
const LOG_MAX_ROWS: usize = 5_000;
const REFRESH_PORTS_INTERVAL: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(16);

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
enum FocusTarget {
    Sender,
    Baud,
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
        }
    }
}

impl TerminalState {
    fn push(&mut self, mut row: TermRow) -> bool {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        while self.rows.len() >= TERMINAL_MAX_ROWS {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
        self.dirty_visible = true;
        true
    }

    fn rebuild_visible(&mut self) {
        if !self.dirty_visible {
            return;
        }
        self.visible.clear();
        for (index, row) in self.rows.iter().enumerate() {
            if self.filter.accepts(row.direction) {
                self.visible.push(index);
            }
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
        }
    }
}

impl LogState {
    fn push(&mut self, mut row: LogRow) -> bool {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        while self.rows.len() >= LOG_MAX_ROWS {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
        self.dirty_visible = true;
        true
    }

    fn rebuild_visible(&mut self) {
        if !self.dirty_visible {
            return;
        }
        self.visible.clear();
        for (index, row) in self.rows.iter().enumerate() {
            if self.filter.accepts(row.level) {
                self.visible.push(index);
            }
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
    text: String,
    hex_mode: bool,
    crlf: bool,
    focus_target: FocusTarget,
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
    sender: SenderState,
    terminal: TerminalState,
    logs: LogState,
    focus_handle: FocusHandle,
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
}

impl Showcase {
    fn new(cx: &mut Context<Self>) -> Self {
        let config = load_legacy_application_config();
        let bus = DataBus::new();
        let rx = bus.subscribe_lossy_bounded(TopicFilter::exact(topics::SERIAL_RX), 65_536);
        let tx = bus.subscribe_lossy_bounded(TopicFilter::exact(topics::SERIAL_TX), 65_536);
        let system_logs =
            bus.subscribe_lossy_bounded(TopicFilter::exact(topics::LOG_SYSTEM), 4_096);
        let mut workbench = Workbench::new(bus.clone()).with_config(config.clone());
        let ui_events = workbench.subscribe_ui_events();
        let _ = workbench.dispatch(AppCommand::RefreshPorts);
        let view = workbench.query_transport();
        let saved = layout::load_layout(&layout::layout_path());
        let serial = SerialUi {
            baud_rate: config.baud_rate,
            data_bits: config.data_bits,
            stop_bits: config.stop_bits,
            parity: config.parity,
            auto_reconnect: config.auto_reconnect,
            dtr: false,
            rts: false,
        };
        let state = Self {
            workbench,
            _bus: bus,
            rx,
            tx,
            system_logs,
            ui_events,
            view,
            selected_port: config.selected_port,
            serial,
            sender: SenderState {
                text: String::new(),
                hex_mode: false,
                crlf: true,
                focus_target: FocusTarget::Sender,
            },
            terminal: TerminalState::default(),
            logs: LogState::default(),
            focus_handle: cx.focus_handle(),
            started: Instant::now(),
            last_refresh: Instant::now(),
            rx_bytes: 0,
            tx_bytes: 0,
            status_message: "已就绪".to_owned(),
            main_ratio: saved.main_ratio,
            sender_visible: saved.sender_visible,
            resize: None,
            dock: saved.dock,
            dragging_tab: None,
            split_bounds: Rc::new(RefCell::new(HashMap::new())),
        };
        Self::start_poll_loop(cx);
        state
    }

    fn start_poll_loop(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;
                let updated = this.update(cx, |this, cx| {
                    if this.tick() {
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

    fn tick(&mut self) -> bool {
        self.workbench.tick(self.started.elapsed().as_secs_f64());
        let mut changed = false;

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
            let reason = if closed.reason.as_str() == "device_lost" {
                "设备已拔出或链路失效"
            } else {
                "用户关闭"
            };
            self.status_message = format!("{} 已断开（{reason}）", closed.port);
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
            } else if was_connected.is_some() {
                self.status_message = "端口已断开".to_owned();
            } else if was_connecting && !view.connecting {
                self.status_message = "连接失败，请查看日志".to_owned();
            }
            self.view = view;
            changed = true;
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

    fn persist(&self) {
        let state = layout::LayoutState {
            main_ratio: self.main_ratio,
            sender_visible: self.sender_visible,
            dock: self.dock.clone(),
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

    fn submit_send(&mut self) {
        let Some(port) = self.connected_port() else {
            self.status_message = "未连接端口，无法发送".to_owned();
            return;
        };
        let text = self.sender.text.clone();
        if text.trim().is_empty() {
            return;
        }
        let command = if self.sender.hex_mode {
            AppCommand::SendHex {
                port: PortId::new(port),
                hex: text,
                strict: true,
            }
        } else {
            AppCommand::SendText {
                port: PortId::new(port),
                text: format!("{text}{}", if self.sender.crlf { "\r\n" } else { "" }),
            }
        };
        match self.workbench.dispatch(command) {
            Ok(_) => self.status_message = "已提交发送".to_owned(),
            Err(error) => self.status_message = error.to_string(),
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.control || event.keystroke.modifiers.alt {
            return;
        }
        match self.sender.focus_target {
            FocusTarget::Sender => match event.keystroke.key.as_str() {
                "enter" => {
                    self.submit_send();
                    cx.notify();
                }
                "backspace" => {
                    self.sender.text.pop();
                    cx.notify();
                }
                _ => {
                    if let Some(text) = event.keystroke.key_char.as_deref() {
                        self.sender.text.push_str(text);
                        cx.notify();
                    }
                }
            },
            FocusTarget::Baud => match event.keystroke.key.as_str() {
                "backspace" => {
                    self.serial.baud_rate.pop();
                    self.apply_serial_settings();
                    cx.notify();
                }
                "enter" => {
                    self.apply_serial_settings();
                    cx.notify();
                }
                _ => {
                    if let Some(text) = event.keystroke.key_char.as_deref()
                        && text.chars().all(|ch| ch.is_ascii_digit())
                    {
                        self.serial.baud_rate.push_str(text);
                        self.apply_serial_settings();
                        cx.notify();
                    }
                }
            },
        }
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
            .bg(tool_ui::theme::c(0x0C0E15))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(32.))
                            .rounded(px(8.))
                            .bg(linear_gradient(
                                140.,
                                linear_color_stop(tool_ui::theme::c(ACCENT), 0.0),
                                linear_color_stop(tool_ui::theme::c(CYAN), 1.0),
                            ))
                            .text_size(px(11.))
                            .font(tool_ui::theme::ui_font(FontWeight::BOLD))
                            .text_color(tool_ui::theme::c(0x0A0C14))
                            .child("HW"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                                    .text_size(px(13.))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    .child("硬件调试工作台"),
                            )
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                                    .child("SERIAL MONITOR · GPUI"),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(1.))
                    .h(px(22.))
                    .bg(tool_ui::theme::c(BORDER_SUBTLE))
                    .mx(px(4.)),
            )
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(tool_ui::theme::a(0x3DDC9714))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(GREEN))
                    .child(icon(icons::PLUG, 12.0, tool_ui::theme::c(GREEN)))
                    .child("GPUI 预览"),
            )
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
                            .child(active.meta()),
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
        let tab_id = pane_id * 100 + panel as u64;
        div()
            .id(("dock-tab", tab_id))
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
                    label: info.panel.title(),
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
            .child(panel.title())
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
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(format!("{} 行 / 上限 {}", total, TERMINAL_MAX_ROWS)),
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
                                        .h(px(27.))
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
                                                .text_size(px(11.5))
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
                                        .h(px(27.))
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
                                                .text_size(px(11.5))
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
        let baud = self.serial.baud_rate.clone();
        let baud_focused = self.sender.focus_target == FocusTarget::Baud;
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
                                            .child("波特率（点击后输入数字）"),
                                    )
                                    .child(
                                        div()
                                            .id("dev-baud")
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .w(px(116.))
                                            .px(px(9.))
                                            .py(px(6.))
                                            .rounded(px(6.))
                                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                                            .border_1()
                                            .border_color(if baud_focused {
                                                tool_ui::theme::c(ACCENT)
                                            } else {
                                                tool_ui::theme::c(BORDER)
                                            })
                                            .cursor_pointer()
                                            .font(tool_ui::theme::mono_font(FontWeight::MEDIUM))
                                            .text_size(px(11.5))
                                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                if this.sender.focus_target != FocusTarget::Baud {
                                                    this.sender.focus_target = FocusTarget::Baud;
                                                    this.serial.baud_rate.clear();
                                                    this.apply_serial_settings();
                                                }
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            }))
                                            .child(if baud.is_empty() {
                                                "115200".to_owned()
                                            } else {
                                                baud.clone()
                                            }),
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
                                    this.apply_serial_settings();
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
                                    this.apply_serial_settings();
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
                                    this.apply_serial_settings();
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
                                        this.sender.focus_target = FocusTarget::Sender;
                                        cx.notify();
                                    }))
                                    .child("HEX"),
                            ),
                    )
                    .child(chip(
                        "send-crlf",
                        "CRLF",
                        sender.crlf,
                        cx.listener(|this, _, _, cx| {
                            this.sender.crlf = !this.sender.crlf;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(format!("目标：{target}")),
                    )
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
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(12.))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .when(sender.focus_target == FocusTarget::Sender, |el| {
                        el.bg(tool_ui::theme::a(0xFFFFFF03))
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.sender.focus_target = FocusTarget::Sender;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(if sender.text.is_empty() {
                        "点击输入指令，Enter 发送；HEX 模式直接输入十六进制".to_owned()
                    } else {
                        sender.text.clone()
                    })
                    .child(
                        div()
                            .w(px(2.))
                            .h(px(15.))
                            .bg(tool_ui::theme::c(ACCENT))
                            .when(sender.focus_target != FocusTarget::Sender, |el| el.hidden()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .border_t_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .bg(tool_ui::theme::a(0xFFFFFF03))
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
                        cx.listener(|this, _, _, cx| {
                            this.sender.text.clear();
                            cx.notify();
                        }),
                    ))
                    .child(primary_button(
                        "send-submit",
                        icons::SEND,
                        "发送",
                        cx.listener(|this, _, _, cx| {
                            this.submit_send();
                            cx.notify();
                        }),
                    )),
            )
    }

    fn status_bar(&self) -> impl IntoElement {
        let connected = self.connected_port();
        let settings = self.serial_settings();
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .h(px(34.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(tool_ui::theme::c(0x0C0E15))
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
            .child(div().flex_1())
            .child(
                div()
                    .max_w(px(300.))
                    .overflow_hidden()
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(self.status_message.clone()),
            )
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
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(tool_ui::theme::c(BG_APP))
            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.on_key_down(event, cx);
            }))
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
                        .child(self.dock_panel(cx))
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
            .child(self.status_bar())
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
    }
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
    label: &'static str,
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
                    .child(self.label),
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

fn legacy_workspace_path() -> Option<PathBuf> {
    dirs_next::config_dir().map(|dir| dir.join("HardwareWorkbench").join("workspace.json"))
}

fn load_legacy_application_config() -> ApplicationConfig {
    let Some(path) = legacy_workspace_path() else {
        return ApplicationConfig::default();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return ApplicationConfig::default();
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(value) => application_config_from_workspace_value(&value),
        Err(_) => ApplicationConfig::default(),
    }
}

fn application_config_from_workspace_value(value: &serde_json::Value) -> ApplicationConfig {
    let mut config = ApplicationConfig::default();
    if let Some(port) = value.get("selected_port").and_then(|v| v.as_str()) {
        config.selected_port = Some(port.to_owned());
    }
    if let Some(text) = value.get("baud_rate").and_then(|v| v.as_str()) {
        config.baud_rate = text.to_owned();
    }
    if let Some(text) = value.get("data_bits").and_then(|v| v.as_str()) {
        config.data_bits = text.to_owned();
    }
    if let Some(text) = value.get("stop_bits").and_then(|v| v.as_str()) {
        config.stop_bits = text.to_owned();
    }
    if let Some(text) = value.get("parity").and_then(|v| v.as_str()) {
        config.parity = text.to_owned();
    }
    if let Some(flag) = value.get("auto_reconnect").and_then(|v| v.as_bool()) {
        config.auto_reconnect = flag;
    }
    if let Some(number) = value
        .get("terminal_merge_window_ms")
        .and_then(|v| v.as_u64())
    {
        config.terminal_merge_window_ms = number;
    }
    if let Some(number) = value.get("terminal_max_entries").and_then(|v| v.as_u64()) {
        config.terminal_max_entries = number as usize;
    }
    if let Some(number) = value.get("log_max_entries").and_then(|v| v.as_u64()) {
        config.log_max_entries = number as usize;
    }
    if let Some(ports) = value.get("network_ports")
        && let Ok(parsed) = serde_json::from_value(ports.clone())
    {
        config.network_ports = parsed;
    }
    config
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1320.0), px(850.0)), cx);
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
    fn legacy_workspace_value_maps_to_application_config() {
        let value = serde_json::json!({
            "selected_port": "COM7",
            "baud_rate": "921600",
            "data_bits": "7",
            "stop_bits": "2",
            "parity": "even",
            "auto_reconnect": false,
            "terminal_merge_window_ms": 12,
            "terminal_max_entries": 1234,
            "log_max_entries": 4321,
            "network_ports": []
        });
        let config = application_config_from_workspace_value(&value);
        assert_eq!(config.selected_port.as_deref(), Some("COM7"));
        assert_eq!(config.baud_rate, "921600");
        assert_eq!(config.data_bits, "7");
        assert_eq!(config.stop_bits, "2");
        assert_eq!(config.parity, "even");
        assert!(!config.auto_reconnect);
        assert_eq!(config.terminal_merge_window_ms, 12);
        assert_eq!(config.terminal_max_entries, 1234);
        assert_eq!(config.log_max_entries, 4321);
    }
}
