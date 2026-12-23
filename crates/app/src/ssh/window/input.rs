//! Keyboard and mouse input for the dockable SSH terminal panel.

use std::time::Duration;

use gpui::{
    AnyElement, Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Role, Stateful, Styled, Window, div, prelude::*, px,
};
use tool_core::{SshSerialConfig, SshTransport};
use tool_ui::components::ghost_button;
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::TEXT_PRIMARY;

use crate::app::scrollbar::{
    bucket_marker_fractions, compute_scrollbar_geometry, fine_scrollbar_shell,
    scrollable_offset_from_y,
};
use crate::config;
use crate::terminal::keys::terminal_key_bytes;

use super::{SshConnectionSummary, SshTerminalPanel, TerminalSelectionState};

const CONFIRM_DELETE_WINDOW: Duration = Duration::from_secs(3);

impl SshTerminalPanel {
    pub(crate) fn transcript_export_payload(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(String, usize)> {
        let content = self.terminal.full_text();
        if content.trim().is_empty() {
            self.status = "终端暂无可导出的输出".to_owned();
            cx.notify();
            return None;
        }
        let count = content.lines().count();
        Some((content, count))
    }

    pub(crate) fn connection_summary(&self) -> SshConnectionSummary {
        let label = if (self.connected || self.connecting) && !self.active_label.is_empty() {
            self.active_label.clone()
        } else if let Some(index) = self.editing_profile {
            self.profiles
                .get(index)
                .map(SshSerialConfig::display_name)
                .unwrap_or_else(|| "SSH 连接".to_owned())
        } else if self.form.transport == SshTransport::Serial {
            "新串口控制台".to_owned()
        } else {
            "新 SSH 连接".to_owned()
        };
        SshConnectionSummary {
            connected: self.connected,
            connecting: self.connecting,
            label,
            error: self.error.clone(),
            rx_bytes: self.rx_bytes,
            tx_bytes: self.tx_bytes,
            rows: self.terminal.rows(),
            cols: self.terminal.cols(),
            serial_console: if self.connected || self.connecting {
                self.active_serial_console
            } else {
                self.editing_profile
                    .and_then(|index| self.profiles.get(index))
                    .map(SshSerialConfig::is_serial)
                    .unwrap_or(self.form.transport == SshTransport::Serial)
            },
        }
    }

    pub(crate) fn menu_profiles(&self) -> Vec<SshSerialConfig> {
        self.profiles.clone()
    }

    pub(crate) fn editing_profile_index(&self) -> Option<usize> {
        self.editing_profile
    }

    pub(crate) fn active_profile_index(&self) -> Option<usize> {
        self.active_profile
    }

    pub(crate) fn reset_terminal_display(&mut self, connected: bool, follow_tail: bool) {
        self.selection = None;
        self.terminal.clear_selection();
        self.terminal.reset(connected);
        self.rows = self.terminal.grid();
        self.follow_tail = follow_tail;
    }

    pub(crate) fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        if self.follow_tail {
            return;
        }
        self.selection = None;
        self.terminal.clear_selection();
        self.terminal.set_scrollback(0, self.connected);
        self.follow_tail = true;
        self.sync_grid();
        cx.notify();
    }

    pub(crate) fn toggle_config(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        if !self.sidebar_open {
            self.reset_password_visibility(cx);
            self.confirm_delete = None;
        }
        cx.notify();
    }

    pub(crate) fn follow_tail_enabled(&self) -> bool {
        self.follow_tail
    }

    pub(crate) fn sidebar_visible(&self) -> bool {
        self.sidebar_open
    }

    pub(crate) fn font_size(&self) -> f32 {
        self.font_size
    }

    pub(crate) fn confirm_delete_armed(&self) -> bool {
        self.confirm_delete
            .is_some_and(|at| at.elapsed() < CONFIRM_DELETE_WINDOW)
    }

    pub(crate) fn tick_confirm_delete(&mut self, cx: &mut Context<Self>) -> bool {
        let expired = self
            .confirm_delete
            .is_some_and(|at| at.elapsed() >= CONFIRM_DELETE_WINDOW);
        if expired {
            self.confirm_delete = None;
            cx.notify();
        }
        expired
    }

    pub(crate) fn clear_confirm_delete(&mut self, cx: &mut Context<Self>) {
        if self.confirm_delete.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn set_sidebar_from_panel(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.sidebar_open == open {
            return;
        }
        self.sidebar_open = open;
        if !open {
            self.reset_password_visibility(cx);
            self.confirm_delete = None;
        }
        let _ = self.main.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(crate) fn set_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = size.clamp(config::MIN_FONT_SIZE, config::MAX_FONT_SIZE);
        if (self.font_size - size).abs() < 0.01 {
            return;
        }
        self.font_size = size;
        self.selection = None;
        self.terminal.clear_selection();
        cx.notify();
    }

    pub(super) fn line_height(&self) -> f32 {
        (self.font_size * 1.385).round().max(12.0)
    }

    pub(super) fn terminal_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        self.publish_mode(cx);
        if self.search.is_open() && keystroke.key.eq_ignore_ascii_case("escape") {
            cx.stop_propagation();
            self.toggle_search(window, cx);
            let _ = self.main.update(cx, |_, cx| cx.notify());
            return;
        }
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("f")
        {
            cx.stop_propagation();
            self.toggle_search(window, cx);
            let _ = self.main.update(cx, |_, cx| cx.notify());
            return;
        }
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("x")
        {
            cx.stop_propagation();
            self.disconnect(cx);
            return;
        }
        if keystroke.modifiers.shift && !keystroke.modifiers.control {
            let key = keystroke.key.to_ascii_lowercase();
            if key == "pageup" || key == "pagedown" {
                cx.stop_propagation();
                self.scroll_terminal_page(key == "pageup", cx);
                return;
            }
        }
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("c")
        {
            cx.stop_propagation();
            self.copy_all(cx);
            return;
        }
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("v")
        {
            cx.stop_propagation();
            self.paste_clipboard(cx);
            return;
        }
        if keystroke.modifiers.control
            && keystroke.modifiers.shift
            && keystroke.key.eq_ignore_ascii_case("s")
        {
            cx.stop_propagation();
            let payload = self.transcript_export_payload(cx);
            let _ = self.main.update(cx, |main, cx| {
                main.finish_ssh_transcript_export(payload, cx);
            });
            return;
        }
        if !self.connected {
            return;
        }
        let Some(bytes) = terminal_key_bytes(event) else {
            return;
        };
        let bytes = if self.terminal.application_cursor() {
            application_cursor_sequence(&keystroke.key, bytes)
        } else {
            bytes
        };
        self.send_terminal_bytes(&bytes, cx);
        cx.stop_propagation();
    }

    fn send_terminal_bytes(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if let Some(session) = self.session.as_ref()
            && let Err(error) = session.write(bytes)
        {
            self.error = Some(error.clone());
            self.status = error.clone();
            self.append_terminal_line(&format!("[SSH] {error}"));
        }
        self.tx_bytes = self.tx_bytes.saturating_add(bytes.len() as u64);
        let rx = self.rx_bytes;
        let tx = self.tx_bytes;
        self.main
            .update(cx, |main, cx| main.on_ssh_byte_totals(rx, tx, cx))
            .ok();
        cx.notify();
    }

    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        if !self.connected {
            self.status = "SSH 终端尚未连接，无法粘贴".to_owned();
            cx.notify();
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.status = "剪贴板为空".to_owned();
            cx.notify();
            return;
        };
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
        let payload = if self.terminal.bracketed_paste() {
            format!("\x1b[200~{normalized}\x1b[201~")
        } else {
            normalized
        };
        self.send_terminal_bytes(payload.as_bytes(), cx);
        self.status = "已粘贴剪贴板内容".to_owned();
        cx.notify();
    }

    fn clear_selection_state(&mut self) {
        self.selection = None;
        self.terminal.clear_selection();
        self.rows = self.terminal.grid();
    }

    fn apply_selection_state(&mut self) {
        let span = self.selection.map(|state| (state.anchor, state.focus));
        self.terminal.set_selection(span, self.connected);
        self.rows = self.terminal.grid();
    }

    fn cell_at_position(&self, position: Point<Pixels>, clamp: bool) -> Option<(u16, u16)> {
        let bounds = self.grid_bounds.get();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return None;
        }
        let x = (position.x - bounds.origin.x).as_f32() / self.cell_width.max(1.0);
        let y = (position.y - bounds.origin.y).as_f32() / self.line_height();
        let col = x.floor() as i64;
        let row = y.floor() as i64;
        let max_col = i64::from(self.terminal.cols().saturating_sub(1));
        let max_row = i64::from(self.terminal.rows().saturating_sub(1));
        if clamp {
            Some((row.clamp(0, max_row) as u16, col.clamp(0, max_col) as u16))
        } else if row >= 0 && row <= max_row && col >= 0 && col <= max_col {
            Some((row as u16, col as u16))
        } else {
            None
        }
    }

    pub(super) fn terminal_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.publish_mode(cx);
        self.scrollbar_dragging = false;
        window.focus(&self.terminal_focus, cx);
        cx.stop_propagation();
        let Some(cell) = self.cell_at_position(event.position, false) else {
            self.clear_selection_state();
            cx.notify();
            return;
        };
        self.selection = match event.click_count {
            2 => self.word_selection_state(cell),
            3 => Some(TerminalSelectionState {
                anchor: (cell.0, 0),
                focus: (cell.0, self.terminal.cols().saturating_sub(1)),
                dragging: false,
            }),
            _ => Some(TerminalSelectionState {
                anchor: cell,
                focus: cell,
                dragging: true,
            }),
        };
        if self.selection.is_some() {
            self.apply_selection_state();
        } else {
            self.clear_selection_state();
        }
        cx.notify();
    }

    fn word_selection_state(&self, cell: (u16, u16)) -> Option<TerminalSelectionState> {
        let (start, end) = self.terminal.word_selection_at(cell.0, cell.1)?;
        Some(TerminalSelectionState {
            anchor: (cell.0, start),
            focus: (cell.0, end),
            dragging: false,
        })
    }

    pub(super) fn terminal_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.selection else {
            return;
        };
        if !state.dragging {
            return;
        }
        let Some(cell) = self.cell_at_position(event.position, true) else {
            return;
        };
        if state.focus == cell {
            return;
        }
        self.selection = Some(TerminalSelectionState {
            focus: cell,
            ..state
        });
        self.apply_selection_state();
        cx.notify();
    }

    pub(super) fn terminal_mouse_up(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.selection else {
            return;
        };
        if !state.dragging {
            return;
        }
        if state.anchor == state.focus {
            self.clear_selection_state();
        } else {
            self.selection = Some(TerminalSelectionState {
                dragging: false,
                ..state
            });
            self.apply_selection_state();
        }
        cx.notify();
    }

    pub(super) fn terminal_right_mouse_down(
        &mut self,
        _event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.terminal_focus, cx);
        cx.stop_propagation();
        let has_selection = self
            .terminal
            .selection_text()
            .is_some_and(|text| !text.trim().is_empty());
        if has_selection {
            self.copy_all(cx);
        } else {
            self.paste_clipboard(cx);
        }
    }

    pub(crate) fn disconnect_panel(&mut self, cx: &mut Context<Self>) {
        self.reset_password_visibility(cx);
        if self.session.is_some() || self.connected || self.connecting {
            self.defer_parent_updates = true;
            self.disconnect(cx);
            self.defer_parent_updates = false;
        }
    }

    pub(crate) fn panel_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scrollbar_dragging {
            if event.pressed_button != Some(MouseButton::Left) {
                self.finish_scrollbar_drag(cx);
                return;
            }
            self.drag_scrollbar_to(event.position.y, cx);
            return;
        }
        self.terminal_mouse_move(event, window, cx);
    }

    pub(crate) fn panel_mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.scrollbar_dragging {
            self.finish_scrollbar_drag(cx);
            return;
        }
        if self.selection.is_some_and(|state| state.dragging) {
            self.terminal_mouse_up(cx);
        }
    }

    fn scrollbar_offset_at(&mut self, y: Pixels) -> usize {
        let bounds = self.grid_bounds.get();
        let max = self.terminal.max_scrollback();
        if max == 0 {
            return 0;
        }
        let top_offset = scrollable_offset_from_y(
            y,
            bounds.origin.y.as_f32(),
            bounds.size.height.as_f32(),
            max as f32,
            4.0,
        );
        ((max as f32 - top_offset).round() as usize).min(max)
    }

    fn drag_scrollbar_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        if !self.scrollbar_dragging {
            return;
        }
        let offset = self.scrollbar_offset_at(y);
        let max = self.terminal.max_scrollback();
        let target = if offset <= 1 {
            0
        } else if max.saturating_sub(offset) <= 1 {
            max
        } else {
            offset
        };
        self.set_scroll_offset_direct(target, cx);
        cx.stop_propagation();
    }

    fn finish_scrollbar_drag(&mut self, cx: &mut Context<Self>) {
        if !self.scrollbar_dragging {
            return;
        }
        self.scrollbar_dragging = false;
        let offset = self.terminal.scrollback();
        let max = self.terminal.max_scrollback();
        let snapped = if offset <= 1 {
            Some(0)
        } else if max.saturating_sub(offset) <= 1 {
            Some(max)
        } else {
            None
        };
        if let Some(snapped) = snapped {
            self.set_scroll_offset_direct(snapped, cx);
        }
        cx.notify();
    }

    fn set_scroll_offset_direct(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.terminal.scrollback() == offset {
            return;
        }
        self.selection = None;
        self.terminal.clear_selection();
        let actual = self.terminal.set_scrollback(offset, self.connected);
        self.follow_tail = actual == 0;
        self.rows = self.terminal.grid();
        let _ = self.main.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(super) fn render_terminal_scrollbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let max = self.terminal.max_scrollback();
        if max == 0 {
            return div().into_any_element();
        }
        let viewport = self.grid_bounds.get().size.height.as_f32();
        let visible_rows = self.terminal.rows().max(1) as f32;
        let total_rows = visible_rows + max as f32;
        let row_px = viewport / visible_rows;
        let offset_rows = (max.saturating_sub(self.terminal.scrollback())) as f32;
        let Some(geometry) = compute_scrollbar_geometry(
            viewport,
            total_rows * row_px,
            offset_rows * row_px,
            18.0,
            4.0,
        ) else {
            return div().into_any_element();
        };
        let total_lines = max + self.terminal.rows() as usize;
        let markers = if self.search_visible() {
            let lines = self.search_match_lines();
            bucket_marker_fractions(total_lines, lines.into_iter(), 36)
        } else {
            Vec::new()
        };
        fine_scrollbar_shell(
            "ssh-terminal-scrollbar",
            "ssh-scrollbar-group",
            4.0,
            geometry,
            self.follow_tail,
            self.scrollbar_dragging,
            &markers,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                window.focus(&this.terminal_focus, cx);
                this.scrollbar_dragging = true;
                let offset = this.scrollbar_offset_at(event.position.y);
                this.set_scroll_offset_direct(offset, cx);
                cx.stop_propagation();
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                this.finish_scrollbar_drag(cx);
                return;
            }
            this.drag_scrollbar_to(event.position.y, cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, _window, cx| {
                this.drag_scrollbar_to(event.position.y, cx);
                this.finish_scrollbar_drag(cx);
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, event: &MouseUpEvent, _window, cx| {
                this.drag_scrollbar_to(event.position.y, cx);
                this.finish_scrollbar_drag(cx);
            }),
        )
        .into_any_element()
    }

    pub(super) fn render_connecting_overlay(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                    .border_1()
                    .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_SECONDARY))
                    .child(format!("正在连接 {}…", self.active_label))
                    .child(ghost_button(
                        "ssh-connect-cancel",
                        Some(icons::CLOSE),
                        "取消",
                        cx.listener(|this, _, _, cx| this.disconnect(cx)),
                    )),
            )
    }

    pub(super) fn render_scroll_indicator(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let offset = self.terminal.scrollback();
        div()
            .id("ssh-jump-to-tail")
            .role(Role::Button)
            .aria_label("回到底部")
            .absolute()
            .top(px(8.))
            .right(px(16.))
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(9.))
            .py(px(5.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
            .border_1()
            .border_color(tool_ui::theme::accent_with_alpha(0.35))
            .text_size(px(10.5))
            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            .hover(|style| style.bg(tool_ui::theme::accent_with_alpha(0.18)))
            .on_click(cx.listener(|this, _, _, cx| this.scroll_to_bottom(cx)))
            .child(icon(
                icons::CHEVRON_DOWN,
                12.0,
                tool_ui::theme::c(tool_ui::theme::ACCENT),
            ))
            .child(format!("回到底部 · 历史 -{offset} 行"))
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
