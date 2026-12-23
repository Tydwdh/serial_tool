//! Dockable interactive SSH terminal panel.
//!
//! Keyboard events are forwarded to a local PTY running OpenSSH and remote
//! output is emulated with `vt100` (cursor addressing, alternate screen,
//! colors and scrollback), drawn as a monospace cell grid. The panel is a
//! first-class dock panel so it can tab, split, reorder and persist with the
//! rest of the workspace.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Context, Div, Entity, FocusHandle, Focusable, FontWeight, IntoElement,
    MouseButton, ParentElement, Pixels, Render, ScrollEvent, Styled, WeakEntity, Window, canvas,
    div, point, prelude::*, px, size,
};
use tool_core::{SshSerialConfig, SshTransport};
use tool_transport::{SshTerminalEvent, SshTerminalSession};
use tool_ui::TextInput;

use crate::WorkbenchApp;
use crate::config::ConnectionMode;
use crate::runtime::wake::WakeSignal;
use crate::ssh::terminal::{CELL_WIDTH, GridRow, SshTerminal, TERMINAL_BG, TERMINAL_FONT_SIZE};

mod console;
mod input;
mod search;
mod sidebar;

#[derive(Clone, Copy)]
struct TerminalSelectionState {
    anchor: (u16, u16),
    focus: (u16, u16),
    dragging: bool,
}

struct SshProfileForm {
    transport: SshTransport,
    name: Entity<TextInput>,
    host: Entity<TextInput>,
    port: Entity<TextInput>,
    username: Entity<TextInput>,
    password: Entity<TextInput>,
    key_path: Entity<TextInput>,
    remote_command: Entity<TextInput>,
    serial_port: Entity<TextInput>,
    serial_baud_rate: Entity<TextInput>,
}

#[derive(Clone)]
pub(crate) struct SshConnectionSummary {
    pub connected: bool,
    pub connecting: bool,
    pub label: String,
    pub error: Option<String>,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rows: u16,
    pub cols: u16,
    pub serial_console: bool,
}

pub(crate) struct SshTerminalPanel {
    main: WeakEntity<WorkbenchApp>,
    profiles: Vec<SshSerialConfig>,
    editing_profile: Option<usize>,
    active_profile: Option<usize>,
    active_label: String,
    active_serial_console: bool,
    form: SshProfileForm,
    password_visible: bool,
    sidebar_open: bool,
    terminal_focus: FocusHandle,
    terminal: SshTerminal,
    rows: Arc<Vec<GridRow>>,
    cell_width: f32,
    font_size: f32,
    grid_bounds: Rc<Cell<Bounds<Pixels>>>,
    selection: Option<TerminalSelectionState>,
    search: search::SshSearchState,
    scrollbar_dragging: bool,
    confirm_delete: Option<Instant>,
    interactive_shell: bool,
    follow_tail: bool,
    session: Option<SshTerminalSession>,
    connected: bool,
    connecting: bool,
    connect_started: Option<Instant>,
    status: String,
    error: Option<String>,
    rx_bytes: u64,
    tx_bytes: u64,
    defer_parent_updates: bool,
    pending_status: Option<String>,
    pending_mode_ssh: bool,
    pending_profiles: Option<Vec<SshSerialConfig>>,
    wake: WakeSignal,
    scheduled_wake_deadline: Cell<Option<Instant>>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl Drop for SshTerminalPanel {
    fn drop(&mut self) {
        self.wake.notify();
    }
}

impl SshTerminalPanel {
    pub(crate) fn new(
        main: WeakEntity<WorkbenchApp>,
        profiles: Vec<SshSerialConfig>,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = SshProfileForm::new(cx);
        let terminal = SshTerminal::new(24, 80, false);
        let rows = terminal.grid();
        let search = search::SshSearchState::new(cx);
        let wake = WakeSignal::new();
        let subscriptions = vec![cx.observe(search.input_entity(), |this, _, cx| {
            this.wake.notify();
            cx.notify();
        })];
        let mut this = Self {
            main,
            profiles,
            editing_profile: None,
            active_profile: None,
            active_label: String::new(),
            active_serial_console: false,
            form,
            password_visible: false,
            sidebar_open: true,
            terminal_focus: cx.focus_handle(),
            terminal,
            rows,
            cell_width: CELL_WIDTH,
            font_size: TERMINAL_FONT_SIZE,
            grid_bounds: Rc::new(Cell::new(Bounds::new(
                point(px(0.), px(0.)),
                size(px(0.), px(0.)),
            ))),
            selection: None,
            search,
            scrollbar_dragging: false,
            confirm_delete: None,
            interactive_shell: true,
            follow_tail: true,
            session: None,
            connected: false,
            connecting: false,
            connect_started: None,
            status: "选择已保存的 SSH 连接，或新建连接".to_owned(),
            error: None,
            rx_bytes: 0,
            tx_bytes: 0,
            defer_parent_updates: false,
            pending_status: None,
            pending_mode_ssh: false,
            pending_profiles: None,
            wake,
            scheduled_wake_deadline: Cell::new(None),
            _subscriptions: subscriptions,
        };
        if !this.profiles.is_empty() {
            this.load_profile(0, cx);
        }
        Self::start_poll_loop(cx);
        this
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let events: Vec<SshTerminalEvent> = self
            .session
            .as_ref()
            .map(|session| std::iter::from_fn(|| session.try_event()).collect())
            .unwrap_or_default();
        let mut changed = false;
        for event in events {
            changed |= self.apply_session_event(event, cx);
        }
        changed |= self.sync_search(cx);
        if self
            .confirm_delete
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(3))
        {
            self.confirm_delete = None;
            changed = true;
        }
        if self.connecting
            && self
                .connect_started
                .is_some_and(|started| started.elapsed() > Duration::from_secs(16))
        {
            self.session = None;
            self.connecting = false;
            let prefix = if self.active_serial_console {
                "串口控制台"
            } else {
                "SSH"
            };
            self.error = Some(format!("{prefix}连接超时（16 秒）"));
            self.status = format!("{prefix}连接超时");
            self.sidebar_open = true;
            self.append_terminal_line(&format!("[{prefix}] 连接超时，已停止本次尝试"));
            changed = true;
        }
        changed
    }

    fn apply_session_event(&mut self, event: SshTerminalEvent, cx: &mut Context<Self>) -> bool {
        match event {
            SshTerminalEvent::Connected => {
                if self.connected || self.interactive_shell {
                    return false;
                }
                self.mark_ssh_connected(cx);
                true
            }
            SshTerminalEvent::Output(bytes) => {
                self.rx_bytes = self.rx_bytes.saturating_add(bytes.len() as u64);
                self.selection = None;
                self.terminal.clear_selection();
                if !self.connected && !self.interactive_shell {
                    self.mark_ssh_connected(cx);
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
                if !self.connected
                    && self.interactive_shell
                    && !self.terminal.plain_text().trim().is_empty()
                {
                    self.mark_ssh_connected(cx);
                }
                self.rows = self.terminal.grid();
                true
            }
            SshTerminalEvent::Closed { detail, success } => {
                self.session = None;
                self.connected = false;
                self.connecting = false;
                let prefix = if self.active_serial_console {
                    "串口控制台"
                } else {
                    "SSH"
                };
                if success && self.error.is_none() {
                    self.report_status(format!("{prefix}连接已关闭"), cx);
                    self.append_terminal_line(&format!("[{prefix}] 连接已关闭（{detail}）"));
                } else {
                    let message = self
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("{prefix}连接失败（{detail}）"));
                    self.error = Some(message.clone());
                    self.sidebar_open = true;
                    self.report_status(format!("{prefix}连接失败：{message}"), cx);
                    self.append_terminal_line(&format!("[{prefix}] {message}"));
                }
                self.terminal.refresh(false);
                self.sync_grid();
                true
            }
        }
    }

    fn mark_ssh_connected(&mut self, cx: &mut Context<Self>) {
        self.connected = true;
        self.connecting = false;
        self.error = None;
        let prefix = if self.active_serial_console {
            "串口控制台"
        } else {
            "SSH"
        };
        self.report_status(format!("已连接{prefix} {}", self.active_label), cx);
        self.terminal.refresh(true);
        self.sync_grid();
    }

    fn report_status(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        let message = message.into();
        self.status = message.clone();
        if self.defer_parent_updates {
            self.pending_status = Some(message);
            return;
        }
        self.main
            .update(cx, |main, cx| {
                main.status_message = message;
                cx.notify();
            })
            .ok();
    }

    fn publish_mode(&mut self, cx: &mut Context<Self>) {
        if self.defer_parent_updates {
            self.pending_mode_ssh = true;
            return;
        }
        let selected = self.selected_profile_name();
        self.main
            .update(cx, |main, cx| {
                main.prepare_ssh_mode();
                let changed = main.connection_mode != ConnectionMode::Ssh
                    || main.settings.connection_mode != ConnectionMode::Ssh
                    || main.settings.selected_ssh_profile != selected;
                main.connection_mode = ConnectionMode::Ssh;
                main.settings.connection_mode = ConnectionMode::Ssh;
                main.settings.selected_ssh_profile = selected;
                if changed {
                    main.persist();
                }
                cx.notify();
            })
            .ok();
    }

    pub(crate) fn take_deferred_updates(
        &mut self,
    ) -> (Option<String>, bool, Option<Vec<SshSerialConfig>>) {
        (
            self.pending_status.take(),
            std::mem::take(&mut self.pending_mode_ssh),
            self.pending_profiles.take(),
        )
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

    pub(crate) fn connect_from_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.defer_parent_updates = true;
        self.connect_inner(window, cx);
        self.defer_parent_updates = false;
    }

    fn connect_inner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_password_visibility(cx);
        let (config, profile_index) = match self.build_form_config(cx) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.clone());
                self.sidebar_open = true;
                self.focus_form_error(&error, window, cx);
                self.report_status(format!("SSH 配置无效：{error}"), cx);
                cx.notify();
                return;
            }
        };
        self.publish_mode(cx);
        if let Some(index) = profile_index {
            self.profiles[index] = config.clone();
        } else {
            self.profiles.push(config.clone());
            self.editing_profile = Some(self.profiles.len() - 1);
        }
        self.sync_profiles(cx);
        self.session = None;
        self.connected = false;
        self.reset_terminal_display(false, true);
        self.rx_bytes = 0;
        self.tx_bytes = 0;
        self.error = None;
        self.active_label = if config.display_name() == config.target() {
            config.target()
        } else {
            format!("{} · {}", config.display_name(), config.target())
        };
        self.active_serial_console = config.is_serial();
        if self.active_serial_console {
            self.report_status(format!("正在打开串口控制台 {}…", config.target()), cx);
        } else {
            self.report_status(format!("正在连接 SSH {}…", config.target()), cx);
        }
        self.active_profile = profile_index.or(Some(self.profiles.len() - 1));
        self.interactive_shell =
            !self.active_serial_console && config.remote_command.trim().is_empty();
        match SshTerminalSession::spawn_with_wake(
            &config,
            self.terminal.rows(),
            self.terminal.cols(),
            Some(self.wake.hook()),
        ) {
            Ok(session) => {
                self.session = Some(session);
                self.connecting = true;
                self.connect_started = Some(Instant::now());
                self.sidebar_open = false;
                self.reset_password_visibility(cx);
                self.wake.notify();
                window.focus(&self.terminal_focus, cx);
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.sidebar_open = true;
                let prefix = if self.active_serial_console {
                    "串口控制台"
                } else {
                    "SSH"
                };
                self.report_status(format!("{prefix}启动失败：{error}"), cx);
                self.append_terminal_line(&format!("[{prefix}] {error}"));
            }
        }
        cx.notify();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        let was_connecting = self.connecting;
        self.connected = false;
        self.connecting = false;
        self.selection = None;
        self.terminal.clear_selection();
        let prefix = if self.active_serial_console {
            "串口控制台"
        } else {
            "SSH"
        };
        if self.session.take().is_some() {
            self.append_terminal_line(&format!(
                "[{prefix}] {}",
                if was_connecting {
                    "已取消连接"
                } else {
                    "已断开连接"
                }
            ));
        }
        self.connect_started = None;
        self.error = None;
        self.report_status(
            if was_connecting {
                format!("已取消{prefix}连接")
            } else {
                format!("{prefix}连接已断开")
            },
            cx,
        );
        self.sidebar_open = true;
        self.reset_password_visibility(cx);
        self.terminal.refresh(false);
        self.sync_grid();
        cx.notify();
    }

    pub(crate) fn copy_all_from_main(&mut self, cx: &mut Context<Self>) {
        self.defer_parent_updates = true;
        self.copy_all(cx);
        self.defer_parent_updates = false;
    }

    pub(crate) fn clear_screen_from_main(&mut self, cx: &mut Context<Self>) {
        self.defer_parent_updates = true;
        self.clear_screen(cx);
        self.defer_parent_updates = false;
    }

    pub(crate) fn copy_all(&mut self, cx: &mut Context<Self>) {
        let selected = self
            .terminal
            .selection_text()
            .filter(|text| !text.trim().is_empty());
        let (text, label) = match selected {
            Some(text) => (text, "已复制选中内容"),
            None => (self.terminal.full_text(), "已复制终端全部内容"),
        };
        if text.trim().is_empty() {
            self.report_status("终端暂无可复制的输出", cx);
        } else {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.report_status(label, cx);
        }
        cx.notify();
    }

    pub(crate) fn clear_screen(&mut self, cx: &mut Context<Self>) {
        self.reset_terminal_display(self.connected, true);
        self.report_status("已清空终端显示", cx);
        cx.notify();
    }

    pub(crate) fn select_profile_from_main(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(config) = self.profiles.get(index).cloned() else {
            return;
        };
        self.defer_parent_updates = true;
        self.load_profile(index, cx);
        self.publish_mode(cx);
        let kind = if config.is_serial() {
            "串口控制台"
        } else {
            "SSH 连接"
        };
        self.report_status(format!("已选择{kind} {}", config.display_name()), cx);
        if !self.connected && !self.connecting {
            self.sidebar_open = true;
        }
        self.defer_parent_updates = false;
        cx.notify();
    }

    pub(crate) fn start_new_from_main(&mut self, cx: &mut Context<Self>) {
        self.defer_parent_updates = true;
        self.reset_form(cx);
        self.sidebar_open = true;
        self.defer_parent_updates = false;
        cx.notify();
    }

    fn sync_terminal_size(&mut self) -> bool {
        let bounds = self.grid_bounds.get();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return false;
        }
        let cols = ((bounds.size.width.as_f32() / self.cell_width.max(1.0)).floor() as i64)
            .clamp(20, 400) as u16;
        let rows = ((bounds.size.height.as_f32() / self.line_height()).floor() as i64).clamp(4, 200)
            as u16;
        if rows == self.terminal.rows() && cols == self.terminal.cols() {
            return false;
        }
        self.selection = None;
        self.terminal.clear_selection();
        self.terminal.resize(rows, cols, self.connected);
        if let Some(session) = self.session.as_mut() {
            let _ = session.resize(rows, cols);
        }
        self.rows = self.terminal.grid();
        true
    }

    fn set_terminal_scroll(&mut self, up: bool, lines: usize, cx: &mut Context<Self>) {
        self.selection = None;
        self.terminal.clear_selection();
        let current = self.terminal.scrollback();
        let offset = if up {
            self.terminal
                .set_scrollback(current.saturating_add(lines), self.connected)
        } else {
            self.terminal
                .set_scrollback(current.saturating_sub(lines), self.connected)
        };
        self.follow_tail = offset == 0;
        self.rows = self.terminal.grid();
        let _ = self.main.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(crate) fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.set_terminal_scroll(false, usize::MAX, cx);
    }

    fn scroll_terminal_page(&mut self, up: bool, cx: &mut Context<Self>) {
        let lines = (self.terminal.rows() as usize).saturating_sub(1).max(1);
        self.set_terminal_scroll(up, lines, cx);
    }

    fn handle_terminal_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let line_height = self.line_height();
        let delta = event.delta.pixel_delta(px(line_height)).y.as_f32();
        if delta.abs() < 0.2 {
            return;
        }
        let lines = ((delta.abs() / line_height).ceil() as usize).max(1);
        self.set_terminal_scroll(delta > 0.0, lines, cx);
    }

    fn render_terminal(&mut self, cx: &mut Context<Self>) -> Div {
        let empty = self.terminal.plain_text().trim().is_empty();
        let grid_bounds = Rc::clone(&self.grid_bounds);
        let weak = cx.weak_entity();
        let bounds_recorder = canvas(
            move |bounds, window, _| {
                let old = grid_bounds.get();
                let resized = (old.size.width.as_f32() - bounds.size.width.as_f32()).abs() > 0.5
                    || (old.size.height.as_f32() - bounds.size.height.as_f32()).abs() > 0.5;
                if resized || old.origin.x != bounds.origin.x || old.origin.y != bounds.origin.y {
                    grid_bounds.set(bounds);
                }
                if resized {
                    let weak = weak.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .bg(tool_ui::theme::c(TERMINAL_BG))
            .child(bounds_recorder)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .children(self.rows.iter().map(|row| self.render_grid_row(row))),
            )
            .when(empty && self.connecting, |el| {
                el.child(self.render_connecting_overlay(cx))
            })
            .when(empty && !self.connecting && !self.connected, |el| {
                el.child(self.render_terminal_welcome(cx))
            })
            .child(self.render_terminal_scrollbar(cx))
            .when(
                !self.search.is_open() && !self.follow_tail && self.terminal.scrollback() > 0,
                |el| el.child(self.render_scroll_indicator(cx)),
            )
            .when(self.search.is_open(), |el| {
                el.child(self.render_search_bar(cx))
            })
    }

    fn render_grid_row(&self, row: &GridRow) -> Div {
        div()
            .flex()
            .items_center()
            .h(px(self.line_height()))
            .flex_shrink_0()
            .overflow_hidden()
            .children(row.runs.iter().map(|run| {
                let mut cell = div()
                    .flex_none()
                    .w(px(run.width_cells as f32 * self.cell_width))
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(self.font_size))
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
}

impl Render for SshTerminalPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.reschedule_wake_if_needed();
        if self.take_search_refocus() {
            let handle = self.terminal_focus.clone();
            window.on_next_frame(move |window, cx| handle.focus(window, cx));
        }
        let mono = tool_ui::theme::mono_font(FontWeight::NORMAL);
        let font_size = px(self.font_size);
        let font_id = window.text_system().resolve_font(&mono);
        if let Ok(width) = window.text_system().ch_advance(font_id, font_size)
            && width.as_f32() > 3.0
        {
            self.cell_width = width.as_f32();
        }
        if self.sync_terminal_size() {
            let main = self.main.clone();
            window.on_next_frame(move |_, cx| {
                let _ = main.update(cx, |_, cx| cx.notify());
            });
        }
        div()
            .id("ssh-terminal-panel")
            .size_full()
            .flex()
            .flex_col()
            .bg(tool_ui::theme::c(tool_ui::theme::BG_APP))
            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
            .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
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
                                cx.listener(Self::terminal_mouse_down),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(Self::terminal_right_mouse_down),
                            )
                            .on_mouse_move(cx.listener(Self::terminal_mouse_move))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.terminal_mouse_up(cx)),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.terminal_mouse_up(cx)),
                            )
                            .on_key_down(cx.listener(Self::terminal_key_down))
                            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                                this.handle_terminal_scroll(event, cx);
                            }))
                            .child(self.render_terminal(cx)),
                    ),
            )
    }
}

impl SshTerminalPanel {
    pub(super) fn focus_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.terminal_focus, cx);
    }

    pub(crate) fn focus_sidebar_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = if self.form.transport == SshTransport::Serial {
            self.form.serial_port.focus_handle(cx)
        } else {
            self.form.host.focus_handle(cx)
        };
        window.focus(&handle, cx);
    }

    pub(crate) fn mask_password(&mut self, cx: &mut Context<Self>) {
        self.reset_password_visibility(cx);
        cx.notify();
    }

    pub(crate) fn owns_focus(&self, focus: &FocusHandle, cx: &App) -> bool {
        &self.terminal_focus == focus
            || &self.form.name.focus_handle(cx) == focus
            || &self.form.host.focus_handle(cx) == focus
            || &self.form.port.focus_handle(cx) == focus
            || &self.form.username.focus_handle(cx) == focus
            || &self.form.password.focus_handle(cx) == focus
            || &self.form.key_path.focus_handle(cx) == focus
            || &self.form.remote_command.focus_handle(cx) == focus
            || &self.form.serial_port.focus_handle(cx) == focus
            || &self.form.serial_baud_rate.focus_handle(cx) == focus
            || &self.input_focus(cx) == focus
    }
}
