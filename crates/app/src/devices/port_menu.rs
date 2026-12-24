use std::time::Instant;

use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, ParentElement, Pixels, Role, Styled, Window,
    div, prelude::*, px,
};
use tool_application::{AppCommand, TaskKind};
use tool_platform::PortId;
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::{ACCENT, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY};

use crate::WorkbenchApp;
use crate::app::helpers::{port_display_name, rise_in_element};
use crate::config::ConnectionMode;
use crate::dock::PanelKind;
use crate::ssh::window::SshConnectionSummary;

fn ssh_menu_visuals(
    selected: bool,
    active_match: bool,
    summary: &SshConnectionSummary,
) -> (u32, &'static str, u32) {
    if active_match && summary.connected {
        return (tool_ui::theme::GREEN, "已连接", tool_ui::theme::GREEN);
    }
    if active_match && summary.connecting {
        return (tool_ui::theme::AMBER, "连接中…", tool_ui::theme::AMBER);
    }
    if selected {
        return (ACCENT, "已选", ACCENT);
    }
    (TEXT_FAINT, "已保存", TEXT_FAINT)
}

fn ssh_port_menu_subtitle(profile: &tool_core::SshSerialConfig) -> String {
    if profile.is_serial() {
        if profile.name.trim().is_empty() {
            "串口控制台 · 8N1".to_owned()
        } else {
            format!("{} · 8N1", profile.target())
        }
    } else if profile.port == 22 {
        format!("SSH · {}", profile.target())
    } else {
        format!("SSH · {}:{}", profile.target(), profile.port)
    }
}

struct SshMenuRowState<'a> {
    ssh_mode: bool,
    editing: Option<usize>,
    active: Option<usize>,
    summary: &'a SshConnectionSummary,
}

impl WorkbenchApp {
    pub(crate) fn port_menu(&self, cx: &mut Context<Self>, width: Pixels) -> impl IntoElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        let ssh_mode = self.connection_mode == ConnectionMode::Ssh;
        let (profiles, editing, active, summary) = {
            let panel = self.ssh_panel.read(cx);
            (
                panel.menu_profiles(),
                panel.editing_profile_index(),
                panel.active_profile_index(),
                panel.connection_summary(),
            )
        };
        let state = SshMenuRowState {
            ssh_mode,
            editing,
            active,
            summary: &summary,
        };
        rows.push(Self::port_menu_section("SSH 与串口控制台").into_any_element());
        for (index, profile) in profiles.iter().enumerate() {
            rows.push(self.ssh_port_menu_row(index, profile, &state, cx));
        }
        rows.push(self.ssh_new_menu_row(ssh_mode && editing.is_none(), cx));
        rows.push(Self::port_menu_section("串口与网络").into_any_element());
        if self.view.ports.is_empty() {
            rows.push(
                div()
                    .px(px(9.))
                    .py(px(8.))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                    .child("未发现可用端口")
                    .into_any_element(),
            );
        } else {
            let connected = if ssh_mode {
                None
            } else {
                self.connected_port()
            };
            for (index, port) in self.view.ports.iter().enumerate() {
                rows.push(self.port_menu_row(index, port, connected.as_deref(), cx));
            }
        }
        rise_in_element(
            "port-menu-in",
            div()
                .occlude()
                .flex()
                .flex_col()
                .w(width)
                .p(px(4.))
                .rounded(px(8.))
                .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                .border_1()
                .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.dismiss_port_menu(cx);
                }))
                .child(
                    div()
                        .id("port-menu-list")
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .max_h(px(320.))
                        .overflow_y_scroll()
                        .children(rows),
                ),
            200,
            -8.0,
        )
    }

    fn port_menu_section(label: &'static str) -> Div {
        div()
            .px(px(8.))
            .pt(px(5.))
            .pb(px(2.))
            .text_size(px(9.5))
            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
            .child(label)
    }

    fn ssh_port_menu_row(
        &self,
        index: usize,
        profile: &tool_core::SshSerialConfig,
        menu: &SshMenuRowState<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = menu.ssh_mode && menu.editing == Some(index);
        let active_match = menu.ssh_mode && menu.active == Some(index);
        let (dot, state, color) = ssh_menu_visuals(selected, active_match, menu.summary);
        let title = profile.display_name();
        let role = if profile.is_serial() {
            "串口控制台"
        } else {
            "SSH"
        };
        let target = profile.target();
        let aria_label = format!("{title}，{role}，{target}，{state}");
        let subtitle = ssh_port_menu_subtitle(profile);
        let mut row = div()
            .id(format!("port-menu-ssh-{index}"))
            .role(Role::Button)
            .aria_label(aria_label)
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(36.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(5.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_ssh_from_menu(index, window, cx);
            }))
            .child(div().size(px(7.)).rounded_full().bg(tool_ui::theme::c(dot)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(9.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(color))
                    .child(state),
            );
        if selected {
            row = row.bg(tool_ui::theme::accent_with_alpha(0.08));
        } else {
            row = row.hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)));
        }
        row.into_any_element()
    }

    fn ssh_new_menu_row(&self, selected: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("port-menu-ssh-new")
            .role(Role::Button)
            .aria_label("新建 SSH 或串口控制台连接")
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(30.))
            .px(px(8.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)))
            .on_click(cx.listener(|this, _, window, cx| {
                this.select_new_ssh_from_menu(window, cx);
            }))
            .child(icon(
                icons::PLUS,
                11.0,
                tool_ui::theme::c(if selected { ACCENT } else { TEXT_MUTED }),
            ))
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(if selected {
                        TEXT_PRIMARY
                    } else {
                        TEXT_SECONDARY
                    }))
                    .child("新建 SSH / 串口连接"),
            )
            .when(selected, |el| {
                el.child(
                    div()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(ACCENT))
                        .child("已选"),
                )
            })
            .into_any_element()
    }

    fn select_ssh_from_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.port_menu_open = false;
        self.port_menu_closed_at = None;
        self.restore_return_focus(window, cx);
        let (active, summary) = {
            let panel = self.ssh_panel.read(cx);
            (panel.active_profile_index(), panel.connection_summary())
        };
        if ssh_menu_selection_should_disconnect(
            summary.connected || summary.connecting,
            active,
            index,
        ) {
            self.ssh_panel
                .update(cx, |panel, cx| panel.disconnect_panel(cx));
        }
        if self.connected_port().is_some() || self.connecting_in_progress() {
            self.disconnect_current();
        }
        if self.dock.ensure_builtin_panel(PanelKind::Ssh) {
            self.persist();
        }
        self.ssh_panel
            .update(cx, |panel, cx| panel.select_profile_from_main(index, cx));
        self.apply_ssh_deferred(cx);
    }

    fn select_new_ssh_from_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.port_menu_open = false;
        self.port_menu_closed_at = None;
        self.restore_return_focus(window, cx);
        let summary = self.ssh_panel.read(cx).connection_summary();
        if summary.connected || summary.connecting {
            self.ssh_panel
                .update(cx, |panel, cx| panel.disconnect_panel(cx));
        }
        if self.connected_port().is_some() || self.connecting_in_progress() {
            self.disconnect_current();
        }
        if self.dock.ensure_builtin_panel(PanelKind::Ssh) {
            self.persist();
        }
        self.ssh_panel
            .update(cx, |panel, cx| panel.start_new_from_main(cx));
        self.apply_ssh_deferred(cx);
    }

    pub(crate) fn close_port_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.port_menu_open {
            return;
        }
        self.port_menu_open = false;
        self.port_menu_closed_at = Some(Instant::now());
        self.restore_return_focus(window, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_port_menu(&mut self, cx: &mut Context<Self>) {
        if !self.port_menu_open {
            return;
        }
        self.port_menu_open = false;
        self.port_menu_closed_at = Some(Instant::now());
        if let Some(focus) = self.return_focus.take() {
            self.focus_before_pointer_down = Some(focus);
        }
        cx.notify();
    }

    fn port_menu_row(
        &self,
        index: usize,
        port: &tool_application::PortView,
        connected: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = port.id.as_str().to_owned();
        let display = port_display_name(port, &self.settings.port_aliases);
        let selected = self.connection_mode == ConnectionMode::Serial
            && self.selected_port.as_deref() == Some(id.as_str());
        let (dot, state, color, active) = self.port_menu_visuals(&id, port, connected, selected);
        let action_name = id.clone();
        let aria_label = if selected {
            format!("{display}，{state}，当前选择")
        } else {
            format!("{display}，{state}")
        };
        let mut row = div()
            .id(format!("port-menu-row-{index}"))
            .role(Role::Button)
            .aria_label(aria_label)
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .px(px(8.))
            .rounded(px(5.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_port_from_menu(action_name.clone(), window, cx);
            }))
            .child(div().size(px(7.)).rounded_full().bg(dot))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font(tool_ui::theme::mono_font(FontWeight::MEDIUM))
                    .text_size(px(12.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                    .child(display),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(color))
                    .child(state),
            );
        if selected || active {
            row = row.bg(tool_ui::theme::accent_with_alpha(0.08));
        } else {
            row = row.hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)));
        }
        row.into_any_element()
    }

    fn port_menu_visuals(
        &self,
        name: &str,
        port: &tool_application::PortView,
        connected: Option<&str>,
        selected: bool,
    ) -> (gpui::Rgba, &'static str, u32, bool) {
        let open = self.port_is_open(name);
        let connect_task = self.view.connecting
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
        let connecting = !open
            && (self
                .port_status(name)
                .is_some_and(|status| status.connecting)
                || (connect_task && self.selected_port.as_deref() == Some(name)));
        let is_connected = connected == Some(name);
        let dot = if is_connected || open {
            tool_ui::theme::c(tool_ui::theme::GREEN)
        } else if connecting {
            tool_ui::theme::c(tool_ui::theme::AMBER)
        } else {
            tool_ui::theme::c(tool_ui::theme::TEXT_FAINT)
        };
        let kind = match port.kind {
            tool_platform::PortKind::Serial => "串口",
            tool_platform::PortKind::Network => "网络",
            tool_platform::PortKind::Unknown => "未知",
        };
        let (state, color) = if is_connected {
            ("已连接", tool_ui::theme::GREEN)
        } else if open {
            ("已打开", tool_ui::theme::GREEN)
        } else if connecting {
            ("连接中…", tool_ui::theme::AMBER)
        } else if selected {
            ("已选", tool_ui::theme::ACCENT)
        } else {
            (kind, tool_ui::theme::TEXT_FAINT)
        };
        (dot, state, color, is_connected || open)
    }

    fn select_port_from_menu(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.port_menu_open = false;
        self.port_menu_closed_at = None;
        self.restore_return_focus(window, cx);
        let connect_task = self.view.connecting
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
        if connect_task {
            self.status_message = "正在连接，请稍候…".to_owned();
            cx.notify();
            return;
        }
        let ssh_busy = {
            let summary = self.ssh_panel.read(cx).connection_summary();
            summary.connected || summary.connecting
        };
        if ssh_busy {
            self.ssh_panel
                .update(cx, |panel, cx| panel.disconnect_panel(cx));
            self.apply_ssh_deferred(cx);
        }
        self.connection_mode = ConnectionMode::Serial;
        if let Some(state) = self.reconnect.take()
            && state.port != name
        {
            let _ = self.workbench.dispatch(AppCommand::CancelReconnect {
                port: PortId::new(state.port),
            });
        }
        let already_open = self.port_is_open(&name);
        let current = self.connected_port();
        let display = self
            .view
            .ports
            .iter()
            .find(|port| port.id.as_str() == name)
            .map(|port| port_display_name(port, &self.settings.port_aliases))
            .unwrap_or_else(|| name.clone());
        let restored = self.switch_selected_port(&name);
        let note = if restored.is_some() {
            "，已恢复串口配置"
        } else {
            ""
        };
        if let Some(current) = current.filter(|current| current != &name && !already_open) {
            let _ = self.workbench.dispatch(AppCommand::Disconnect {
                port: PortId::new(current.clone()),
            });
            self.status_message =
                format!("已断开 {current}，已选择 {display}，点击“连接”打开{note}");
        } else if already_open {
            self.status_message = format!("当前端口：{display}{note}");
        } else {
            self.status_message = format!("已选择端口 {display}，点击“连接”打开{note}");
        }
        self.settings.connection_mode = ConnectionMode::Serial;
        self.persist();
        cx.notify();
    }
}

fn ssh_menu_selection_should_disconnect(
    live: bool,
    active: Option<usize>,
    selected: usize,
) -> bool {
    live && active != Some(selected)
}

#[cfg(test)]
mod tests {
    use super::ssh_menu_selection_should_disconnect;

    #[test]
    fn selecting_active_ssh_profile_keeps_live_session_even_if_form_differs() {
        assert!(!ssh_menu_selection_should_disconnect(true, Some(0), 0));
        assert!(ssh_menu_selection_should_disconnect(true, Some(0), 1));
        assert!(ssh_menu_selection_should_disconnect(true, None, 0));
        assert!(!ssh_menu_selection_should_disconnect(false, Some(0), 1));
    }
}
