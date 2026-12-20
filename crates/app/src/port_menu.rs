use super::*;

impl Showcase {
    pub(crate) fn port_menu(&self, cx: &mut Context<Self>, width: Pixels) -> impl IntoElement {
        let rows: Vec<AnyElement> = if self.view.ports.is_empty() {
            vec![
                div()
                    .px(px(9.))
                    .py(px(8.))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                    .child("未发现可用端口")
                    .into_any_element(),
            ]
        } else {
            let connected = self.connected_port();
            self.view
                .ports
                .iter()
                .enumerate()
                .map(|(index, port)| self.port_menu_row(index, port, connected.as_deref(), cx))
                .collect()
        };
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
                this.close_port_menu(cx);
            }))
            .child(
                div()
                    .id("port-menu-list")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    pub(crate) fn close_port_menu(&mut self, cx: &mut Context<Self>) {
        self.port_menu_open = false;
        self.port_menu_closed_at = Some(Instant::now());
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
        let selected = self.selected_port.as_deref() == Some(id.as_str());
        let (dot, state, color, active) = self.port_menu_visuals(&id, port, connected, selected);
        let action_name = id.clone();
        let mut row = div()
            .id(format!("port-menu-row-{index}"))
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .px(px(8.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_port_from_menu(action_name.clone(), cx);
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
            tool_platform::PortKind::Ssh => "SSH",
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

    fn select_port_from_menu(&mut self, name: String, cx: &mut Context<Self>) {
        self.port_menu_open = false;
        self.port_menu_closed_at = None;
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
        cx.notify();
    }
}
