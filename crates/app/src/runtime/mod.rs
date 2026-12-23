pub(crate) mod inputs;
pub(crate) mod serial;
pub(crate) mod telemetry;
pub(crate) mod wake;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Context, Entity, Window, prelude::*, px};
use tool_application::{AppCommand, ApplicationConfig, TaskKind, TransportView, Workbench};
use tool_core::{Event, Payload, topics};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_platform::SerialSettings;
use tool_ui::TextInput;

use crate::app::helpers::{apply_theme_choice, parse_serial_settings};
use crate::app::notifications::{self, NotificationUi};
use crate::app::render::{self};
use crate::app::types::{
    ClosedEventAction, SettingsCategory, WindowUiState, classify_closed_event,
};
use crate::config::instances::ConfigSession;
use crate::config::layout::{self};
use crate::config::layout_menu::LayoutMenuState;
use crate::config::{self, AppSettings};
use crate::devices::forms::DeviceFormInputs;
use crate::dock::PanelKind;
use crate::logs::state::LogState;
use crate::plugins::dialog::{FileDialogResult, FileDialogState};
use crate::plugins::state::MarketplaceRuntime;
use crate::runtime::wake::WakeSignal;
use crate::sender::state::SenderState;
use crate::serial::controls::SerialUi;
use crate::serial::state::ReconnectState;
use crate::ssh::window::SshTerminalPanel;
use crate::terminal::state::TerminalState;
use crate::update::state::UpdateRuntime;
use crate::{REFRESH_PORTS_INTERVAL, WorkbenchApp};

struct InitialInputs {
    sender: Entity<TextInput>,
    sender_history_search: Entity<TextInput>,
    term_search: Entity<TextInput>,
    log_search: Entity<TextInput>,
    proxy: Entity<TextInput>,
    periodic: Entity<TextInput>,
    device_forms: DeviceFormInputs,
}

struct WorkbenchHandles {
    workbench: Workbench,
    bus: DataBus,
    wake: WakeSignal,
    rx: Subscription,
    tx: Subscription,
    system_logs: Subscription,
    ui_events: tool_application::UiEventSubscriptions,
    view: TransportView,
}

type ExportChannel = (
    std::sync::mpsc::Sender<Result<String, String>>,
    std::sync::mpsc::Receiver<Result<String, String>>,
);
type FileDialogChannel = (
    std::sync::mpsc::Sender<FileDialogResult>,
    std::sync::mpsc::Receiver<FileDialogResult>,
);

pub(crate) fn next_periodic_deadline(
    scheduled: Instant,
    interval: Duration,
    now: Instant,
) -> Instant {
    let mut next = scheduled + interval;
    if next <= now {
        let behind = now.saturating_duration_since(next);
        let interval_ns = interval.as_nanos().max(1);
        let steps = (behind.as_nanos() / interval_ns) as u64;
        let steps = (steps + 1).min(u64::from(u32::MAX - 1)) as u32;
        next += interval.saturating_mul(steps);
    }
    next
}

pub(crate) fn sort_serial_batch(events: &mut [Event]) {
    events.sort_by_key(|event| (event.timestamp_ms, event.id));
}

impl WorkbenchApp {
    pub(crate) fn new(
        window: &mut Window,
        saved: layout::LayoutState,
        config_session: ConfigSession,
        cx: &mut Context<Self>,
    ) -> Self {
        let wake = WakeSignal::new();
        let mut settings = saved.settings.clone();
        let config = Self::application_config(&settings);
        let (handles, status_message, theme_fallback) =
            Self::start_workbench(&settings, config, wake);
        if theme_fallback {
            settings.theme_path = None;
        }
        tool_ui::theme::set_ui_metrics(settings.ui_font_size, settings.ui_density.is_compact());
        cx.set_reduce_motion(settings.reduce_motion);
        let custom_baud = cx.new(|cx| {
            TextInput::new("自定义波特率", settings.baud_rate.clone(), cx)
                .mono()
                .font_size(px(11.5))
                .aria_label("自定义波特率")
        });
        let serial = SerialUi {
            baud_rate: settings.baud_rate.clone(),
            data_bits: settings.data_bits.clone(),
            stop_bits: settings.stop_bits.clone(),
            parity: settings.parity.clone(),
            auto_reconnect: settings.auto_reconnect,
            dtr: true,
            rts: true,
            custom_baud,
            port_meta_editor: None,
        };
        let inputs = Self::create_initial_inputs(cx, &settings);
        let mut state = Self::assemble_state(
            saved,
            config_session,
            handles,
            (serial, inputs, status_message, theme_fallback),
            cx,
        );
        state.terminal.focus = Some(cx.focus_handle());
        state.logs.focus = Some(cx.focus_handle());
        state.register_input_observers(window, cx);
        state.apply_window_material(window);
        let window_title = crate::app::titlebar::format_window_title(
            state
                .config_session
                .borrow()
                .instance_info()
                .map(|(slot, _)| slot),
        );
        window.set_window_title(&window_title);
        if theme_fallback {
            state.persist();
        }
        Self::start_poll_loop(cx);
        state
    }

    fn application_config(settings: &AppSettings) -> ApplicationConfig {
        ApplicationConfig {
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
            port_groups: settings
                .port_groups
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            enabled_plugins: settings.enabled_plugins.clone(),
            network_proxy_url: (!settings.network_proxy_url.trim().is_empty())
                .then(|| settings.network_proxy_url.clone()),
        }
    }

    fn start_workbench(
        settings: &AppSettings,
        config: ApplicationConfig,
        wake: WakeSignal,
    ) -> (WorkbenchHandles, String, bool) {
        let bus = DataBus::new();
        let rx = bus.subscribe_lossy_bounded(TopicFilter::exact(topics::SERIAL_RX), 65_536);
        let tx = bus.subscribe_lossy_bounded(TopicFilter::exact(topics::SERIAL_TX), 65_536);
        let system_logs =
            bus.subscribe_lossy_bounded(TopicFilter::exact(topics::LOG_SYSTEM), 4_096);
        let mut workbench = Workbench::new(bus.clone()).with_config(config);
        workbench.set_wake_hook(wake.hook());
        let _ = workbench.dispatch(AppCommand::RefreshPorts);
        let plugin_dir = config::user_plugins_dir();
        if let Err(error) = std::fs::create_dir_all(&plugin_dir) {
            log::warn!("创建插件目录失败 {}：{error}", plugin_dir.display());
        }
        tool_marketplace::retire_old_plugin_dirs(&plugin_dir);
        let _ = workbench.dispatch(AppCommand::DiscoverPlugins {
            roots: vec![plugin_dir],
        });
        let ui_events = workbench.subscribe_ui_events();
        let view = workbench.query_transport();

        let mut status_message = "已就绪".to_owned();
        let mut theme_fallback = false;
        if let Some(theme_choice) = settings.theme_path.as_deref()
            && let Err(error) = apply_theme_choice(theme_choice)
        {
            status_message = format!("加载主题失败，已回落默认主题：{error}");
            theme_fallback = true;
        }

        let handles = WorkbenchHandles {
            workbench,
            bus,
            wake,
            rx,
            tx,
            system_logs,
            ui_events,
            view,
        };
        (handles, status_message, theme_fallback)
    }

    fn create_initial_inputs(cx: &mut Context<Self>, settings: &AppSettings) -> InitialInputs {
        let sender = cx.new(|cx| {
            let placeholder = if settings.sender_hex {
                crate::sender::SENDER_HEX_PLACEHOLDER
            } else {
                crate::sender::SENDER_TEXT_PLACEHOLDER
            };
            TextInput::new(placeholder, "", cx)
                .mono()
                .font_size(px(12.))
                .multiline()
                .max_lines(usize::MAX)
                .history_navigation()
        });
        let sender_history_search =
            cx.new(|cx| TextInput::new("搜索发送历史", "", cx).font_size(px(13.)));
        let term_search = cx.new(|cx| {
            TextInput::new("搜索内容 / HEX", "", cx)
                .font_size(px(11.5))
                .submit_on_enter()
                .history_navigation()
        });
        let log_search = cx.new(|cx| {
            TextInput::new("搜索时间 / 来源 / 消息", "", cx)
                .font_size(px(11.5))
                .submit_on_enter()
                .history_navigation()
        });
        let proxy = cx.new({
            let value = settings.network_proxy_url.clone();
            |cx| {
                TextInput::new("留空使用系统代理或直连", value, cx)
                    .mono()
                    .font_size(px(11.5))
            }
        });
        let periodic = cx.new({
            let value = settings.periodic_interval_ms.clone();
            |cx| TextInput::new("1000", value, cx).mono().font_size(px(11.5))
        });
        let device_forms = DeviceFormInputs::new(cx, settings);
        InitialInputs {
            sender,
            sender_history_search,
            term_search,
            log_search,
            proxy,
            periodic,
            device_forms,
        }
    }

    fn sender_state(input: Entity<TextInput>, settings: &AppSettings) -> SenderState {
        SenderState {
            input,
            hex_mode: settings.sender_hex,
            hex_strict: true,
            line_ending: settings.line_ending,
            periodic_enabled: false,
            periodic_count: 0,
            periodic_next: None,
            show_history: false,
            last_submit_count: 0,
            last_input: String::new(),
            history_index: None,
            history_saved_input: String::new(),
            history_recalled_text: None,
            seen_history_up: 0,
            seen_history_down: 0,
            search_escape_seen: 0,
        }
    }

    fn create_ssh_panel(
        cx: &mut Context<Self>,
        settings: &AppSettings,
    ) -> Entity<SshTerminalPanel> {
        let main = cx.weak_entity();
        let profiles = settings.ssh_ports.clone();
        let panel = cx.new(move |cx| SshTerminalPanel::new(main, profiles, cx));
        if let Some(name) = settings.selected_ssh_profile.as_deref() {
            panel.update(cx, |panel, cx| panel.restore_profile_by_name(name, cx));
        }
        panel
    }

    #[rustfmt::skip]
    fn assemble_state(
        saved: layout::LayoutState,
        config_session: ConfigSession,
        handles: WorkbenchHandles,
        init: (SerialUi, InitialInputs, String, bool),
        cx: &mut Context<Self>,
    ) -> Self {
        let (serial, inputs, status_message, theme_fallback) = init;
        let mut settings = saved.settings;
        if theme_fallback {
            settings.theme_path = None;
        }
        tool_ui::theme::set_ui_metrics(settings.ui_font_size, settings.ui_density.is_compact());
        cx.set_reduce_motion(settings.reduce_motion);
        let ((export_tx, export_rx), (file_dialog_tx, file_dialog_rx)) = Self::dialog_channels();
        let (sender, terminal, logs) = Self::initial_panels(&settings, inputs.sender);
        Self {
            workbench: handles.workbench, wake: handles.wake,
            scheduled_wake_deadline: Cell::new(None), font_zoom_accumulator: 0.0,
            rx: handles.rx, tx: handles.tx, system_logs: handles.system_logs,
            ui_events: handles.ui_events, view: handles.view,
            selected_port: settings.selected_port.clone(),
            connection_mode: settings.connection_mode,
            serial, serial_lines: HashMap::new(), settings: settings.clone(),
            sender, sender_history_search: inputs.sender_history_search,
            sender_history_scroll: 0, sender_history_clear_armed: None,
            sender_history_closed_at: None, _subscriptions: Vec::new(),
            terminal, logs, term_search: inputs.term_search, log_search: inputs.log_search,
            proxy_input: inputs.proxy, periodic_input: inputs.periodic,
            device_forms: inputs.device_forms, plugin_setting_inputs: HashMap::new(),
            plugin_setting_input_cache: HashMap::new(), plugin_confirm_uninstall: None,
            started: Instant::now(), last_refresh: Instant::now(), rx_bytes: 0, tx_bytes: 0,
            telemetry: crate::runtime::telemetry::ThroughputTracker::new(),
            ssh_telemetry_seen: (0, 0),
            notification_ui: NotificationUi::new(&status_message),
            status_message, sender_error: None,
            config_session: RefCell::new(config_session),
            window_state: WindowUiState::new(saved.window, saved.read_only),
            resize: None, dock: saved.dock, ssh_panel: Self::create_ssh_panel(cx, &settings),
            layout_menu: LayoutMenuState::default(),
            sender_panel_bounds: Rc::new(RefCell::new(None)), dragging_tab: None,
            split_bounds: Rc::new(RefCell::new(HashMap::new())),
            root_focus: cx.focus_handle(), return_focus: None, focus_before_pointer_down: None,
            focus_restore: render::FocusRestore::None,
            titlebar_close_hovered: false,
            overlay: None, settings_category: SettingsCategory::Workspace, plugins_tab: 0,
            market: MarketplaceRuntime::default(), update: UpdateRuntime::initial(),
            term_export_menu: false, log_export_menu: false,
            port_menu_open: false, port_menu_closed_at: None,
            port_pill_bounds: Rc::new(RefCell::new(None)),
            top_param_menu: None, top_param_closed_at: None,
            top_param_bounds: Rc::new(RefCell::new(HashMap::new())),
            contribution_states: HashMap::new(), reconnect: None,
            pending_connect_port: None, pending_plugin_reloads: HashSet::new(),
            plugin_restore_attempted: HashSet::new(), force_close_confirm: None,
            export_tx, export_rx, _bus: handles.bus,
            file_dialog: FileDialogState::new(file_dialog_tx, file_dialog_rx),
        }
    }

    fn dialog_channels() -> (ExportChannel, FileDialogChannel) {
        (std::sync::mpsc::channel(), std::sync::mpsc::channel())
    }

    fn initial_panels(
        settings: &AppSettings,
        sender_input: Entity<TextInput>,
    ) -> (SenderState, TerminalState, LogState) {
        let mut terminal = TerminalState::default();
        terminal.set_limits(settings.terminal_max_entries);
        let mut logs = LogState::default();
        logs.set_limits(settings.log_max_entries);
        let sender = Self::sender_state(sender_input, settings);
        (sender, terminal, logs)
    }

    pub(crate) fn start_poll_loop(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((epoch, delay, wake)) = this.read_with(cx, |this, _| {
                    let delay = this.next_poll_delay(Instant::now());
                    (this.wake.snapshot(), delay, this.wake.clone())
                }) else {
                    break;
                };
                if !delay.is_zero() {
                    cx.background_executor()
                        .spawn(async move {
                            wake.wait_from(epoch, Some(delay));
                        })
                        .await;
                }
                let updated = this.update(cx, |this, cx| {
                    if this.tick(cx) {
                        cx.notify();
                    }
                    this.focus_restore != render::FocusRestore::None
                });
                let Ok(restore_focus) = updated else {
                    break;
                };
                if restore_focus
                    && this
                        .update_in(cx, |this, window, cx| {
                            if this.finish_deferred_focus_restore(window, cx) {
                                cx.notify();
                            }
                        })
                        .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        if self.window_state.dirty
            && self.window_state.last_persist.elapsed() >= Duration::from_millis(500)
        {
            self.window_state.dirty = false;
            self.window_state.last_persist = Instant::now();
            self.persist();
        }
        self.workbench.tick(self.started.elapsed().as_secs_f64());
        let mut changed = self.sync_inputs(cx);
        changed |= self.sync_ssh_panel_font(cx);
        changed |= self.tick_plugins(cx);
        changed |= self.poll_file_dialogs(cx);
        changed |= self.tick_periodic_send(cx);
        changed |= self.tick_marketplace();
        changed |= self.tick_update(cx);
        self.refresh_ports_if_due();

        let (stream_changed, mut terminal_rows, log_rows) = self.drain_stream_events();
        changed |= stream_changed;
        changed |= self.drain_ui_events();
        changed |= self.tick_terminal_nav_highlight();
        changed |= self.tick_logs_nav_highlight();
        changed |= self.tick_terminal_clear_confirm();
        changed |= self.tick_logs_clear_confirm();
        changed |= self.tick_sender_history_confirm();
        changed |= self.tick_force_close_confirm();
        changed |= self.tick_network_remove_confirm();
        changed |= self.tick_window_confirm();
        changed |= self.tick_plugin_uninstall_confirm();
        changed |= self
            .ssh_panel
            .update(cx, |panel, cx| panel.tick_confirm_delete(cx));
        let idle_rows = self.flush_idle_serial_lines();
        changed |= idle_rows;
        terminal_rows |= idle_rows;
        changed |= self.sync_transport_view();
        changed |= self.tick_reconnect(cx);
        self.sync_ssh_telemetry(cx);
        changed |= self.telemetry.tick(Instant::now());
        self.push_data_loss_notifications();
        self.sync_status_notification();
        if self.notification_ui.center.tick() {
            changed = true;
        }
        if self.notification_ui.overflow_open && self.notification_ui.center.visible_count() <= 1 {
            self.notification_ui.overflow_open = false;
            self.focus_restore =
                if self.return_focus.is_some() && self.focus_before_pointer_down.is_none() {
                    render::FocusRestore::ReturnFocus
                } else {
                    self.return_focus = None;
                    render::FocusRestore::None
                };
            self.focus_before_pointer_down = None;
            changed = true;
        }

        changed |= self.tick_auto_follow(terminal_rows, log_rows);
        if changed && self.terminal.dirty_visible {
            self.terminal.rebuild_visible();
        }
        if changed && self.logs.dirty_visible {
            self.logs.rebuild_visible();
        }
        changed
    }

    fn refresh_ports_if_due(&mut self) {
        if self.last_refresh.elapsed() >= REFRESH_PORTS_INTERVAL
            && !self
                .workbench
                .has_active_task_kind(TaskKind::RefreshPorts.as_str())
        {
            let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
            self.last_refresh = Instant::now();
        }
    }

    fn drain_stream_events(&mut self) -> (bool, bool, bool) {
        let mut changed = false;
        let mut terminal_rows = false;
        let mut log_rows = false;
        let mut serial_events = Vec::new();
        while let Some(event) = self.rx.try_recv() {
            serial_events.push(event);
        }
        while let Some(event) = self.tx.try_recv() {
            serial_events.push(event);
        }
        sort_serial_batch(&mut serial_events);
        for event in serial_events {
            if self.ingest_serial_event(event) {
                terminal_rows = true;
                changed = true;
            }
        }
        while let Some(event) = self.system_logs.try_recv() {
            if self.ingest_log_event(event) {
                log_rows = true;
                changed = true;
            }
        }
        (changed, terminal_rows, log_rows)
    }

    fn drain_ui_events(&mut self) -> bool {
        let mut changed = false;
        for closed in self.ui_events.drain_serial_disconnects(32) {
            match classify_closed_event(closed.reason.as_str(), self.serial.auto_reconnect) {
                ClosedEventAction::Reconnect => {
                    self.selected_port = Some(closed.port.clone());
                    self.reconnect = Some(ReconnectState {
                        port: closed.port.clone(),
                        next: Instant::now(),
                        attempts: 0,
                        display_tenths: 0,
                    });
                    self.status_message = format!("{} 设备丢失，正在准备自动重连", closed.port);
                }
                ClosedEventAction::ConnectFailed => {
                    // 首次连接失败不能当成“已连接后掉线”，否则会无意义地进入自动重连循环。
                    if self.pending_connect_port.as_deref() == Some(closed.port.as_str()) {
                        self.pending_connect_port = None;
                    }
                    self.status_message = format!("{} 连接失败，请查看系统日志", closed.port);
                }
                ClosedEventAction::DeviceLost => {
                    self.status_message = format!("{} 已断开（设备已拔出或链路失效）", closed.port);
                }
                ClosedEventAction::UserClose => {
                    self.status_message = format!("{} 已断开（用户关闭）", closed.port);
                }
            }
            changed = true;
        }
        for event in self.ui_events.drain_status(16) {
            let source = event.source.clone();
            if let Payload::Json(payload) = event.payload
                && let Some(message) = payload.get("message").and_then(|value| value.as_str())
            {
                self.notify(
                    &source,
                    notifications::StatusLevel::Info,
                    message.to_owned(),
                );
                changed = true;
            }
        }
        changed
    }

    fn tick_auto_follow(&mut self, _terminal_rows: bool, _log_rows: bool) -> bool {
        let mut changed = false;
        if self.dock.active_contains(PanelKind::Terminal) {
            let following = self.terminal.scroll.is_following_tail();
            if self.terminal.follow_paused_by_scroll {
                if following {
                    self.terminal.auto_follow = true;
                    self.terminal.follow_paused_by_scroll = false;
                    changed = true;
                }
            } else if self.terminal.auto_follow && !following {
                self.terminal.auto_follow = false;
                self.terminal.follow_paused_by_scroll = true;
                changed = true;
            }
        }
        if self.dock.active_contains(PanelKind::Logs) {
            let following = self.logs.scroll.is_following_tail();
            if self.logs.follow_paused_by_scroll {
                if following {
                    self.logs.auto_follow = true;
                    self.logs.follow_paused_by_scroll = false;
                    changed = true;
                }
            } else if self.logs.auto_follow && !following {
                self.logs.auto_follow = false;
                self.logs.follow_paused_by_scroll = true;
                changed = true;
            }
        }
        changed
    }

    fn sync_transport_view(&mut self) -> bool {
        let view = self.workbench.query_transport();
        let mut changed = false;
        if view != self.view {
            let was_connected = self.view.connected.clone();
            let connect_task_active = self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
                || self
                    .workbench
                    .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
            let was_connecting = self.view.connecting || connect_task_active;
            if view.connected != self.view.connected && view.connected.is_some() {
                self.serial.dtr = true;
                self.serial.rts = true;
            }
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
            }
            if view.connected.is_none() && was_connected.is_some() && self.reconnect.is_none() {
                self.status_message = "端口已断开".to_owned();
            } else if view.connected.is_none()
                && was_connecting
                && !view.connecting
                && !connect_task_active
            {
                let port = self.selected_port.as_deref().unwrap_or("端口");
                self.status_message = format!("{port} 连接失败，请查看系统日志");
            }
            self.view = view;
            changed = true;
        }
        if let Some(port) = self.pending_connect_port.clone() {
            if self.connected_port().is_some() {
                self.pending_connect_port = None;
                changed = true;
            } else if !self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
                && !self
                    .workbench
                    .has_active_task_kind(TaskKind::ConnectNetwork.as_str())
                && !self.view.connecting
                && !self
                    .selected_port
                    .as_deref()
                    .is_some_and(|name| self.is_network_port(name))
            {
                // 异步网络端口的失败由 closed(connect_failed) 事件确认；
                // 这里只处理同步串口打开失败，避免快速异步连接在视图刷新前误报。
                self.pending_connect_port = None;
                self.status_message = format!("{port} 连接失败，请查看系统日志");
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn persist(&self) {
        if self.window_state.layout_read_only {
            return;
        }
        let mut settings = self.settings.clone();
        settings.selected_port = self.selected_port.clone();
        settings.connection_mode = self.connection_mode;
        let state = layout::LayoutState {
            schema_version: layout::SCHEMA_VERSION,
            main_ratio: layout::DEFAULT_MAIN_RATIO,
            sender_visible: true,
            dock: self.dock.clone(),
            settings,
            window: self.window_state.geometry.clone(),
            read_only: false,
        };
        if let Err(error) = self.config_session.borrow_mut().save(&state) {
            eprintln!("保存 GPUI 布局失败：{error}");
        }
    }

    pub(crate) fn serial_settings(&self) -> SerialSettings {
        parse_serial_settings(
            &self.serial.baud_rate,
            &self.serial.data_bits,
            &self.serial.stop_bits,
            &self.serial.parity,
        )
    }

    pub(crate) fn port_is_open(&self, port_name: &str) -> bool {
        let Some(index) = self
            .view
            .open_ports
            .iter()
            .position(|name| name == port_name)
        else {
            return false;
        };
        self.view
            .statuses
            .get(index)
            .is_none_or(|status| status.open && !status.connecting)
    }

    pub(crate) fn connected_port(&self) -> Option<String> {
        self.view
            .connected
            .as_ref()
            .map(|port| port.as_str().to_owned())
            .filter(|port| self.port_is_open(port))
            .or_else(|| {
                self.view
                    .open_ports
                    .iter()
                    .find(|port| self.port_is_open(port))
                    .cloned()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tool_core::{Direction, Event, Payload};

    #[test]
    fn serial_batch_orders_by_timestamp_across_channels() {
        let tx = Event::with_timestamp(
            1_000,
            "transport.serial.default.tx",
            "serial:COM8",
            Direction::Tx,
            Payload::Bytes(b"N1 M114*38".to_vec()),
        );
        let rx = Event::with_timestamp(
            1_006,
            "transport.serial.default.rx",
            "serial:COM8",
            Direction::Rx,
            Payload::Bytes(b"ok\n".to_vec()),
        );
        let mut events = vec![rx.clone(), tx.clone()];
        sort_serial_batch(&mut events);
        assert_eq!(events, vec![tx, rx]);
    }

    #[test]
    fn serial_batch_breaks_same_millisecond_ties_by_bus_id() {
        let mut first = Event::with_timestamp(
            1_000,
            "transport.serial.default.tx",
            "serial:COM8",
            Direction::Tx,
            Payload::Bytes(b"N1\n".to_vec()),
        );
        first.id = 3;
        let mut second = Event::with_timestamp(
            1_000,
            "transport.serial.default.rx",
            "serial:COM8",
            Direction::Rx,
            Payload::Bytes(b"ok\n".to_vec()),
        );
        second.id = 4;
        let mut events = vec![second.clone(), first.clone()];
        sort_serial_batch(&mut events);
        assert_eq!(events, vec![first, second]);
    }
}
