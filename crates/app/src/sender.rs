use super::*;
mod history;

impl Showcase {
    pub(crate) fn collapsed_sender_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sender-expand")
            .flex()
            .items_center()
            .justify_between()
            .h(px(layout::COLLAPSED_SENDER_HEIGHT))
            .flex_shrink_0()
            .px(px(12.))
            .rounded(px(tool_ui::theme::RADIUS_MD))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                    .border_color(tool_ui::theme::c(BORDER_STRONG))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.sender_visible = true;
                this.persist();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(11.5))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(icon(icons::SEND, 12.5, tool_ui::theme::c(TEXT_MUTED)))
                    .child("发送器已折叠"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("展开")
                    .child(icon(icons::CHEVRON_UP, 11.0, tool_ui::theme::c(TEXT_MUTED))),
            )
    }

    pub(crate) fn sender_panel(
        &self,
        window: &mut Window,
        sender_height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(12.))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .child(self.sender_header(cx))
            .child(self.sender_input_area(window, cx))
            .child(self.sender_footer(cx))
            .when(
                self.sender.show_history && !self.settings.send_history.is_empty(),
                |el| el.child(self.sender_history_popup(window, sender_height, cx)),
            )
    }

    pub(crate) fn close_sender_history(&mut self, cx: &mut Context<Self>) {
        if !self.sender.show_history && !self.sender_history_clear_armed {
            return;
        }
        self.sender.show_history = false;
        self.sender_history_scroll = 0;
        self.sender_history_clear_armed = false;
        self.sender_history_search
            .update(cx, |input, cx| input.set_text_silent("", cx));
        cx.notify();
    }

    fn sender_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let target = self.connected_port().unwrap_or_else(|| "未连接".to_owned());
        let history_len = self.settings.send_history.len();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(40.))
            .flex_shrink_0()
            .px(px(12.))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(13.))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child("发送"),
            )
            .child(self.sender_mode_toggle(cx))
            .when(self.sender.hex_mode, |el| {
                el.child(self.sender_hex_strict_toggle(cx))
            })
            .child(self.sender_line_ending_chip(cx))
            .child(chip(
                "send-history-toggle",
                format!("历史 {history_len}"),
                self.sender.show_history,
                cx.listener(|this, _, window, cx| {
                    let just_closed = this
                        .sender_history_closed_at
                        .take()
                        .is_some_and(|at| at.elapsed() < Duration::from_millis(250));
                    if just_closed {
                        cx.notify();
                        return;
                    }
                    if this.sender.show_history {
                        this.close_sender_history(cx);
                    } else if this.settings.send_history.is_empty() {
                        this.status_message = "暂无发送历史".to_owned();
                        cx.notify();
                    } else {
                        this.sender.show_history = true;
                        this.sender_history_scroll = 0;
                        this.sender_history_clear_armed = false;
                        this.sender_history_search
                            .update(cx, |input, cx| input.set_text_silent("", cx));
                        let handle = this.sender_history_search.focus_handle(cx);
                        window.focus(&handle, cx);
                        cx.notify();
                    }
                }),
            ))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(format!("目标：{target}")),
            )
            .child(self.contributions_row("send.toolbar", cx))
            .child(div().flex_1())
            .child(icon_button(
                "send-collapse",
                icons::CHEVRON_DOWN,
                false,
                cx.listener(|this, _, _, cx| {
                    this.sender.show_history = false;
                    this.sender_history_clear_armed = false;
                    this.sender_visible = false;
                    this.persist();
                    cx.notify();
                }),
            ))
    }

    fn sender_mode_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sender = &self.sender;
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(tool_ui::theme::a(0xFFFFFF0A))
            .child(
                div()
                    .id("send-text")
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(!sender.hex_mode, |el| {
                        el.bg(tool_ui::theme::c(BG_SELECTED))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .when(sender.hex_mode, |el| {
                        el.text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    })
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_size(px(11.5))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sender.hex_mode = false;
                        this.settings.sender_hex = false;
                        this.sender_error = None;
                        this.persist();
                        cx.notify();
                    }))
                    .child("文本"),
            )
            .child(
                div()
                    .id("send-hex")
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(sender.hex_mode, |el| {
                        el.bg(tool_ui::theme::c(BG_SELECTED))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .when(!sender.hex_mode, |el| {
                        el.text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    })
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_size(px(11.5))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sender.hex_mode = true;
                        this.settings.sender_hex = true;
                        this.sender_error = None;
                        this.persist();
                        cx.notify();
                    }))
                    .child("HEX"),
            )
    }

    fn sender_hex_strict_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        checkbox(
            "send-hex-strict",
            "严格",
            self.sender.hex_strict,
            cx.listener(|this, _, _, cx| {
                this.sender.hex_strict = !this.sender.hex_strict;
                this.sender_error = None;
                cx.notify();
            }),
        )
    }

    fn sender_line_ending_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "send-line-ending",
            self.sender.line_ending.label(),
            self.sender.line_ending != LineEnding::None,
            cx.listener(|this, _, _, cx| {
                let all = LineEnding::ALL;
                let index = all
                    .iter()
                    .position(|ending| *ending == this.sender.line_ending)
                    .unwrap_or(0);
                this.sender.line_ending = all[(index + 1) % all.len()];
                this.settings.line_ending = this.sender.line_ending;
                this.persist();
                cx.notify();
            }),
        )
    }

    fn sender_input_area(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.sender.input.focus_handle(cx).is_focused(window);
        let border = if focused {
            tool_ui::theme::c(tool_ui::theme::ACCENT)
        } else {
            tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE)
        };
        let fill = if focused {
            tool_ui::theme::c(tool_ui::theme::BG_INPUT)
        } else {
            tool_ui::theme::a(0xFFFFFF06)
        };
        div()
            .id("sender-input")
            .flex()
            .items_start()
            .gap(px(8.))
            .flex_1()
            .min_h(px(0.))
            .mx(px(12.))
            .my(px(8.))
            .overflow_hidden()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(border)
            .bg(fill)
            .when(focused, |el| {
                el.shadow(vec![
                    gpui::BoxShadow::new(
                        px(0.),
                        px(0.),
                        tool_ui::theme::accent_with_alpha(0.28).into(),
                    )
                    .blur_radius(px(8.)),
                ])
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.sender.show_history {
                        this.close_sender_history(cx);
                    }
                    let handle = this.sender.input.focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }),
            )
            .child(self.sender.input.clone())
    }

    fn sender_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(42.))
            .flex_wrap()
            .flex_shrink_0()
            .px(px(12.))
            .py(px(4.))
            .border_t_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.sender_periodic_checkbox(cx))
            .child(self.sender_interval_input(cx))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child("ms"),
            )
            .child(self.sender_signal_controls(cx))
            .child(self.sender_feedback(cx))
            .child(div().flex_1())
            .child(ghost_button(
                "send-clear",
                None,
                "清空",
                cx.listener(|this, _, window, cx| {
                    this.sender
                        .input
                        .update(cx, |input, cx| input.reset(window, cx));
                    this.sender_error = None;
                    cx.notify();
                }),
            ))
            .child(self.sender_submit_button(cx))
    }

    fn sender_feedback(&self, cx: &Context<Self>) -> AnyElement {
        let input = self.sender.input.read(cx).value().to_owned();
        let (live_error, preview) =
            sender_hex_feedback(self.sender.hex_mode, self.sender.hex_strict, &input);
        let error = self.sender_error.clone().or(live_error);
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .when_some(preview, |el, preview| {
                el.child(
                    div()
                        .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(TEXT_MUTED))
                        .child(preview),
                )
            })
            .when_some(error, |el, error| {
                el.child(
                    div()
                        .max_w(px(280.))
                        .min_w(px(0.))
                        .truncate()
                        .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(RED))
                        .child(error),
                )
            })
            .into_any_element()
    }

    fn sender_submit_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let reason = if self.connected_port().is_none() {
            Some("请先连接端口".to_owned())
        } else {
            self.sender_validate_input(cx).err()
        };
        if let Some(reason) = reason {
            let tip = reason.clone();
            return div()
                .id("send-submit")
                .role(Role::Button)
                .aria_label(format!("发送不可用：{reason}"))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(13.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(tool_ui::theme::c(tool_ui::theme::BG_SELECTED))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .opacity(0.6)
                .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                .text_size(px(12.5))
                .tooltip(tooltip_view(tip))
                .child(icons::icon(
                    icons::SEND,
                    13.0,
                    tool_ui::theme::c(TEXT_FAINT),
                ))
                .child("发送")
                .into_any_element();
        }
        primary_button(
            "send-submit",
            icons::SEND,
            "发送",
            cx.listener(|this, _, window, cx| {
                this.submit_send(window, cx);
            }),
        )
        .into_any_element()
    }

    pub(crate) fn sender_validate_input(&self, cx: &Context<Self>) -> Result<(), String> {
        let input = self.sender.input.read(cx).value().to_owned();
        if self.sender.hex_mode {
            let trimmed = input.trim();
            if trimmed.is_empty() {
                return Err("HEX 输入为空".to_owned());
            }
            tool_application::send_plan::decode_hex(trimmed, self.sender.hex_strict)
                .map_err(|error| format!("HEX 解析失败：{error}"))?;
        } else if input.is_empty() {
            return Err("发送内容为空".to_owned());
        }
        Ok(())
    }

    fn sender_periodic_checkbox(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let periodic_label = if self.sender.periodic_enabled {
            format!("周期 #{}", self.sender.periodic_count)
        } else {
            "周期发送".to_owned()
        };
        checkbox(
            "send-periodic",
            periodic_label,
            self.sender.periodic_enabled,
            cx.listener(|this, _, _, cx| {
                this.toggle_periodic(cx);
            }),
        )
    }

    fn toggle_periodic(&mut self, cx: &mut Context<Self>) {
        if self.sender.periodic_enabled {
            self.sender.periodic_enabled = false;
            self.sender.periodic_next = None;
            self.sender_error = None;
            self.status_message = "已停止周期发送".to_owned();
            cx.notify();
            return;
        }
        if self.connected_port().is_none() {
            self.sender_error = Some("周期发送需要已打开的端口".to_owned());
            self.status_message = "周期发送需要已打开的端口".to_owned();
            cx.notify();
            return;
        }
        if self.sender.input.read(cx).value().is_empty() {
            self.sender_error = Some("周期发送已停止：输入为空".to_owned());
            self.status_message = "周期发送已停止：输入为空".to_owned();
            cx.notify();
            return;
        }
        let Some(interval) = self.periodic_interval() else {
            let message = "周期发送间隔必须是 1–86400000 之间的数字".to_owned();
            self.sender_error = Some(message.clone());
            self.status_message = message;
            cx.notify();
            return;
        };
        self.sender.periodic_enabled = true;
        self.sender.periodic_count = 0;
        self.sender.periodic_next = Some(Instant::now() + interval);
        self.sender_error = None;
        self.status_message = "周期发送已启动".to_owned();
        cx.notify();
    }

    fn sender_interval_input(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(26.))
            .px(px(7.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .w(px(68.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let handle = this.periodic_input.focus_handle(cx);
                    window.focus(&handle, cx);
                }),
            )
            .child(self.periodic_input.clone())
    }

    fn sender_signal_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let network_connected = self
            .connected_port()
            .is_some_and(|name| self.is_network_port(&name));
        if network_connected {
            return div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child("网络端口无 DTR/RTS")
                .into_any_element();
        }
        if self.connected_port().is_none() {
            return div()
                .flex()
                .items_center()
                .gap(px(10.))
                .opacity(0.45)
                .text_size(px(11.))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child("DTR")
                .child("RTS")
                .into_any_element();
        }
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(self.sender_dtr_checkbox(cx))
            .child(self.sender_rts_checkbox(cx))
            .into_any_element()
    }

    fn sender_dtr_checkbox(&self, cx: &mut Context<Self>) -> impl IntoElement {
        checkbox(
            "send-dtr",
            "DTR",
            self.serial.dtr,
            cx.listener(|this, _, _, cx| {
                this.toggle_line_signal(true, cx);
            }),
        )
    }

    fn sender_rts_checkbox(&self, cx: &mut Context<Self>) -> impl IntoElement {
        checkbox(
            "send-rts",
            "RTS",
            self.serial.rts,
            cx.listener(|this, _, _, cx| {
                this.toggle_line_signal(false, cx);
            }),
        )
    }

    pub(crate) fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected_port();
        let settings = self.serial_settings();
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .h(px(34.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_t_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(10.5))
            .text_color(tool_ui::theme::c(TEXT_MUTED))
            .child(div().size(px(6.)).rounded_full().bg(tool_ui::theme::c(
                if connected.is_some() {
                    GREEN
                } else {
                    TEXT_FAINT
                },
            )))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(if connected.is_some() {
                        GREEN
                    } else {
                        TEXT_MUTED
                    }))
                    .child(
                        connected
                            .as_deref()
                            .map(|port| self.port_friendly_name(port))
                            .unwrap_or_else(|| "未连接".to_owned()),
                    ),
            )
            .child(if self.active_port_is_network() {
                "WebSocket".to_owned()
            } else {
                format!(
                    "{} {}{}{}",
                    settings.baud_rate,
                    settings.data_bits,
                    parity_label(settings.parity),
                    settings.stop_bits
                )
            })
            .when(
                connected.is_some() && !self.active_port_is_network(),
                |el| {
                    el.child(self.status_signal_button(true, cx))
                        .child(self.status_signal_button(false, cx))
                },
            )
            .child(format!("RX {}", format_bytes(self.rx_bytes)))
            .child(format!("TX {}", format_bytes(self.tx_bytes)))
            .child(format!("{} 行", self.terminal.rows.len()))
            .child(self.contributions_row("status_bar.left", cx))
            .child(div().flex_1())
            .child(self.status_bar_notifications(cx))
            .child(self.contributions_row("status_bar.right", cx))
            .child("v3.0.0 · GPUI")
    }

    fn status_bar_notifications(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let notifications = self.notification_ui.center.current();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .when_some(notifications.first().cloned(), |el, notification| {
                el.child(
                    div()
                        .max_w(px(280.))
                        .truncate()
                        .text_color(tool_ui::theme::c(notifications::notification_color(
                            notification.level,
                        )))
                        .child(notification.text),
                )
            })
            .when(notifications.len() > 1, |el| {
                let hidden = notifications.len() - 1;
                el.child(
                    div()
                        .id("notification-overflow")
                        .role(Role::Button)
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .rounded(px(5.))
                        .px(px(5.))
                        .py(px(2.))
                        .cursor_pointer()
                        .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF10)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notification_ui.overflow_open =
                                !this.notification_ui.overflow_open;
                            cx.notify();
                        }))
                        .child(icon(icons::BELL, 10.0, tool_ui::theme::c(TEXT_MUTED)))
                        .child(format!("{hidden} 条")),
                )
            })
    }

    fn status_signal_button(&self, is_dtr: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let high = if is_dtr {
            self.serial.dtr
        } else {
            self.serial.rts
        };
        let name = if is_dtr { "DTR" } else { "RTS" };
        div()
            .id(if is_dtr { "status-dtr" } else { "status-rts" })
            .role(Role::Button)
            .aria_label(format!("{name} {}", if high { "高" } else { "低" }))
            .px(px(5.))
            .py(px(2.))
            .rounded(px(4.))
            .cursor_pointer()
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .text_color(tool_ui::theme::c(if high { GREEN } else { TEXT_MUTED }))
            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
            .child(format!("{name} {}", if high { "高" } else { "低" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_line_signal(is_dtr, cx);
            }))
    }
}

fn sender_hex_feedback(
    hex_mode: bool,
    strict: bool,
    input: &str,
) -> (Option<String>, Option<String>) {
    if !hex_mode || input.trim().is_empty() {
        return (None, None);
    }
    let trimmed = input.trim();
    let error = tool_application::send_plan::decode_hex(trimmed, strict)
        .err()
        .map(|message| format!("HEX 解析失败：{message}"));
    let preview = tool_application::send_plan::decode_hex(trimmed, false)
        .ok()
        .map(|bytes| format!("HEX: {}", format_hex(&bytes)));
    (error, preview)
}
