pub(crate) mod forms;
pub(crate) mod network;
pub(crate) mod port_menu;
pub(crate) mod port_meta;

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, IntoElement, ParentElement, Stateful, Styled,
    Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use tool_application::AppCommand;
use tool_application::query::PortStatusView;
use tool_platform::{NetworkSerialConfig, PortId};
use tool_ui::components::{checkbox, mini_button, primary_button, section_title};
use tool_ui::icons;
use tool_ui::theme::{AMBER, BORDER_STRONG, GREEN, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY};

use crate::app::helpers::{format_bytes, parity_label, port_row, pulse_dot};
use crate::config::ConnectionMode;
use crate::ssh::window::SshConnectionSummary;
use crate::{RECONNECT_MAX_ATTEMPTS, WorkbenchApp};

const FORCE_CLOSE_CONFIRM_WINDOW: Duration = Duration::from_secs(5);

impl WorkbenchApp {
    pub(crate) fn devices_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected_port();
        let connecting = self.connecting_in_progress();
        div()
            .id("devices-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(14.))
            .gap(px(14.))
            .child(self.devices_current_section(connected, connecting, cx))
            .child(self.devices_connection_section(cx))
            .child(self.devices_ports_section(connecting, cx))
            .child(self.devices_network_section(cx))
    }

    fn devices_current_section(
        &self,
        connected: Option<String>,
        connecting: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ssh = { self.ssh_panel.read(cx).connection_summary() };
        if self.connection_mode == ConnectionMode::Ssh && (ssh.connected || ssh.connecting) {
            return self.devices_ssh_current_section(&ssh).into_any_element();
        }
        self.devices_serial_current_section(connected, connecting)
            .into_any_element()
    }

    fn devices_ssh_detail(ssh: &SshConnectionSummary) -> String {
        if ssh.connected {
            format!(
                "SSH 终端 · RX {} · TX {} · {}×{}",
                format_bytes(ssh.rx_bytes),
                format_bytes(ssh.tx_bytes),
                ssh.cols,
                ssh.rows
            )
        } else {
            "SSH 终端 · 正在建立连接…".to_owned()
        }
    }

    fn devices_ssh_current_section(&self, ssh: &SshConnectionSummary) -> impl IntoElement {
        let active = ssh.connected || ssh.connecting;
        let detail = Self::devices_ssh_detail(ssh);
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
                        linear_color_stop(
                            tool_ui::theme::accent_with_alpha(if active { 0.10 } else { 0.03 }),
                            0.0,
                        ),
                        linear_color_stop(tool_ui::theme::c(tool_ui::theme::BG_PANEL), 1.0),
                    ))
                    .border_1()
                    .border_color(tool_ui::theme::accent_with_alpha(if active {
                        0.18
                    } else {
                        0.0
                    }))
                    .child(pulse_dot(
                        "devices-ssh-dot",
                        ssh.connecting && !ssh.connected,
                        if ssh.connected { GREEN } else { AMBER },
                        8.0,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    .child(ssh.label.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                                    .child(detail),
                            ),
                    ),
            )
    }

    fn devices_serial_current_section(
        &self,
        connected: Option<String>,
        connecting: bool,
    ) -> impl IntoElement {
        let active = connected.is_some() || connecting;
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
                        linear_color_stop(
                            tool_ui::theme::accent_with_alpha(if active { 0.10 } else { 0.03 }),
                            0.0,
                        ),
                        linear_color_stop(tool_ui::theme::c(tool_ui::theme::BG_PANEL), 1.0),
                    ))
                    .border_1()
                    .border_color(if active {
                        tool_ui::theme::accent_with_alpha(0.18)
                    } else {
                        tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE)
                    })
                    .child(pulse_dot(
                        "devices-serial-dot",
                        connecting && connected.is_none(),
                        if connected.is_some() {
                            GREEN
                        } else if connecting {
                            AMBER
                        } else {
                            TEXT_FAINT
                        },
                        8.0,
                    ))
                    .child(self.devices_connection_summary(&connected, connecting)),
            )
    }

    fn devices_connection_summary(
        &self,
        connected: &Option<String>,
        connecting: bool,
    ) -> impl IntoElement {
        let settings = self.serial_settings();
        let target_port = connected
            .clone()
            .or_else(|| connecting.then(|| self.selected_port.clone()).flatten());
        let alias = target_port
            .as_deref()
            .and_then(|port| self.settings.port_aliases.get(port))
            .map(|alias| alias.trim())
            .filter(|alias| !alias.is_empty())
            .map(str::to_owned);
        let label = match (&alias, connected.is_some(), connecting) {
            (Some(alias), true, _) => alias.clone(),
            (Some(alias), false, true) => format!("{alias} · 正在连接…"),
            (None, _, true) => "正在连接…".to_owned(),
            (_, true, false) => connected.clone().unwrap_or_default(),
            (_, false, false) => "未连接".to_owned(),
        };
        let network_target = target_port
            .as_deref()
            .is_some_and(|name| self.is_network_port(name));
        let reconnect_text = if self.serial.auto_reconnect {
            "自动重连开启"
        } else {
            "自动重连关闭"
        };
        let detail = if network_target {
            format!("网络模拟串口 · {reconnect_text}")
        } else {
            format!(
                "{} {}{}{} · {reconnect_text}",
                settings.baud_rate,
                settings.data_bits,
                parity_label(settings.parity),
                settings.stop_bits,
            )
        };
        let detail = match (alias.as_ref(), target_port.as_deref()) {
            (Some(_), Some(port)) => format!("{port} · {detail}"),
            _ => detail,
        };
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
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(detail),
            )
    }

    fn devices_connection_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let auto_reconnect = self.serial.auto_reconnect;
        let reconnect_note = self.reconnect.as_ref().map(|state| {
            let remaining = state
                .next
                .saturating_duration_since(Instant::now())
                .as_secs_f64();
            format!(
                "等待 {} {:.1}s 后重试 (第 {}/{} 次)",
                state.port,
                remaining,
                (state.attempts + 1).min(RECONNECT_MAX_ATTEMPTS),
                RECONNECT_MAX_ATTEMPTS
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_title("连接选项"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(checkbox(
                        "dev-auto-reconnect",
                        "串口拔出后自动重连",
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
                    ))
                    .when_some(reconnect_note, |el, note| {
                        el.child(
                            div()
                                .text_size(px(10.5))
                                .text_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                                .child(note),
                        )
                    }),
            )
    }

    fn devices_ports_section(&self, connecting: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let stale_ports: Vec<String> = self
            .view
            .open_ports
            .iter()
            .filter(|name| {
                self.port_is_open(name)
                    && !self
                        .view
                        .ports
                        .iter()
                        .any(|port| port.id.as_str() == name.as_str())
            })
            .cloned()
            .collect();
        let (grouped, buckets) = port_meta::group_port_indices(
            self.view
                .ports
                .iter()
                .enumerate()
                .map(|(index, port)| (index, port.id.as_str())),
            &self.settings.port_groups,
        );
        let mut port_children: Vec<AnyElement> = Vec::new();
        if grouped {
            for (group, indices) in buckets {
                port_children
                    .push(port_meta::port_group_heading(&group, indices.len()).into_any_element());
                for index in indices {
                    if let Some(port) = self.view.ports.get(index) {
                        port_children.push(
                            self.devices_port_row(index, port, connecting, cx)
                                .into_any_element(),
                        );
                    }
                }
            }
        } else {
            for (index, port) in self.view.ports.iter().enumerate() {
                port_children.push(
                    self.devices_port_row(index, port, connecting, cx)
                        .into_any_element(),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_title("可用端口"))
            .when(!stale_ports.is_empty(), |el| {
                el.child(self.devices_stale_ports(&stale_ports, cx))
            })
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
            .children(port_children)
    }

    fn devices_stale_ports(&self, stale: &[String], cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let rows: Vec<Stateful<Div>> = stale
            .iter()
            .map(|name| {
                let armed = self.force_close_confirm.as_ref().is_some_and(|(port, at)| {
                    port == name && now.duration_since(*at) < FORCE_CLOSE_CONFIRM_WINDOW
                });
                let action = name.clone();
                div()
                    .id(format!("dev-stale-row-{name}"))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(tool_ui::theme::a(0xFFA50014))
                    .border_1()
                    .border_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                            .child(name.clone()),
                    )
                    .child(mini_button(
                        format!("dev-stale-force-{name}"),
                        if armed { "确认?" } else { "强制关闭" },
                        armed,
                        cx.listener(move |this, _, _, cx| {
                            let confirmed =
                                this.force_close_confirm.as_ref().is_some_and(|(port, at)| {
                                    port == &action && at.elapsed() < FORCE_CLOSE_CONFIRM_WINDOW
                                });
                            if confirmed {
                                this.force_close_confirm = None;
                                match this.workbench.dispatch(AppCommand::Disconnect {
                                    port: PortId::new(action.clone()),
                                }) {
                                    Ok(_) => {
                                        this.status_message = format!("正在强制关闭 {action}");
                                    }
                                    Err(error) => {
                                        this.status_message = error.to_string();
                                    }
                                }
                            } else {
                                this.force_close_confirm = Some((action.clone(), Instant::now()));
                                this.status_message = format!("再次点击确认强制关闭 {action}");
                            }
                            cx.notify();
                        }),
                    ))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                    .child("以下端口已打开但可能已拔出："),
            )
            .children(rows)
    }

    fn devices_port_row(
        &self,
        index: usize,
        port: &tool_application::PortView,
        connecting: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let port_id = port.id.as_str().to_owned();
        let name = port.label.clone();
        let action_name = name.clone();
        let status = self.port_status(&name).cloned();
        let status_connecting = status.as_ref().is_some_and(|status| status.connecting);
        let open = self.port_is_open(&name);
        let is_connecting = status_connecting
            || (self.selected_port.as_deref() == Some(name.as_str()) && connecting && !open);
        let detail = port.detail.to_string();
        let mut kind_detail = match port.kind {
            tool_platform::PortKind::Network => "网络 · WebSocket".to_owned(),
            tool_platform::PortKind::Serial if detail.is_empty() => "串口".to_owned(),
            tool_platform::PortKind::Serial => format!("串口 · {detail}"),
            tool_platform::PortKind::Unknown => "未知".to_owned(),
        };
        let alias = self
            .settings
            .port_aliases
            .get(&port_id)
            .map(|alias| alias.trim())
            .filter(|alias| !alias.is_empty())
            .map(str::to_owned);
        let primary = alias.clone().unwrap_or_else(|| name.clone());
        if alias.is_some() {
            kind_detail = format!("{name} · {kind_detail}");
        }
        let editing = self.port_meta_editing(&port_id);
        let meta_id = port_id.clone();
        let meta_label = name.clone();
        let meta_aria = format!("编辑 {primary} 的端口别名与分组");
        let meta_button = Some(
            mini_button(
                format!("port-meta-{index}"),
                "资料",
                false,
                cx.listener(move |this, _, window, cx| {
                    this.toggle_port_meta_editor(meta_id.clone(), meta_label.clone(), window, cx);
                }),
            )
            .aria_label(meta_aria),
        );
        let row = port_row(
            &primary,
            &kind_detail,
            open,
            is_connecting,
            meta_button,
            cx,
            move |this, cx| {
                if is_connecting {
                    this.status_message = "正在连接，请稍候…".to_owned();
                } else if open {
                    let _ = this.workbench.dispatch(AppCommand::Disconnect {
                        port: PortId::new(action_name.clone()),
                    });
                } else {
                    this.connect_port(action_name.clone(), cx);
                }
            },
        );
        if editing {
            div().flex().flex_col().child(self.port_meta_editor(cx))
        } else {
            row
        }
    }

    fn devices_network_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_title("网络模拟串口"))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(
                        "WebSocket + JSON-RPC gcode 桥（如 Klipper / Moonraker）；添加后立即连接。",
                    ),
            )
            .child(self.devices_network_add_row(cx))
            .children(
                self.settings
                    .network_ports
                    .iter()
                    .enumerate()
                    .map(|(index, config)| self.devices_network_port_row(index, config, cx)),
            )
    }

    fn devices_network_add_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(self.input_box(self.device_forms.net_host.clone(), px(190.), cx))
            .child(self.input_box(self.device_forms.net_port.clone(), px(80.), cx))
            .child(self.input_box(self.device_forms.net_key.clone(), px(150.), cx))
            .child(primary_button(
                "net-add-connect",
                icons::PLUS,
                "添加并连接",
                cx.listener(|this, _, window, cx| {
                    this.add_network_port(window, cx);
                }),
            ))
    }

    fn add_network_port(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self
            .device_forms
            .net_host
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let port_text = self
            .device_forms
            .net_port
            .read(cx)
            .value()
            .trim()
            .to_owned();
        let key = self.device_forms.net_key.read(cx).value().trim().to_owned();
        if host.is_empty() {
            self.status_message = "请输入主机地址".to_owned();
            let handle = self.device_forms.net_host.focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
            return;
        }
        let invalid_port = || "端口必须是 1–65535 的数字".to_owned();
        let Ok(port) = port_text.parse::<u16>() else {
            self.status_message = invalid_port();
            let handle = self.device_forms.net_port.focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
            return;
        };
        if port == 0 {
            self.status_message = invalid_port();
            let handle = self.device_forms.net_port.focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
            return;
        }
        let config = NetworkSerialConfig {
            host,
            port,
            api_key: (!key.is_empty()).then_some(key),
        };
        let name = config.display_name();
        if self
            .settings
            .network_ports
            .iter()
            .any(|existing| existing.display_name() == name)
        {
            self.status_message = format!("{name} 已存在，直接点击连接");
            let handle = self.device_forms.net_host.focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
            return;
        }
        if let Err(error) = self.workbench.dispatch(AppCommand::RegisterNetworkPort {
            config: config.clone(),
        }) {
            self.status_message = error.to_string();
            cx.notify();
            return;
        }
        self.settings.network_ports.push(config);
        self.persist();
        for (input, value) in [
            (self.device_forms.net_host.clone(), ""),
            (self.device_forms.net_port.clone(), "7125"),
            (self.device_forms.net_key.clone(), ""),
        ] {
            input.update(cx, |input, cx| input.set_text_silent(value, cx));
        }
        let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
        self.connect_port(name, cx);
        cx.notify();
    }

    pub(crate) fn tick_force_close_confirm(&mut self) -> bool {
        let expired = self
            .force_close_confirm
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= FORCE_CLOSE_CONFIRM_WINDOW);
        if expired {
            self.force_close_confirm = None;
        }
        expired
    }

    pub(crate) fn tick_network_remove_confirm(&mut self) -> bool {
        let expired = self
            .device_forms
            .net_remove_armed
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(3));
        if expired {
            self.device_forms.net_remove_armed = None;
        }
        expired
    }

    pub(crate) fn toggle_line_signal(&mut self, is_dtr: bool, cx: &mut Context<Self>) {
        let name = if is_dtr { "DTR" } else { "RTS" };
        let current = if is_dtr {
            self.serial.dtr
        } else {
            self.serial.rts
        };
        let value = !current;
        let Some(port) = self.connected_port() else {
            self.status_message = format!("请先连接端口再切换 {name}");
            cx.notify();
            return;
        };
        let command = if is_dtr {
            AppCommand::SetDtr {
                port: PortId::new(port),
                value,
            }
        } else {
            AppCommand::SetRts {
                port: PortId::new(port),
                value,
            }
        };
        match self.workbench.dispatch(command) {
            Ok(_) => {
                if is_dtr {
                    self.serial.dtr = value;
                } else {
                    self.serial.rts = value;
                }
                self.status_message = format!("{name} -> {}", if value { "开" } else { "关" });
            }
            Err(error) => self.status_message = format!("设置 {name} 失败：{error}"),
        }
        cx.notify();
    }

    pub(crate) fn port_status(&self, port: &str) -> Option<&PortStatusView> {
        self.view
            .statuses
            .iter()
            .find(|status| status.port_name.as_deref() == Some(port))
    }
}
