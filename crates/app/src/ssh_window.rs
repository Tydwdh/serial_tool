//! Dedicated interactive SSH terminal window.
//!
//! SSH sessions live in their own native window rather than the serial dock:
//! keyboard events are forwarded directly to a local PTY running OpenSSH and
//! remote output is emulated with `vt100` (cursor addressing, alternate
//! screen, colors and scrollback) and drawn as a monospace cell grid.

use super::*;
use crate::ssh_terminal::{
    CELL_HEIGHT, CELL_WIDTH, GridRow, SshTerminal, TERMINAL_BG, TERMINAL_FONT_SIZE,
};
use gpui::{ScrollEvent, WeakEntity, point};
use tool_core::SshSerialConfig;
use tool_transport::{SshTerminalEvent, SshTerminalSession};

#[path = "ssh_window_sidebar.rs"]
mod sidebar;

struct SshProfileForm {
    name: Entity<TextInput>,
    host: Entity<TextInput>,
    port: Entity<TextInput>,
    username: Entity<TextInput>,
    password: Entity<TextInput>,
    key_path: Entity<TextInput>,
    remote_command: Entity<TextInput>,
}

pub(crate) struct SshTerminalWindow {
    main: WeakEntity<Showcase>,
    profiles: Vec<SshSerialConfig>,
    editing_profile: Option<usize>,
    active_profile: Option<usize>,
    active_label: String,
    form: SshProfileForm,
    sidebar_open: bool,
    terminal_focus: FocusHandle,
    terminal: SshTerminal,
    rows: Arc<Vec<GridRow>>,
    window_title: String,
    follow_tail: bool,
    session: Option<SshTerminalSession>,
    connected: bool,
    connecting: bool,
    connect_started: Option<Instant>,
    status: String,
    error: Option<String>,
    rx_bytes: u64,
    tx_bytes: u64,
}

impl SshTerminalWindow {
    fn new(
        window: &mut Window,
        main: WeakEntity<Showcase>,
        profiles: Vec<SshSerialConfig>,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = SshProfileForm {
            name: cx.new(|cx| TextInput::new("名称（可选）", "", cx).font_size(px(11.5))),
            host: cx.new(|cx| TextInput::new("主机名或 IP", "", cx).font_size(px(11.5))),
            port: cx.new(|cx| TextInput::new("22", "22", cx).mono().font_size(px(11.5))),
            username: cx.new(|cx| TextInput::new("用户名（可选）", "", cx).font_size(px(11.5))),
            password: cx.new(|cx| {
                TextInput::new("登录密码（保存在本机工作区配置）", "", cx)
                    .font_size(px(11.5))
                    .masked()
            }),
            key_path: cx.new(|cx| {
                TextInput::new("私钥路径（可选，如 ~/.ssh/id_ed25519）", "", cx).font_size(px(11.5))
            }),
            remote_command: cx.new(|cx| {
                TextInput::new("留空进入交互 Shell，或填 picocom / screen 命令", "", cx)
                    .font_size(px(11.5))
            }),
        };
        let terminal = SshTerminal::new(24, 80, false);
        let rows = terminal.grid();
        let mut this = Self {
            main,
            profiles,
            editing_profile: None,
            active_profile: None,
            active_label: String::new(),
            form,
            sidebar_open: true,
            terminal_focus: cx.focus_handle(),
            terminal,
            rows,
            window_title: "SSH 终端 - 硬件调试工作台".to_owned(),
            follow_tail: true,
            session: None,
            connected: false,
            connecting: false,
            connect_started: None,
            status: "选择已保存的 SSH 连接，或新建连接".to_owned(),
            error: None,
            rx_bytes: 0,
            tx_bytes: 0,
        };
        if !this.profiles.is_empty() {
            this.load_profile(0, window, cx);
        }
        Self::start_poll_loop(cx);
        this
    }

    fn start_poll_loop(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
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
        let events: Vec<SshTerminalEvent> = self
            .session
            .as_ref()
            .map(|session| std::iter::from_fn(|| session.try_event()).collect())
            .unwrap_or_default();
        let mut changed = false;
        for event in events {
            changed |= self.apply_session_event(event);
        }
        if self.connecting
            && self
                .connect_started
                .is_some_and(|started| started.elapsed() > Duration::from_secs(16))
        {
            self.session = None;
            self.connecting = false;
            self.error = Some("SSH 连接超时（16 秒）".to_owned());
            self.status = "SSH 连接超时".to_owned();
            self.append_terminal_line("[SSH] 连接超时，已停止本次尝试");
            changed = true;
        }
        changed
    }

    fn apply_session_event(&mut self, event: SshTerminalEvent) -> bool {
        match event {
            SshTerminalEvent::Connected => {
                if self.connected {
                    return false;
                }
                self.connected = true;
                self.connecting = false;
                self.error = None;
                self.status = format!("已连接 {}", self.active_label);
                self.terminal.refresh(true);
                self.sync_grid();
                true
            }
            SshTerminalEvent::Output(bytes) => {
                self.rx_bytes = self.rx_bytes.saturating_add(bytes.len() as u64);
                if !self.connected {
                    self.connected = true;
                    self.connecting = false;
                    self.error = None;
                    self.status = format!("已连接 {}", self.active_label);
                }
                if self.follow_tail {
                    self.terminal.set_scrollback(0, self.connected);
                }
                let response = self.terminal.process(&bytes, self.connected);
                if !response.is_empty()
                    && let Some(session) = self.session.as_ref()
                {
                    let _ = session.write(&response);
                }
                self.rows = self.terminal.grid();
                true
            }
            SshTerminalEvent::Closed { detail, success } => {
                self.session = None;
                self.connected = false;
                self.connecting = false;
                if success && self.error.is_none() {
                    self.status = "SSH 连接已关闭".to_owned();
                    self.append_terminal_line(&format!("[SSH] 连接已关闭（{detail}）"));
                } else {
                    let message = self
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("SSH 连接失败（{detail}）"));
                    self.error = Some(message.clone());
                    self.status = "SSH 连接失败".to_owned();
                    self.append_terminal_line(&format!("[SSH] {message}"));
                }
                self.terminal.refresh(false);
                self.sync_grid();
                true
            }
        }
    }

    fn append_terminal_line(&mut self, line: &str) {
        let _ = self
            .terminal
            .process(format!("\r\n{line}\r\n").as_bytes(), self.connected);
        self.sync_grid();
    }

    fn sync_grid(&mut self) {
        if self.follow_tail {
            self.terminal.set_scrollback(0, self.connected);
        }
        self.rows = self.terminal.grid();
    }

    fn connect_from_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (config, profile_index) = match self.build_form_config(cx) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.clone());
                self.status = error;
                cx.notify();
                return;
            }
        };
        if let Some(index) = profile_index {
            self.profiles[index] = config.clone();
        } else {
            self.profiles.push(config.clone());
            self.editing_profile = Some(self.profiles.len() - 1);
        }
        self.sync_profiles(cx);
        self.session = None;
        self.connected = false;
        self.terminal.reset(false);
        self.rows = self.terminal.grid();
        self.rx_bytes = 0;
        self.tx_bytes = 0;
        self.error = None;
        self.follow_tail = true;
        self.status = format!("正在连接 {}…", config.target());
        self.active_label = if config.display_name() == config.target() {
            config.target()
        } else {
            format!("{} · {}", config.display_name(), config.target())
        };
        self.active_profile = profile_index.or(Some(self.profiles.len() - 1));
        match SshTerminalSession::spawn(&config, self.terminal.rows(), self.terminal.cols()) {
            Ok(session) => {
                self.session = Some(session);
                self.connecting = true;
                self.connect_started = Some(Instant::now());
                self.sidebar_open = false;
                window.focus(&self.terminal_focus, cx);
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.status = "SSH 启动失败".to_owned();
                self.append_terminal_line(&format!("[SSH] {error}"));
            }
        }
        cx.notify();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.connected = false;
        self.connecting = false;
        if self.session.take().is_some() {
            self.append_terminal_line("[SSH] 已断开连接");
        }
        self.connect_started = None;
        self.error = None;
        self.status = "已断开连接".to_owned();
        self.sidebar_open = true;
        self.terminal.refresh(false);
        self.sync_grid();
        cx.notify();
    }

    fn copy_all(&mut self, cx: &mut Context<Self>) {
        let text = self.terminal.plain_text();
        if text.trim().is_empty() {
            self.status = "终端暂无可复制的输出".to_owned();
        } else {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.status = "已复制终端内容".to_owned();
        }
        cx.notify();
    }

    fn clear_screen(&mut self, cx: &mut Context<Self>) {
        self.terminal.reset(self.connected);
        self.follow_tail = true;
        self.rows = self.terminal.grid();
        self.status = "已清空终端显示".to_owned();
        cx.notify();
    }

    fn terminal_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("x")
        {
            cx.stop_propagation();
            self.disconnect(cx);
            return;
        }
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("c")
        {
            cx.stop_propagation();
            self.copy_all(cx);
            return;
        }
        if !self.connected {
            return;
        }
        let Some(bytes) = terminal_interactive::interactive_key_bytes(event) else {
            return;
        };
        let bytes = if self.terminal.application_cursor() {
            application_cursor_sequence(&keystroke.key, bytes)
        } else {
            bytes
        };
        if let Some(session) = self.session.as_ref() {
            match session.write(&bytes) {
                Ok(()) => {}
                Err(error) => {
                    self.error = Some(error.clone());
                    self.status = error.clone();
                    self.append_terminal_line(&format!("[SSH] {error}"));
                    cx.notify();
                }
            }
        }
        self.tx_bytes = self.tx_bytes.saturating_add(bytes.len() as u64);
        cx.stop_propagation();
    }

    fn sync_terminal_size(&mut self, window: &Window) {
        let viewport = window.viewport_size();
        let sidebar_width = if self.sidebar_open { 304.0 } else { 0.0 };
        let cols = (((viewport.width.as_f32() - sidebar_width) / CELL_WIDTH).floor() as i64)
            .clamp(20, 400) as u16;
        let rows =
            (((viewport.height.as_f32() - 73.0) / CELL_HEIGHT).floor() as i64).clamp(4, 200) as u16;
        if rows == self.terminal.rows() && cols == self.terminal.cols() {
            return;
        }
        self.terminal.resize(rows, cols, self.connected);
        if let Some(session) = self.session.as_mut() {
            let _ = session.resize(rows, cols);
        }
        self.rows = self.terminal.grid();
    }

    fn handle_terminal_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(CELL_HEIGHT)).y.as_f32();
        if delta.abs() < 0.2 {
            return;
        }
        let lines = ((delta.abs() / CELL_HEIGHT).ceil() as usize).max(1);
        if delta > 0.0 {
            self.follow_tail = false;
            let current = self.terminal.scrollback();
            self.terminal
                .set_scrollback(current + lines, self.connected);
        } else {
            let current = self.terminal.scrollback();
            let offset = self
                .terminal
                .set_scrollback(current.saturating_sub(lines), self.connected);
            if offset == 0 {
                self.follow_tail = true;
            }
        }
        self.rows = self.terminal.grid();
        cx.notify();
    }

    fn render_terminal(&self, cx: &mut Context<Self>) -> Div {
        let empty = self.terminal.plain_text().trim().is_empty();
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .bg(tool_ui::theme::c(TERMINAL_BG))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .children(self.rows.iter().map(Self::render_grid_row)),
            )
            .when(empty && self.connecting, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .px(px(14.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                                .border_1()
                                .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
                                .text_size(px(11.5))
                                .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_SECONDARY))
                                .child(format!("正在连接 {}…", self.active_label)),
                        ),
                )
            })
            .when(empty && !self.connecting && !self.connected, |el| {
                el.child(self.render_terminal_welcome(cx))
            })
    }

    fn render_grid_row(row: &GridRow) -> Div {
        div()
            .flex()
            .items_center()
            .h(px(CELL_HEIGHT))
            .flex_shrink_0()
            .overflow_hidden()
            .children(row.runs.iter().map(|run| {
                let mut cell = div()
                    .flex_none()
                    .w(px(run.width_px()))
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(TERMINAL_FONT_SIZE))
                    .text_color(tool_ui::theme::c(run.fg))
                    .whitespace_nowrap();
                if let Some(background) = run.bg {
                    cell = cell.bg(tool_ui::theme::c(background));
                }
                if run.bold {
                    cell = cell.font_weight(FontWeight::BOLD);
                }
                if run.italic {
                    cell = cell.italic();
                }
                if run.underline {
                    cell = cell.underline();
                }
                cell.child(run.text.clone())
            }))
    }

    fn render_terminal_welcome(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(icon(
                icons::TERMINAL,
                38.0,
                tool_ui::theme::accent_with_alpha(0.75),
            ))
            .child(
                div()
                    .text_size(px(14.))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                    .child("SSH 交互终端"),
            )
            .child(
                div()
                    .max_w(px(420.))
                    .text_center()
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                    .child("选择左侧已保存的 SSH 连接或填写主机后连接；连接成功后直接键入即可向远端发送按键。"),
            )
            .when(!self.sidebar_open, |el| {
                el.child(ghost_button(
                    "ssh-welcome-open-list",
                    Some(icons::TERMINAL),
                    "显示连接列表",
                    cx.listener(|this, _, _, cx| {
                        this.sidebar_open = true;
                        cx.notify();
                    }),
                ))
            })
    }

    fn render_top_bar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(46.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .child(ghost_button(
                "ssh-sidebar-toggle",
                Some(icons::TERMINAL),
                if self.sidebar_open {
                    "收起列表"
                } else {
                    "连接列表"
                },
                cx.listener(|this, _, _, cx| {
                    this.sidebar_open = !this.sidebar_open;
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .text_size(px(13.))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                    .child("SSH 终端"),
            )
            .when(!self.active_label.is_empty(), |el| {
                el.child(self.render_connection_chip())
            })
            .child(div().flex_1())
            .child(self.render_top_bar_actions(cx))
    }

    fn render_connection_chip(&self) -> Div {
        let state_dot = if self.connected {
            tool_ui::theme::GREEN
        } else if self.connecting {
            tool_ui::theme::AMBER
        } else if self.error.is_some() {
            tool_ui::theme::RED
        } else {
            tool_ui::theme::TEXT_FAINT
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(tool_ui::theme::c(state_dot)),
            )
            .child(
                div()
                    .max_w(px(300.))
                    .truncate()
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_SECONDARY))
                    .child(self.active_label.clone()),
            )
    }

    fn render_top_bar_actions(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(chip(
                "ssh-follow-tail",
                "跟随末尾",
                self.follow_tail,
                cx.listener(|this, _, _, cx| {
                    this.follow_tail = !this.follow_tail;
                    if this.follow_tail {
                        this.terminal.set_scrollback(0, this.connected);
                        this.sync_grid();
                    }
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "ssh-copy-all",
                Some(icons::COPY),
                "复制",
                cx.listener(|this, _, _, cx| this.copy_all(cx)),
            ))
            .child(ghost_button(
                "ssh-clear-screen",
                Some(icons::TRASH),
                "清空",
                cx.listener(|this, _, _, cx| this.clear_screen(cx)),
            ))
            .when(self.connected || self.connecting, |el| {
                el.child(ghost_button(
                    "ssh-window-disconnect",
                    Some(icons::CLOSE),
                    "断开",
                    cx.listener(|this, _, _, cx| this.disconnect(cx)),
                ))
            })
    }

    fn render_status_bar(&self) -> Div {
        let (dot, text) = if self.connected {
            (
                tool_ui::theme::GREEN,
                format!("已连接 {}", self.active_label),
            )
        } else if self.connecting {
            (
                tool_ui::theme::AMBER,
                format!("正在连接 {}", self.active_label),
            )
        } else if let Some(error) = &self.error {
            (tool_ui::theme::RED, error.clone())
        } else {
            (tool_ui::theme::TEXT_FAINT, self.status.clone())
        };
        div()
            .h(px(27.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .flex_shrink_0()
            .border_t(px(1.))
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .text_size(px(10.5))
            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
            .child(div().size(px(6.)).rounded_full().bg(tool_ui::theme::c(dot)))
            .child(div().flex_1().min_w(px(0.)).truncate().child(text))
            .child(
                div()
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                    .child(format!(
                        "RX {} · TX {}",
                        format_bytes(self.rx_bytes),
                        format_bytes(self.tx_bytes)
                    )),
            )
            .when(self.connected, |el| {
                el.child(
                    div()
                        .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                        .child("Ctrl+Shift+X 断开"),
                )
            })
    }
}

fn application_cursor_sequence(key: &str, normal: Vec<u8>) -> Vec<u8> {
    match key {
        "up" => b"\x1bOA".to_vec(),
        "down" => b"\x1bOB".to_vec(),
        "right" => b"\x1bOC".to_vec(),
        "left" => b"\x1bOD".to_vec(),
        "home" => b"\x1bOH".to_vec(),
        "end" => b"\x1bOF".to_vec(),
        _ => normal,
    }
}

impl Render for SshTerminalWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let remote_title = self.terminal.title();
        let lower = remote_title.to_ascii_lowercase();
        let usable_remote_title = !remote_title.is_empty()
            && !lower.contains("ssh.exe")
            && !lower.contains("openssh")
            && !lower.ends_with(".exe");
        let window_title = if usable_remote_title {
            format!("{remote_title} - SSH 终端")
        } else {
            "SSH 终端 - 硬件调试工作台".to_owned()
        };
        if window_title != self.window_title {
            self.window_title = window_title.clone();
            window.set_window_title(&window_title);
        }
        self.sync_terminal_size(window);
        div()
            .id("ssh-terminal-window")
            .size_full()
            .flex()
            .flex_col()
            .bg(tool_ui::theme::c(tool_ui::theme::BG_APP))
            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
            .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
            .child(self.render_top_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .when(self.sidebar_open, |el| el.child(self.render_sidebar(cx)))
                    .child(
                        div()
                            .id("ssh-terminal-surface")
                            .track_focus(&self.terminal_focus)
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .overflow_hidden()
                            .cursor_text()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    window.focus(&this.terminal_focus, cx);
                                }),
                            )
                            .on_key_down(cx.listener(Self::terminal_key_down))
                            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                                this.handle_terminal_scroll(event, cx);
                            }))
                            .child(self.render_terminal(cx)),
                    ),
            )
            .child(self.render_status_bar())
    }
}

impl Showcase {
    pub(crate) fn open_ssh_window(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let profiles = self.settings.ssh_ports.clone();
        let main = cx.weak_entity();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(160.), px(90.)),
                size(px(920.), px(620.)),
            ))),
            window_min_size: Some(size(px(620.), px(400.))),
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from("SSH 终端 - 硬件调试工作台")),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            app_id: Some("hardware-workbench-ssh".to_owned()),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| SshTerminalWindow::new(window, main, profiles, cx))
        })
        .detach_and_log_err(cx);
    }
}
