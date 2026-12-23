use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, Focusable, FontWeight, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Render, Role, Styled,
    Window, div, prelude::*, px,
};
#[cfg(target_os = "windows")]
use gpui::{Div, Stateful};
#[cfg(target_os = "windows")]
use tool_ui::icons::{self, icon};
use tool_ui::text_input::{Enter, Escape};
#[cfg(target_os = "windows")]
use tool_ui::theme::TEXT_SECONDARY;
use tool_ui::theme::{BG_APP, BORDER_SUBTLE, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY};

#[cfg(target_os = "windows")]
use crate::CUSTOM_TITLEBAR_HEIGHT;
use crate::app::types::{OverlayPage, ResizeTarget};
#[cfg(target_os = "windows")]
use crate::app::window_chrome;
use crate::config::layout::DOCK_V_PADDING;
use crate::dock::{Axis, PanelKind};
use crate::serial::controls::SerialParam;
use crate::{FindInPanel, OpenSettings, WorkbenchApp};

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
enum WindowButtonAction {
    Minimize,
    Maximize { restore: bool },
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusRestore {
    None,
    Root,
    ReturnFocus,
}

impl Drop for WorkbenchApp {
    fn drop(&mut self) {
        self.wake.notify();
        if self.window_state.dirty {
            self.persist();
        }
        self.workbench.shutdown_serial();
    }
}

impl Render for WorkbenchApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.reschedule_wake_if_needed();
        let overlay = self.overlay.map(|page| self.render_overlay(page, cx));
        let root_focus = self.root_focus.clone();
        div()
            .id("workbench-root")
            .role(Role::Application)
            .aria_label("硬件调试工作台")
            .track_focus(&root_focus)
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left {
                    this.focus_before_pointer_down = window.focused(cx);
                }
            }))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(tool_ui::theme::c(BG_APP))
            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
            .child(self.window_titlebar(window, cx))
            .capture_key_down(cx.listener(Self::root_key_down))
            .on_action(cx.listener(Self::root_escape_action))
            .on_action(cx.listener(Self::open_settings_action))
            .capture_action(cx.listener(Self::root_enter_action))
            .on_action(cx.listener(Self::find_in_panel_action))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.ssh_panel
                    .update(cx, |panel, cx| panel.panel_mouse_move(event, window, cx));
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_tab.take().is_some() {
                        cx.notify();
                    }
                    this.ssh_panel
                        .update(cx, |panel, cx| panel.panel_mouse_up(cx));
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.pointer_release_out(cx)),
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
                        .py(px(DOCK_V_PADDING))
                        .overflow_hidden()
                        .child(self.dock_panel(window, cx)),
                ),
            )
            .child(self.status_bar(cx))
            .child(self.font_zoom_capture(cx))
            .when(
                self.sender.show_history
                    && !self.settings.send_history.is_empty()
                    && self.dock.active_contains(PanelKind::Sender),
                |el| el.child(self.sender_history_popup(window, cx)),
            )
            .when_some(self.resize, |el, target| {
                el.child(Self::resize_overlay(target, cx))
            })
            .when(self.notification_ui.overflow_open, |el| {
                el.child(self.notification_list_panel(cx))
            })
            .when(!self.notification_ui.center.toasts().is_empty(), |el| {
                el.child(self.toast_overlay(cx))
            })
            .when_some(overlay, |el, overlay| el.child(overlay))
    }
}

impl WorkbenchApp {
    pub(crate) fn clear_pending_confirmations(&mut self, cx: &mut Context<Self>) {
        self.window_state.confirm = None;
        self.plugin_confirm_uninstall = None;
        self.terminal.clear_armed_at = None;
        self.logs.clear_armed_at = None;
        self.force_close_confirm = None;
        self.device_forms.net_remove_armed = None;
        self.sender_history_clear_armed = None;
        self.logs.ctx_menu = None;
        self.terminal.ctx_menu = None;
        self.ssh_panel
            .update(cx, |panel, cx| panel.clear_confirm_delete(cx));
    }

    pub(crate) fn overlay_status_footer(&self) -> Option<AnyElement> {
        if self.status_message.is_empty() {
            return None;
        }
        Some(
            div()
                .id("overlay-status")
                .role(Role::Status)
                .aria_label(self.status_message.clone())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .h(px(30.))
                .flex_shrink_0()
                .px(px(16.))
                .border_t_1()
                .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                .bg(tool_ui::theme::a(0xFFFFFF03))
                .text_size(px(11.))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .child(self.status_message.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(TEXT_FAINT))
                        .child("Esc 关闭"),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn pointer_release_out(&mut self, cx: &mut Context<Self>) {
        if self.dragging_tab.take().is_some() {
            cx.notify();
        }
        if self.resize.take().is_some() {
            self.persist();
            cx.notify();
        }
        self.ssh_panel
            .update(cx, |panel, cx| panel.panel_mouse_up(cx));
    }

    pub(crate) fn focus_root(&self, window: &mut Window, cx: &mut Context<Self>) {
        let root_focus = self.root_focus.clone();
        window.focus(&root_focus, cx);
    }

    pub(crate) fn remember_return_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.focus_before_pointer_down.take() {
            self.return_focus = Some(focus);
        } else if self.return_focus.is_none() {
            self.return_focus = window.focused(cx);
        }
        self.clear_pending_confirmations(cx);
        self.ssh_panel
            .update(cx, |panel, cx| panel.mask_password(cx));
    }

    pub(crate) fn restore_return_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_before_pointer_down = None;
        if let Some(focus) = self.return_focus.take() {
            window.focus(&focus, cx);
            window.prevent_default();
        }
    }

    pub(crate) fn finish_deferred_focus_restore(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.focus_restore {
            FocusRestore::None => false,
            FocusRestore::Root => {
                self.focus_restore = FocusRestore::None;
                let visible_owner = window
                    .focused(cx)
                    .and_then(|focus| self.focus_owner_panel(&focus, cx))
                    .is_some_and(|owner| self.dock.active_contains(owner));
                if !visible_owner && !self.root_focus.is_focused(window) {
                    self.focus_root(window, cx);
                    true
                } else {
                    false
                }
            }
            FocusRestore::ReturnFocus => {
                self.focus_restore = FocusRestore::None;
                if !self.root_focus.is_focused(window) || self.return_focus.is_none() {
                    self.return_focus = None;
                    false
                } else {
                    self.restore_return_focus(window, cx);
                    true
                }
            }
        }
    }

    pub(crate) fn restore_focus_before_pointer_down(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(focus) = self.focus_before_pointer_down.take() {
            window.focus(&focus, cx);
            window.prevent_default();
        }
    }

    pub(crate) fn focus_owner_panel(&self, focus: &FocusHandle, cx: &App) -> Option<PanelKind> {
        if [
            &self.sender.input,
            &self.sender_history_search,
            &self.periodic_input,
        ]
        .iter()
        .any(|input| &input.focus_handle(cx) == focus)
        {
            return Some(PanelKind::Sender);
        }
        if self.terminal.focus.as_ref() == Some(focus)
            || &self.term_search.focus_handle(cx) == focus
        {
            return Some(PanelKind::Terminal);
        }
        if self.logs.focus.as_ref() == Some(focus) || &self.log_search.focus_handle(cx) == focus {
            return Some(PanelKind::Logs);
        }
        if self.ssh_panel.read(cx).owns_focus(focus, cx) {
            return Some(PanelKind::Ssh);
        }
        if [
            &self.device_forms.net_host,
            &self.device_forms.net_port,
            &self.device_forms.net_key,
        ]
        .iter()
        .any(|input| &input.focus_handle(cx) == focus)
            || self
                .serial
                .port_meta_editor
                .as_ref()
                .is_some_and(|editor| editor.owns_focus(focus, cx))
        {
            return Some(PanelKind::Devices);
        }
        if let Some(id) = self.dynamic.input_focus_panel(focus, cx) {
            return Some(PanelKind::Plugin(id));
        }
        None
    }

    pub(crate) fn clear_hidden_panel_focus_returns(&mut self, panel: PanelKind, cx: &App) {
        let owner_hidden = |focus: &FocusHandle| match self.focus_owner_panel(focus, cx) {
            Some(owner) => owner == panel,
            None => matches!(panel, PanelKind::Devices | PanelKind::Plugin(_)),
        };
        let return_hidden = self.return_focus.as_ref().is_some_and(owner_hidden);
        let pointer_hidden = self
            .focus_before_pointer_down
            .as_ref()
            .is_some_and(owner_hidden);
        if return_hidden {
            self.return_focus = None;
        }
        if pointer_hidden {
            self.focus_before_pointer_down = None;
        }
    }

    pub(crate) fn reconcile_focus_after_layout_change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = window
            .focused(cx)
            .and_then(|focus| self.focus_owner_panel(&focus, cx))
        else {
            return;
        };
        if self.dock.active_contains(owner) {
            return;
        }
        self.clear_hidden_panel_focus_returns(owner, cx);
        self.focus_root(window, cx);
    }

    pub(crate) fn window_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(target_os = "windows")]
        {
            self.windows_titlebar(window, cx)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (window, cx);
            div().into_any_element()
        }
    }

    #[cfg(target_os = "windows")]
    fn windows_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let maximized = window.is_maximized();
        let active = window.is_window_active();
        div()
            .flex()
            .items_center()
            .h(px(CUSTOM_TITLEBAR_HEIGHT))
            .flex_shrink_0()
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h_full()
                    .flex_1()
                    .min_w(px(0.))
                    .pl(px(12.))
                    .window_control_area(gpui::WindowControlArea::Drag)
                    .child(icon(
                        icons::LOGO,
                        14.0,
                        tool_ui::theme::accent_with_alpha(if active { 1.0 } else { 0.55 }),
                    ))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                            .text_color(tool_ui::theme::c(if active {
                                TEXT_SECONDARY
                            } else {
                                TEXT_FAINT
                            }))
                            .child("硬件调试工作台"),
                    ),
            )
            .child(self.window_control_button(WindowButtonAction::Minimize, active, cx))
            .child(self.window_control_button(
                WindowButtonAction::Maximize { restore: maximized },
                active,
                cx,
            ))
            .child(self.window_control_button(WindowButtonAction::Close, active, cx))
            .into_any_element()
    }

    #[cfg(target_os = "windows")]
    fn window_control_button(
        &self,
        action: WindowButtonAction,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, icon_src, label, close) = match action {
            WindowButtonAction::Minimize => ("window-minimize", icons::MINUS, "最小化窗口", false),
            WindowButtonAction::Maximize { restore } => (
                "window-maximize",
                if restore { icons::COPY } else { icons::SQUARE },
                if restore {
                    "还原窗口"
                } else {
                    "最大化窗口"
                },
                false,
            ),
            WindowButtonAction::Close => ("window-close", icons::CLOSE, "关闭窗口", true),
        };
        let close_hovered = close && active && self.titlebar_close_hovered;
        let icon_color = if close_hovered {
            tool_ui::theme::c(0xFFFFFF)
        } else if active {
            tool_ui::theme::c(TEXT_SECONDARY)
        } else {
            tool_ui::theme::c(TEXT_FAINT)
        };
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.))
            .h_full()
            .cursor_pointer()
            .text_color(tool_ui::theme::c(if active {
                TEXT_SECONDARY
            } else {
                TEXT_FAINT
            }))
            .hover(move |style| {
                if close {
                    style
                        .bg(tool_ui::theme::c(0xE81123))
                        .text_color(tool_ui::theme::c(0xFFFFFF))
                } else {
                    style
                        .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                        .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                }
            })
            .when(close, |el| {
                el.on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if this.titlebar_close_hovered != *hovered {
                        this.titlebar_close_hovered = *hovered;
                        cx.notify();
                    }
                }))
            })
            .on_click(cx.listener(move |_, _, window, _| match action {
                WindowButtonAction::Minimize => window.minimize_window(),
                WindowButtonAction::Maximize { restore } => {
                    if restore {
                        window_chrome::restore_maximized_window();
                    } else {
                        window.zoom_window();
                    }
                }
                WindowButtonAction::Close => window.remove_window(),
            }))
            .child(icon(icon_src, 12.5, icon_color))
    }

    pub(crate) fn show_overlay(
        &mut self,
        page: OverlayPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_none() {
            self.remember_return_focus(window, cx);
        }
        self.overlay = Some(page);
        self.clear_pending_confirmations(cx);
        let now = Instant::now();
        self.close_sender_history(cx);
        self.sender_history_closed_at = Some(now);
        self.layout_menu.open = false;
        self.layout_menu.closed_at = Some(now);
        self.port_menu_open = false;
        self.port_menu_closed_at = Some(now);
        if let Some(param) = self.top_param_menu.take() {
            self.top_param_closed_at = Some((param, now));
        }
        self.notification_ui.overflow_open = false;
        self.notification_ui.overflow_closed_at = Some(now);
        self.term_export_menu = false;
        self.log_export_menu = false;
        self.logs.source_menu = false;
        self.focus_root(window, cx);
        cx.notify();
    }

    pub(crate) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        self.clear_pending_confirmations(cx);
        self.restore_return_focus(window, cx);
        cx.notify();
    }

    fn root_escape_action(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        self.handle_escape(window, cx);
    }
    fn open_settings_action(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay != Some(OverlayPage::Settings) {
            self.focus_before_pointer_down = None;
            self.show_overlay(OverlayPage::Settings, window, cx);
        }
    }

    fn find_in_panel_action(
        &mut self,
        _: &FindInPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay.is_some() {
            return;
        }
        let owner = window
            .focused(cx)
            .and_then(|focus| self.focus_owner_panel(&focus, cx))
            .filter(|owner| self.dock.active_contains(*owner));
        if owner == Some(PanelKind::Sender) {
            if !self.sender.show_history {
                if self.settings.send_history.is_empty() {
                    self.status_message = "暂无发送历史".to_owned();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                self.focus_before_pointer_down = None;
                self.remember_return_focus(window, cx);
                self.layout_menu.open = false;
                self.port_menu_open = false;
                self.top_param_menu = None;
                self.sender.show_history = true;
                self.sender_history_scroll = 0;
                self.sender_history_clear_armed = None;
                self.sender_history_search
                    .update(cx, |input, cx| input.set_text_silent("", cx));
            }
            self.sender_history_search
                .update(cx, |input, cx| input.dismiss_context_menu(cx));
            let handle = self.sender_history_search.focus_handle(cx);
            window.focus(&handle, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let target = match owner {
            Some(PanelKind::Logs) => Some(PanelKind::Logs),
            Some(PanelKind::Terminal) => Some(PanelKind::Terminal),
            None if self.dock.active_contains(PanelKind::Logs) => Some(PanelKind::Logs),
            None if self.dock.active_contains(PanelKind::Terminal) => Some(PanelKind::Terminal),
            _ => None,
        };
        let Some(target) = target else {
            return;
        };
        self.close_sender_history(cx);
        self.layout_menu.open = false;
        self.port_menu_open = false;
        self.top_param_menu = None;
        self.return_focus = None;
        self.focus_before_pointer_down = None;
        self.clear_pending_confirmations(cx);
        match target {
            PanelKind::Logs => {
                self.log_search
                    .update(cx, |input, cx| input.dismiss_context_menu(cx));
                let handle = self.log_search.focus_handle(cx);
                window.focus(&handle, cx);
                self.log_export_menu = false;
                self.logs.source_menu = false;
            }
            PanelKind::Terminal => {
                self.term_search
                    .update(cx, |input, cx| input.dismiss_context_menu(cx));
                let handle = self.term_search.focus_handle(cx);
                window.focus(&handle, cx);
                self.term_export_menu = false;
            }
            _ => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn root_enter_action(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.top_param_menu == Some(SerialParam::Baud)
            && self.serial.custom_baud.focus_handle(cx).is_focused(window)
        {
            self.apply_custom_baud(window, cx);
            cx.stop_propagation();
            return;
        }
        if !self.sender.show_history
            || !self
                .sender_history_search
                .focus_handle(cx)
                .is_focused(window)
        {
            return;
        }
        if let Some(value) = self.history_entries(cx).into_iter().next() {
            self.sender
                .input
                .update(cx, |input, cx| input.set_value(value, window, cx));
            self.close_sender_history_and_focus(window, cx);
        } else {
            self.status_message = "没有匹配的发送历史".to_owned();
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn root_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !event.keystroke.key.eq_ignore_ascii_case("escape") {
            return;
        }
        self.handle_escape(window, cx);
    }

    fn handle_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut handled = false;
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
            handled = true;
        } else if self.layout_menu.open {
            self.close_layout_menu(window, cx);
            handled = true;
        } else if self.port_menu_open {
            self.close_port_menu(window, cx);
            handled = true;
        } else if self.top_param_menu.is_some() {
            self.close_top_param_menu(window, cx);
            handled = true;
        } else if self.notification_ui.overflow_open {
            self.close_notification_overflow(window, cx);
            handled = true;
        } else if self.term_export_menu {
            self.term_export_menu = false;
            handled = true;
        } else if self.log_export_menu {
            self.log_export_menu = false;
            handled = true;
        } else if self.logs.source_menu {
            self.logs.source_menu = false;
            handled = true;
        } else if self.sender.show_history {
            self.close_sender_history_and_focus(window, cx);
            handled = true;
        } else if self.serial.port_meta_editor.is_some() {
            self.serial.port_meta_editor = None;
            self.focus_root(window, cx);
            handled = true;
        } else if self.logs.ctx_menu.is_some() {
            self.logs.ctx_menu = None;
            handled = true;
        } else if self.terminal.ctx_menu.is_some() {
            self.terminal.ctx_menu = None;
            handled = true;
        } else if self.terminal.clear_armed_at.is_some() {
            self.terminal.clear_armed_at = None;
            handled = true;
        } else if self.logs.clear_armed_at.is_some() {
            self.logs.clear_armed_at = None;
            handled = true;
        } else if self.force_close_confirm.is_some() || self.device_forms.net_remove_armed.is_some()
        {
            self.force_close_confirm = None;
            self.device_forms.net_remove_armed = None;
            handled = true;
        } else if self.ssh_panel.read(cx).confirm_delete_armed() {
            self.ssh_panel
                .update(cx, |panel, cx| panel.clear_confirm_delete(cx));
            handled = true;
        } else if (self.term_search.focus_handle(cx).is_focused(window)
            && self.term_search.read(cx).value().is_empty()
            && !self.term_search.read(cx).context_menu_open())
            || (self.log_search.focus_handle(cx).is_focused(window)
                && self.log_search.read(cx).value().is_empty()
                && !self.log_search.read(cx).context_menu_open())
        {
            self.focus_root(window, cx);
            handled = true;
        }
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn resize_overlay(target: ResizeTarget, cx: &mut Context<Self>) -> impl IntoElement {
        let column = matches!(
            target,
            ResizeTarget::Split {
                axis: Axis::Horizontal,
                ..
            }
        );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .when(column, |it| it.cursor_col_resize())
            .when(!column, |it| it.cursor_row_resize())
            .on_mouse_move(cx.listener(
                move |this, event: &MouseMoveEvent, _window, cx| match target {
                    ResizeTarget::Split { id, axis } => {
                        let bounds = this
                            .split_bounds
                            .borrow()
                            .get(&id)
                            .copied()
                            .unwrap_or_else(Bounds::default);
                        let width = bounds.size.width.as_f32().max(1.0);
                        let height = bounds.size.height.as_f32().max(1.0);
                        let (ratio, span) = match axis {
                            Axis::Horizontal => {
                                ((event.position.x - bounds.origin.x).as_f32() / width, width)
                            }
                            Axis::Vertical => (
                                (event.position.y - bounds.origin.y).as_f32() / height,
                                height,
                            ),
                        };
                        let min_pane = if axis == Axis::Horizontal {
                            160.0
                        } else {
                            132.0
                        };
                        let min_ratio = (min_pane / span.max(1.0)).min(0.40);
                        let ratio = ratio.clamp(min_ratio, 1.0 - min_ratio);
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
            )
    }
}
