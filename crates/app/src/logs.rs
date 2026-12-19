use super::*;

impl Showcase {
    pub(crate) fn logs_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.logs.visible.len();
        let list_height = self.logs.list_height.clone();
        let weak = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.logs_toolbar(cx))
            .child(self.logs_header())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .child(
                        canvas(
                            move |bounds, window, _| {
                                let height = bounds.size.height.as_f32();
                                if (list_height.get() - height).abs() > 0.5 {
                                    list_height.set(height);
                                    let weak = weak.clone();
                                    window.on_next_frame(move |_, cx| {
                                        let _ = weak.update(cx, |_, cx| cx.notify());
                                    });
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        uniform_list(
                            "hardware-log-list",
                            count,
                            cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                                let mut rows = Vec::with_capacity(range.len().min(96));
                                for index in range {
                                    let Some(row_index) = this.logs.visible.get(index).copied()
                                    else {
                                        break;
                                    };
                                    let Some(row) = this.logs.rows.get(row_index) else {
                                        break;
                                    };
                                    rows.push(this.logs_row(row));
                                }
                                rows
                            }),
                        )
                        .track_scroll(&self.logs.scroll)
                        .w_full()
                        .h(px(self.logs.list_height.get())),
                    ),
            )
    }

    fn logs_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.logs.filter;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .children(
                [
                    (LogFilter::All, "log-all", "全部"),
                    (LogFilter::Info, "log-info", "INFO"),
                    (LogFilter::Warn, "log-warn", "WARN"),
                    (LogFilter::Error, "log-error", "ERROR"),
                ]
                .into_iter()
                .map(|(option, id, label)| {
                    chip(
                        id,
                        label,
                        filter == option,
                        cx.listener(move |this, _, _, cx| {
                            this.logs.filter = option;
                            this.logs.dirty_visible = true;
                            this.logs.rebuild_visible();
                            cx.notify();
                        }),
                    )
                }),
            )
            .child(self.logs_search_box(cx))
            .child(div().flex_1())
            .child(self.logs_follow_chip(cx))
            .child(self.logs_export_chip(cx))
            .when(self.log_export_menu, |el| {
                el.child(Self::logs_export_menu_chips(cx))
            })
            .child(link_button(
                "log-clear",
                "清空",
                cx.listener(|this, _, _, cx| {
                    this.logs.clear();
                    cx.notify();
                }),
            ))
    }

    fn logs_search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .w(px(196.))
            .h(px(24.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let handle = this.log_search.focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }),
            )
            .child(self.log_search.clone())
    }

    fn logs_follow_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "log-follow",
            "跟随尾部",
            self.logs.auto_follow,
            cx.listener(|this, _, _, cx| {
                this.logs.auto_follow = !this.logs.auto_follow;
                if this.logs.auto_follow {
                    this.logs.scroll.scroll_to_bottom();
                }
                cx.notify();
            }),
        )
    }

    fn logs_export_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "log-export",
            "导出",
            self.log_export_menu,
            cx.listener(|this, _, _, cx| {
                this.log_export_menu = !this.log_export_menu;
                cx.notify();
            }),
        )
    }

    fn logs_export_menu_chips(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .children(ExportFormat::ALL.into_iter().map(|format| {
                let id = match format {
                    ExportFormat::Txt => "log-export-txt",
                    ExportFormat::Csv => "log-export-csv",
                    ExportFormat::Json => "log-export-json",
                };
                chip(
                    id,
                    format.label(),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.export_logs(format);
                        this.log_export_menu = false;
                        cx.notify();
                    }),
                )
            }))
    }

    fn logs_header(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(14.))
            .py(px(6.))
            .flex_shrink_0()
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
            .text_size(px(10.))
            .text_color(tool_ui::theme::c(TEXT_FAINT))
            .child(div().w(px(86.)).child("时间"))
            .child(div().w(px(48.)).child("级别"))
            .child(div().w(px(108.)).child("来源"))
            .child(div().flex_1().min_w(px(0.)).child("消息"))
    }

    fn logs_row(&self, row: &LogRow) -> Div {
        let (fg, bg) = level_style(row.level);
        div()
            .flex()
            .w_full()
            .items_center()
            .gap(px(9.))
            .h(px(self.settings.monospace_font_size + 15.0))
            .flex_shrink_0()
            .px(px(14.))
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF08)))
            .child(
                div()
                    .w(px(86.))
                    .flex_shrink_0()
                    .truncate()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(row.timestamp.clone()),
            )
            .child(
                div()
                    .w(px(48.))
                    .flex_shrink_0()
                    .child(badge(level_label(row.level), fg, bg)),
            )
            .child(
                div()
                    .w(px(108.))
                    .flex_shrink_0()
                    .truncate()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(row.source.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(self.settings.monospace_font_size))
                    .text_color(tool_ui::theme::c(if row.level == LogLevel::Error {
                        RED
                    } else if row.level == LogLevel::Warn {
                        AMBER
                    } else {
                        TEXT_PRIMARY
                    }))
                    .child(row.message.clone()),
            )
    }
}
