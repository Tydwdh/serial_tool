use super::*;

impl Showcase {
    pub(crate) fn devices_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected_port();
        let connecting = self.view.connecting;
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
            .child(self.devices_serial_section(cx))
            .child(self.devices_ports_section(connecting, cx))
            .child(self.devices_network_section(cx))
    }

    fn devices_current_section(
        &self,
        connected: Option<String>,
        connecting: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                    .child(self.devices_connection_summary(&connected))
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
            )
    }

    fn devices_connection_summary(&self, connected: &Option<String>) -> impl IntoElement {
        let settings = self.serial_settings();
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
                    .child(connected.clone().unwrap_or_else(|| "未连接".to_owned())),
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
            )
    }

    fn devices_serial_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_title("串口参数"))
            .child(self.devices_serial_fields(cx))
            .child(self.devices_serial_toggles(cx))
    }

    fn devices_serial_fields(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let data_bits = self.serial.data_bits.clone();
        let stop_bits = self.serial.stop_bits.clone();
        let parity = self.serial.parity.clone();
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(self.devices_baud_field(cx))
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
            ))
    }

    fn devices_baud_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            )
    }

    fn devices_serial_toggles(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let auto_reconnect = self.serial.auto_reconnect;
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
            ))
    }

    fn devices_ports_section(&self, connecting: bool, cx: &mut Context<Self>) -> impl IntoElement {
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
            .children(
                self.view
                    .ports
                    .iter()
                    .enumerate()
                    .map(|(index, port)| self.devices_port_row(index, port, connecting, cx)),
            )
    }

    fn devices_port_row(
        &self,
        index: usize,
        port: &tool_application::PortView,
        connecting: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = port.label.clone();
        let action_name = name.clone();
        let status = self.port_status(&name).cloned();
        let open = status.as_ref().is_some_and(|status| status.open)
            || self.view.open_ports.iter().any(|open| open == &name);
        let is_connecting = status.as_ref().is_some_and(|status| status.connecting)
            || self.selected_port.as_deref() == Some(name.as_str()) && connecting && !open;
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
            .child(self.input_box(self.net_host_input.clone(), px(190.), cx))
            .child(self.input_box(self.net_port_input.clone(), px(80.), cx))
            .child(self.input_box(self.net_key_input.clone(), px(150.), cx))
            .child(primary_button(
                "net-add-connect",
                icons::PLUS,
                "添加并连接",
                cx.listener(|this, _, _, cx| {
                    this.add_network_port(cx);
                }),
            ))
    }

    fn add_network_port(&mut self, cx: &mut Context<Self>) {
        let host = self.net_host_input.read(cx).value().trim().to_owned();
        let port_text = self.net_port_input.read(cx).value().trim().to_owned();
        let key = self.net_key_input.read(cx).value().trim().to_owned();
        if host.is_empty() {
            self.status_message = "请输入主机地址".to_owned();
            cx.notify();
            return;
        }
        let Ok(port) = port_text.parse::<u16>() else {
            self.status_message = "端口必须是 1–65535 的数字".to_owned();
            cx.notify();
            return;
        };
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
            cx.notify();
            return;
        }
        self.settings.network_ports.push(config.clone());
        self.persist();
        let _ = self
            .workbench
            .dispatch(AppCommand::RegisterNetworkPort { config });
        let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
        self.connect_port(name);
        cx.notify();
    }

    fn devices_network_port_row(
        &self,
        index: usize,
        config: &NetworkSerialConfig,
        cx: &mut Context<Self>,
    ) -> Div {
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
                    this.remove_network_port(&remove_name, cx);
                }),
            ))
    }

    fn remove_network_port(&mut self, remove_name: &str, cx: &mut Context<Self>) {
        self.settings
            .network_ports
            .retain(|item| item.display_name() != remove_name);
        self.persist();
        let _ = self.workbench.dispatch(AppCommand::RemoveNetworkPort {
            port: PortId::new(remove_name.to_owned()),
        });
        let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
        self.status_message = format!("已移除 {remove_name}");
        cx.notify();
    }

    pub(crate) fn port_status(&self, port: &str) -> Option<&PortStatusView> {
        self.view
            .statuses
            .iter()
            .find(|status| status.port_name.as_deref() == Some(port))
    }

    pub(crate) fn divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
}
