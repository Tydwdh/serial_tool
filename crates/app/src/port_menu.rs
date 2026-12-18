use super::*;

impl Showcase {
    pub(crate) fn port_menu_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("port-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.port_menu_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .absolute()
                    .top(px(54.))
                    .left(px(14.))
                    .occlude()
                    .flex()
                    .flex_col()
                    .w(px(390.))
                    .rounded(px(10.))
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                    .border_1()
                    .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
                    .child(self.port_menu_header(cx))
                    .child(self.port_menu_list(cx))
                    .child(self.port_menu_footer(cx)),
            )
            .into_any_element()
    }

    fn port_menu_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.serial_settings();
        let summary = format!(
            "{} {}{}{} · 当前 {}",
            settings.baud_rate,
            settings.data_bits,
            parity_label(settings.parity),
            settings.stop_bits,
            self.connected_port().unwrap_or_else(|| "未连接".to_owned())
        );
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(12.))
            .py(px(9.))
            .border_b_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                            .child("选择端口"),
                    )
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                            .child(summary),
                    ),
            )
            .child(mini_button(
                "port-menu-refresh",
                "刷新",
                false,
                cx.listener(|this, _, _, cx| {
                    let _ = this.workbench.dispatch(AppCommand::RefreshPorts);
                    this.status_message = "正在刷新端口…".to_owned();
                    cx.notify();
                }),
            ))
    }

    fn port_menu_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let connected = self.connected_port();
        if self.view.ports.is_empty() {
            return div()
                .px(px(14.))
                .py(px(18.))
                .text_size(px(11.))
                .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                .child("未发现可用端口，点击“刷新”重新扫描，或打开“设备”面板添加网络模拟串口。")
                .into_any_element();
        }
        div()
            .id("port-menu-list")
            .flex()
            .flex_col()
            .gap(px(4.))
            .max_h(px(300.))
            .overflow_y_scroll()
            .p(px(8.))
            .children(
                self.view
                    .ports
                    .iter()
                    .enumerate()
                    .map(|(index, port)| self.port_menu_row(index, port, connected.as_deref(), cx)),
            )
            .into_any_element()
    }

    fn port_menu_visuals(
        &self,
        name: &str,
        port: &tool_application::PortView,
        connected: Option<&str>,
    ) -> (gpui::Rgba, String, Option<(&'static str, u32)>) {
        let open = self.port_status(name).is_some_and(|status| status.open)
            || self
                .view
                .open_ports
                .iter()
                .any(|candidate| candidate == name);
        let connecting = self.view.connecting
            && !open
            && (self
                .port_status(name)
                .is_some_and(|status| status.connecting)
                || self.selected_port.as_deref() == Some(name));
        let selected = self.selected_port.as_deref() == Some(name);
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
        let detail = port.detail.to_string();
        let detail = if detail.is_empty() {
            kind.to_owned()
        } else {
            format!("{kind} · {detail}")
        };
        let state = if is_connected {
            Some(("已连接", tool_ui::theme::GREEN))
        } else if open {
            Some(("已打开", tool_ui::theme::GREEN))
        } else if connecting {
            Some(("连接中…", tool_ui::theme::AMBER))
        } else if selected {
            Some(("已选", tool_ui::theme::ACCENT))
        } else {
            None
        };
        (dot, detail, state)
    }

    fn port_menu_row(
        &self,
        index: usize,
        port: &tool_application::PortView,
        connected: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = port.label.clone();
        let (dot, detail, state) = self.port_menu_visuals(&name, port, connected);
        let selected = self.selected_port.as_deref() == Some(name.as_str());
        let is_connected = connected == Some(name.as_str());
        let action_name = name.clone();
        let mut row = div()
            .id(format!("port-menu-row-{index}"))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_port_from_menu(action_name.clone(), cx);
            }))
            .child(div().size(px(7.)).rounded_full().bg(dot))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                            .child(detail),
                    ),
            );
        if selected || is_connected {
            row = row.bg(tool_ui::theme::a(0x7C8CFF14));
        }
        if let Some((label, color)) = state {
            row = row.child(
                div()
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(color))
                    .child(label),
            );
        }
        row.into_any_element()
    }

    fn port_menu_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .border_t_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE))
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                    .child("选择端口后点击“连接”；参数与网络端口在设备面板管理。"),
            )
            .child(mini_button(
                "port-menu-manage",
                "端口与参数",
                false,
                cx.listener(|this, _, _, cx| {
                    this.port_menu_open = false;
                    this.dock.focus_or_open_panel(PanelKind::Devices);
                    this.persist();
                    this.status_message = "已打开“设备”面板".to_owned();
                    cx.notify();
                }),
            ))
    }

    fn select_port_from_menu(&mut self, name: String, cx: &mut Context<Self>) {
        self.port_menu_open = false;
        let already_open = self.view.ports.iter().any(|port| {
            port.label == name
                && (self.port_status(&name).is_some_and(|status| status.open)
                    || self.view.open_ports.iter().any(|open| open == &name))
        });
        let current = self.connected_port();
        if let Some(current) = current.filter(|current| current != &name && !already_open) {
            let _ = self.workbench.dispatch(AppCommand::Disconnect {
                port: PortId::new(current.clone()),
            });
            self.status_message = format!("已断开 {current}，已选择 {name}，点击“连接”打开");
        } else if already_open {
            self.status_message = format!("当前端口：{name}");
        } else {
            self.status_message = format!("已选择端口 {name}，点击“连接”打开");
        }
        self.selected_port = Some(name);
        self.persist();
        cx.notify();
    }
}
