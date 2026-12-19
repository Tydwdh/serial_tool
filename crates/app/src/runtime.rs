use super::*;

struct InitialInputs {
    sender: Entity<TextInput>,
    sender_history_search: Entity<TextInput>,
    term_search: Entity<TextInput>,
    log_search: Entity<TextInput>,
    proxy: Entity<TextInput>,
    periodic: Entity<TextInput>,
    net_host: Entity<TextInput>,
    net_port: Entity<TextInput>,
    net_key: Entity<TextInput>,
}

struct WorkbenchHandles {
    workbench: Workbench,
    bus: DataBus,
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

impl Showcase {
    pub(crate) fn new(
        window: &mut Window,
        saved: layout::LayoutState,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = saved.settings.clone();
        let config = Self::application_config(&settings);
        let (handles, status_message) = Self::start_workbench(&settings, config);
        let serial = SerialUi {
            baud_rate: settings.baud_rate.clone(),
            data_bits: settings.data_bits.clone(),
            stop_bits: settings.stop_bits.clone(),
            parity: settings.parity.clone(),
            auto_reconnect: settings.auto_reconnect,
            dtr: false,
            rts: false,
        };
        let inputs = Self::create_initial_inputs(cx, &settings);
        let sender_focus = inputs.sender.focus_handle(cx);
        let sender_input = inputs.sender.clone();
        let history_search = inputs.sender_history_search.clone();
        let mut state =
            Self::assemble_state(saved, settings, handles, serial, inputs, status_message);
        state.terminal.focus = Some(cx.focus_handle());
        state.logs.focus = Some(cx.focus_handle());
        state._subscriptions = vec![
            cx.on_focus(&sender_focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&sender_focus, window, |_, _, cx| cx.notify()),
            cx.observe(&history_search, |this, _, cx| {
                this.sender_history_scroll = 0;
                cx.notify();
            }),
            cx.observe(&sender_input, |this, _, cx| {
                if this.sender_error.take().is_some() {
                    cx.notify();
                }
            }),
        ];
        state.window_state.geometry =
            layout::WindowGeometry::from_window_bounds(window.window_bounds());
        state
            ._subscriptions
            .push(cx.observe_window_bounds(window, |this, window, _| {
                if let Some(geometry) =
                    layout::WindowGeometry::from_window_bounds(window.window_bounds())
                    && this.window_state.geometry.as_ref() != Some(&geometry)
                {
                    this.window_state.geometry = Some(geometry);
                    this.window_state.dirty = true;
                }
            }));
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
    ) -> (WorkbenchHandles, String) {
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

        let handles = WorkbenchHandles {
            workbench,
            bus,
            rx,
            tx,
            system_logs,
            ui_events,
            view,
        };
        (handles, status_message)
    }

    fn create_initial_inputs(cx: &mut Context<Self>, settings: &AppSettings) -> InitialInputs {
        let sender = cx.new(|cx| {
            TextInput::new("输入指令（Enter 换行，Ctrl+Enter 发送）", "", cx)
                .mono()
                .font_size(px(12.))
                .multiline()
                .max_lines(usize::MAX)
        });
        let sender_history_search =
            cx.new(|cx| TextInput::new("搜索发送历史", "", cx).font_size(px(13.)));
        let term_search =
            cx.new(|cx| TextInput::new("搜索时间 / 端口 / 内容 / HEX", "", cx).font_size(px(11.5)));
        let log_search =
            cx.new(|cx| TextInput::new("搜索时间 / 来源 / 消息", "", cx).font_size(px(11.5)));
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
        let net_host =
            cx.new(|cx| TextInput::new("主机，如 192.168.1.20", "", cx).font_size(px(11.5)));
        let net_port = cx.new(|cx| {
            TextInput::new("端口", "7125", cx)
                .mono()
                .font_size(px(11.5))
        });
        let net_key = cx.new(|cx| TextInput::new("API Key（可选）", "", cx).font_size(px(11.5)));
        InitialInputs {
            sender,
            sender_history_search,
            term_search,
            log_search,
            proxy,
            periodic,
            net_host,
            net_port,
            net_key,
        }
    }

    fn sender_state(input: Entity<TextInput>, settings: &AppSettings) -> SenderState {
        SenderState {
            input,
            hex_mode: settings.sender_hex,
            line_ending: settings.line_ending,
            periodic_enabled: false,
            periodic_count: 0,
            periodic_next: None,
            show_history: false,
            last_submit_count: 0,
        }
    }

    fn assemble_state(
        saved: layout::LayoutState,
        settings: AppSettings,
        handles: WorkbenchHandles,
        serial: SerialUi,
        inputs: InitialInputs,
        status_message: String,
    ) -> Self {
        let (workbench, bus, rx, tx, system_logs, ui_events, view) = handles.into_parts();
        let dynamic = dynamic::DynamicPanels::new(&bus);
        let ((export_tx, export_rx), (file_dialog_tx, file_dialog_rx)) = Self::dialog_channels();
        let (sender, terminal, logs) = Self::initial_panels(&settings, inputs.sender);
        Self {
            workbench,
            _bus: bus,
            rx,
            tx,
            system_logs,
            ui_events,
            view,
            selected_port: settings.selected_port.clone(),
            serial,
            serial_lines: HashMap::new(),
            settings: settings.clone(),
            sender,
            sender_history_search: inputs.sender_history_search,
            sender_history_scroll: 0,
            sender_history_clear_armed: false,
            sender_history_closed_at: None,
            _subscriptions: Vec::new(),
            terminal,
            logs,
            term_search: inputs.term_search,
            log_search: inputs.log_search,
            proxy_input: inputs.proxy,
            periodic_input: inputs.periodic,
            net_host_input: inputs.net_host,
            net_port_input: inputs.net_port,
            net_key_input: inputs.net_key,
            plugin_setting_inputs: HashMap::new(),
            plugin_setting_input_cache: HashMap::new(),
            plugin_confirm_uninstall: None,
            started: Instant::now(),
            last_refresh: Instant::now(),
            rx_bytes: 0,
            tx_bytes: 0,
            status_message,
            sender_error: None,
            main_ratio: saved.main_ratio,
            sender_visible: saved.sender_visible,
            window_state: WindowUiState::new(saved.window),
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
            port_menu_open: false,
            port_menu_closed_at: None,
            port_pill_bounds: Rc::new(RefCell::new(None)),
            top_param_menu: None,
            top_param_closed_at: None,
            top_param_bounds: Rc::new(RefCell::new(HashMap::new())),
            contribution_states: HashMap::new(),
            reconnect: None,
            pending_connect_port: None,
            pending_plugin_reloads: HashSet::new(),
            plugin_restore_attempted: HashSet::new(),
            force_close_confirm: None,
            export_tx,
            export_rx,
            dynamic,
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
        changed |= self.tick_plugins(cx);
        changed |= self.tick_dynamic(cx);
        changed |= self.poll_file_dialogs();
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
        changed |= self.tick_force_close_confirm();
        let idle_rows = self.flush_idle_serial_lines();
        changed |= idle_rows;
        terminal_rows |= idle_rows;
        changed |= self.sync_transport_view();
        changed |= self.tick_reconnect();

        if terminal_rows
            && self.terminal.auto_follow
            && self.dock.active_contains(PanelKind::Terminal)
        {
            self.terminal.scroll.scroll_to_bottom();
            changed = true;
        }
        if log_rows && self.logs.auto_follow && self.dock.active_contains(PanelKind::Logs) {
            self.logs.scroll.scroll_to_bottom();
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
        while let Some(event) = self.rx.try_recv() {
            if self.ingest_serial_event(event) {
                terminal_rows = true;
                changed = true;
            }
        }
        while let Some(event) = self.tx.try_recv() {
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
            let device_lost = closed.reason.as_str() == "device_lost";
            let connect_failed = closed.reason.as_str() == "connect_failed";
            let was_open = self.port_is_open(&closed.port);
            if device_lost && was_open && self.serial.auto_reconnect {
                self.selected_port = Some(closed.port.clone());
                self.reconnect = Some(ReconnectState {
                    port: closed.port.clone(),
                    next: Instant::now(),
                    attempts: 0,
                    display_tenths: 0,
                });
                self.status_message = format!("{} 设备丢失，正在准备自动重连", closed.port);
            } else if connect_failed || (device_lost && !was_open) {
                // 首次连接失败不能当成“已连接后掉线”，否则会无意义地进入自动重连循环。
                self.status_message = format!("{} 连接失败，请查看系统日志", closed.port);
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
        changed
    }

    fn sync_transport_view(&mut self) -> bool {
        let view = self.workbench.query_transport();
        let mut changed = false;
        if view != self.view {
            let was_connected = self.view.connected.clone();
            let was_connecting = self.view.connecting
                || self
                    .workbench
                    .has_active_task_kind(TaskKind::ConnectSerial.as_str())
                || self
                    .workbench
                    .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
            if view.connected != self.view.connected {
                self.serial.dtr = false;
                self.serial.rts = false;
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
            } else if was_connected.is_some() {
                self.status_message = "端口已断开".to_owned();
            } else if was_connecting && !view.connecting {
                self.status_message = "连接失败，请查看日志".to_owned();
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
            {
                self.pending_connect_port = None;
                self.status_message = format!("连接失败，请查看日志（{port}）");
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn tick_dynamic(&mut self, cx: &mut Context<Self>) -> bool {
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

    pub(crate) fn poll_file_dialogs(&mut self) -> bool {
        let mut changed = false;
        if let Ok(result) = self.file_dialog.rx.try_recv() {
            self.file_dialog.active = false;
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
        if !self.file_dialog.active
            && let Some(event) = self.ui_events.try_file_browse()
            && let Payload::Json(value) = event.payload
        {
            self.spawn_file_dialog(&value);
        }
        changed
    }

    pub(crate) fn spawn_file_dialog(&mut self, value: &serde_json::Value) {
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
        let tx = self.file_dialog.tx.clone();
        self.file_dialog.active = true;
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

    pub(crate) fn persist(&self) {
        let mut settings = self.settings.clone();
        settings.selected_port = self.selected_port.clone();
        let state = layout::LayoutState {
            main_ratio: self.main_ratio,
            sender_visible: self.sender_visible,
            dock: self.dock.clone(),
            settings,
            window: self.window_state.geometry.clone(),
        };
        if let Err(error) = layout::save_layout(&layout::layout_path(), &state) {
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

    pub(crate) fn is_network_port(&self, name: &str) -> bool {
        self.view
            .ports
            .iter()
            .any(|port| port.label == name && port.kind == tool_platform::PortKind::Network)
    }

    pub(crate) fn active_port_is_network(&self) -> bool {
        self.connected_port()
            .or_else(|| self.selected_port.clone())
            .is_some_and(|name| self.is_network_port(&name))
    }

    pub(crate) fn selected_or_first_port(&self) -> Option<String> {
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

    pub(crate) fn connect_port(&mut self, port_name: String) {
        if self
            .workbench
            .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str())
        {
            self.status_message = "正在连接，请稍候…".to_owned();
            return;
        }
        if let Some(previous) = self.reconnect.take() {
            let _ = self.workbench.dispatch(AppCommand::CancelReconnect {
                port: PortId::new(previous.port),
            });
        }
        self.selected_port = Some(port_name.clone());
        let settings = self.serial_settings();
        let _ = self
            .workbench
            .dispatch(AppCommand::SetSerialSettings { settings });
        match self.workbench.dispatch(AppCommand::Connect {
            port: PortId::new(port_name.clone()),
            settings,
        }) {
            Ok(_) => {
                self.pending_connect_port = Some(port_name.clone());
                self.status_message = format!("正在连接 {port_name}…");
            }
            Err(error) => {
                self.pending_connect_port = None;
                self.status_message = error.to_string();
            }
        }
    }

    pub(crate) fn disconnect_current(&mut self) {
        self.reconnect = None;
        self.pending_connect_port = None;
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

    pub(crate) fn apply_serial_settings(&mut self) {
        let settings = self.serial_settings();
        if let Err(error) = self
            .workbench
            .dispatch(AppCommand::SetSerialSettings { settings })
        {
            self.status_message = error.to_string();
        }
    }
}

impl WorkbenchHandles {
    fn into_parts(
        self,
    ) -> (
        Workbench,
        DataBus,
        Subscription,
        Subscription,
        Subscription,
        tool_application::UiEventSubscriptions,
        tool_application::TransportView,
    ) {
        (
            self.workbench,
            self.bus,
            self.rx,
            self.tx,
            self.system_logs,
            self.ui_events,
            self.view,
        )
    }
}
