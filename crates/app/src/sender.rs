use super::*;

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
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        card()
            .size_full()
            .rounded(px(8.))
            .child(self.sender_header(cx))
            .when(
                self.sender.show_history && !self.settings.send_history.is_empty(),
                |el| el.child(self.sender_history_list(cx)),
            )
            .child(self.sender_input_area(window, cx))
            .child(self.sender_footer(cx))
    }

    pub(crate) fn sender_required_height(&self, cx: &Context<Self>) -> f32 {
        let input = self.sender.input.read(cx);
        let history_height = if self.sender.show_history {
            layout::sender_history_height(self.settings.send_history.len())
        } else {
            0.0
        };
        layout::sender_required_height(
            input.line_count(),
            input.line_height().as_f32(),
            history_height,
        )
    }

    fn sender_input_min_height(&self, cx: &Context<Self>) -> f32 {
        let input = self.sender.input.read(cx);
        layout::sender_input_required_height(input.line_count(), input.line_height().as_f32())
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
                    .text_size(px(12.))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child("发送"),
            )
            .child(self.sender_mode_toggle(cx))
            .child(self.sender_line_ending_chip(cx))
            .child(chip(
                "send-history-toggle",
                format!("历史 {history_len}"),
                self.sender.show_history,
                cx.listener(|this, _, _, cx| {
                    this.sender.show_history = !this.sender.show_history;
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("目标：{target}")),
            )
            .child(self.contributions_row("send.toolbar", cx))
            .child(ghost_button(
                "send-history-clear",
                None,
                "清历史",
                cx.listener(|this, _, _, cx| {
                    this.settings.send_history.clear();
                    this.sender.show_history = false;
                    this.persist();
                    this.status_message = "已清空发送历史".to_owned();
                    cx.notify();
                }),
            ))
            .child(div().flex_1())
            .child(icon_button(
                "send-collapse",
                icons::CHEVRON_DOWN,
                false,
                cx.listener(|this, _, _, cx| {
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
            .rounded(px(7.))
            .bg(tool_ui::theme::a(0xFFFFFF06))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .id("send-text")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(!sender.hex_mode, |el| {
                        el.bg(tool_ui::theme::c(BG_ELEVATED))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .when(sender.hex_mode, |el| {
                        el.text_color(tool_ui::theme::c(TEXT_MUTED))
                    })
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_size(px(11.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sender.hex_mode = false;
                        this.settings.sender_hex = false;
                        this.persist();
                        cx.notify();
                    }))
                    .child("文本"),
            )
            .child(
                div()
                    .id("send-hex")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(sender.hex_mode, |el| {
                        el.bg(tool_ui::theme::c(BG_ELEVATED))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .when(!sender.hex_mode, |el| {
                        el.text_color(tool_ui::theme::c(TEXT_MUTED))
                    })
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_size(px(11.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sender.hex_mode = true;
                        this.settings.sender_hex = true;
                        this.persist();
                        cx.notify();
                    }))
                    .child("HEX"),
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

    fn sender_history_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .id("sender-history-scroll")
            .max_h(px(92.))
            .min_h(px(0.))
            .flex_shrink(1.0)
            .overflow_y_scroll()
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .bg(tool_ui::theme::a(0xFFFFFF03))
            .children(
                self.settings
                    .send_history
                    .iter()
                    .rev()
                    .enumerate()
                    .map(|(index, item)| {
                        let value = item.clone();
                        div()
                            .id(("send-history-row", index))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .h(px(layout::SENDER_HISTORY_ROW_HEIGHT))
                            .flex_shrink_0()
                            .px(px(12.))
                            .cursor_pointer()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.sender.input.update(cx, |input, cx| {
                                    input.set_value(value.clone(), window, cx);
                                });
                                this.sender.show_history = false;
                                cx.notify();
                            }))
                            .child(div().flex_1().min_w(px(0.)).truncate().child(item.clone()))
                    }),
            )
    }

    fn sender_input_area(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.sender.input.focus_handle(cx).is_focused(window);
        let min_height = self.sender_input_min_height(cx);
        let mut focus_line = tool_ui::theme::c(tool_ui::theme::ACCENT);
        focus_line.a = 0.55;
        let border = if focused {
            focus_line
        } else {
            tool_ui::theme::c(tool_ui::theme::BORDER)
        };
        let fill = if focused {
            tool_ui::theme::c(tool_ui::theme::BG_INPUT)
        } else {
            tool_ui::theme::a(0xFFFFFF05)
        };
        div()
            .id("sender-input")
            .flex()
            .items_start()
            .gap(px(8.))
            .flex_1()
            .min_h(px(min_height))
            .mx(px(12.))
            .my(px(layout::SENDER_INPUT_MARGIN_Y * 0.5))
            .overflow_hidden()
            .px(px(12.))
            .py(px(layout::SENDER_INPUT_PADDING_Y * 0.5))
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(fill)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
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
            .bg(tool_ui::theme::a(0xFFFFFF03))
            .child(self.sender_periodic_checkbox(cx))
            .child(self.sender_interval_input(cx))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child("ms"),
            )
            .child(self.sender_dtr_checkbox(cx))
            .child(self.sender_rts_checkbox(cx))
            .child(div().flex_1())
            .child(ghost_button(
                "send-clear",
                None,
                "清空",
                cx.listener(|this, _, window, cx| {
                    this.sender
                        .input
                        .update(cx, |input, cx| input.reset(window, cx));
                    cx.notify();
                }),
            ))
            .child(primary_button(
                "send-submit",
                icons::SEND,
                "发送",
                cx.listener(|this, _, window, cx| {
                    this.submit_send(window, cx);
                }),
            ))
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
            self.status_message = "已停止周期发送".to_owned();
            cx.notify();
            return;
        }
        if self.connected_port().is_none() {
            self.status_message = "周期发送需要已打开的端口".to_owned();
            cx.notify();
            return;
        }
        if self.sender.input.read(cx).value().trim().is_empty() {
            self.status_message = "周期发送已停止：输入为空".to_owned();
            cx.notify();
            return;
        }
        let Some(interval) = self.periodic_interval() else {
            self.status_message = "周期发送间隔必须是 1–86400000 之间的数字".to_owned();
            cx.notify();
            return;
        };
        self.sender.periodic_enabled = true;
        self.sender.periodic_count = 0;
        self.sender.periodic_next = Some(Instant::now() + interval);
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
                    .child(connected.unwrap_or_else(|| "未连接".to_owned())),
            )
            .child(format!(
                "{} {}{}{}",
                settings.baud_rate,
                settings.data_bits,
                parity_label(settings.parity),
                settings.stop_bits
            ))
            .child(format!("RX {}", format_bytes(self.rx_bytes)))
            .child(format!("TX {}", format_bytes(self.tx_bytes)))
            .child(format!("{} 行", self.terminal.rows.len()))
            .child(self.contributions_row("status_bar.left", cx))
            .child(div().flex_1())
            .child(
                div()
                    .max_w(px(300.))
                    .truncate()
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(self.status_message.clone()),
            )
            .child(self.contributions_row("status_bar.right", cx))
            .child("v3.0.0 · GPUI")
    }
}
