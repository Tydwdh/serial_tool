use super::*;

impl Showcase {
    pub(crate) fn terminal_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.terminal.visible.len();
        let list_height = self.terminal.list_height.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.terminal_toolbar(cx))
            .child(self.terminal_header())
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
                                    window.refresh();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        uniform_list(
                            "hardware-terminal-list",
                            count,
                            cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                                let mut rows = Vec::with_capacity(range.len().min(96));
                                for index in range {
                                    let Some(row_index) = this.terminal.visible.get(index).copied()
                                    else {
                                        break;
                                    };
                                    let Some(row) = this.terminal.rows.get(row_index) else {
                                        break;
                                    };
                                    rows.push(this.terminal_row(row));
                                }
                                rows
                            }),
                        )
                        .track_scroll(&self.terminal.scroll)
                        .w_full()
                        .h(px(self.terminal.list_height.get())),
                    ),
            )
    }

    fn terminal_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.terminal.filter;
        let show_hex = self.terminal.show_hex;
        let auto_follow = self.terminal.auto_follow;
        let total = self.terminal.rows.len();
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
            .child(self.terminal_filter_tabs(filter, cx))
            .child(chip(
                "term-hex",
                "HEX",
                show_hex,
                cx.listener(|this, _, _, cx| {
                    this.terminal.show_hex = !this.terminal.show_hex;
                    cx.notify();
                }),
            ))
            .child(self.terminal_search_box(cx))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("{} 行 / 上限 {}", total, self.terminal.max_rows)),
            )
            .child(div().flex_1())
            .child(chip(
                "term-follow",
                "跟随尾部",
                auto_follow,
                cx.listener(|this, _, _, cx| {
                    this.terminal.auto_follow = !this.terminal.auto_follow;
                    if this.terminal.auto_follow {
                        this.terminal.scroll.scroll_to_bottom();
                    }
                    cx.notify();
                }),
            ))
            .child(chip(
                "term-export",
                "导出",
                self.term_export_menu,
                cx.listener(|this, _, _, cx| {
                    this.term_export_menu = !this.term_export_menu;
                    cx.notify();
                }),
            ))
            .when(self.term_export_menu, |el| {
                el.child(Self::terminal_export_menu_chips(cx))
            })
            .child(link_button(
                "term-clear",
                "清空",
                cx.listener(|this, _, _, cx| {
                    this.serial_lines.clear();
                    this.terminal.clear();
                    cx.notify();
                }),
            ))
    }

    fn terminal_filter_tabs(&self, filter: TermFilter, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(7.))
            .bg(tool_ui::theme::a(0xFFFFFF06))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .children(
                [TermFilter::All, TermFilter::Rx, TermFilter::Tx]
                    .into_iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let id = match index {
                            0 => "term-all",
                            1 => "term-rx",
                            _ => "term-tx",
                        };
                        chip(
                            id,
                            option.label(),
                            filter == option,
                            cx.listener(move |this, _, _, cx| {
                                this.terminal.filter = option;
                                this.terminal.dirty_visible = true;
                                this.terminal.rebuild_visible();
                                cx.notify();
                            }),
                        )
                    }),
            )
    }

    fn terminal_search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    let handle = this.term_search.focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }),
            )
            .child(self.term_search.clone())
    }

    fn terminal_export_menu_chips(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .children(ExportFormat::ALL.into_iter().map(|format| {
                let id = match format {
                    ExportFormat::Txt => "term-export-txt",
                    ExportFormat::Csv => "term-export-csv",
                    ExportFormat::Json => "term-export-json",
                };
                chip(
                    id,
                    format.label(),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.export_terminal(format);
                        this.term_export_menu = false;
                        cx.notify();
                    }),
                )
            }))
    }

    fn terminal_header(&self) -> impl IntoElement {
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
            .child(div().w(px(54.)).child("端口"))
            .child(div().w(px(38.)).child("方向"))
            .child(div().flex_1().min_w(px(0.)).child("内容"))
    }

    fn terminal_row(&self, row: &TermRow) -> Div {
        let (fg, bg, body_color) = match row.direction {
            Direction::Tx => (ACCENT_SOFT, 0x7C8CFF1F, ACCENT_SOFT),
            Direction::Rx => (CYAN, 0x5EEAD41A, TEXT_PRIMARY),
            Direction::Internal => (TEXT_MUTED, 0xFFFFFF0A, TEXT_SECONDARY),
        };
        let dir_label = match row.direction {
            Direction::Rx => "RX",
            Direction::Tx => "TX",
            Direction::Internal => "SYS",
        };
        let body = if self.terminal.show_hex {
            row.hex.clone()
        } else {
            row.text.clone()
        };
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
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(row.timestamp.clone()),
            )
            .child(
                div()
                    .w(px(54.))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(short_port(&row.port)),
            )
            .child(
                div()
                    .w(px(38.))
                    .flex_shrink_0()
                    .child(badge(dir_label, fg, bg)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(self.settings.monospace_font_size))
                    .text_color(tool_ui::theme::c(body_color))
                    .child(body),
            )
    }

    pub(crate) fn spawn_export(
        &self,
        title: &'static str,
        name_prefix: &'static str,
        format: ExportFormat,
        content: String,
        count: usize,
    ) {
        let tx = self.export_tx.clone();
        std::thread::spawn(move || {
            let Some(path) = export::pick_export_path(title, name_prefix, format) else {
                let _ = tx.send(Ok("已取消导出".to_owned()));
                return;
            };
            let result = match std::fs::write(&path, content) {
                Ok(()) => Ok(format!("已导出 {count} 条到 {}", path.display())),
                Err(error) => Err(format!("导出失败：{error}")),
            };
            let _ = tx.send(result);
        });
    }

    pub(crate) fn export_terminal(&mut self, format: ExportFormat) {
        let rows: Vec<export::TerminalExportRow> = self
            .terminal
            .visible
            .iter()
            .filter_map(|index| self.terminal.rows.get(*index))
            .map(|row| export::TerminalExportRow {
                time: row.timestamp.clone(),
                port: row.port.clone(),
                direction: match row.direction {
                    Direction::Rx => "RX",
                    Direction::Tx => "TX",
                    Direction::Internal => "SYS",
                },
                text: row.text.clone(),
                hex: row.hex.clone(),
            })
            .collect();
        let content = export::export_terminal(&rows, format, self.terminal.show_hex);
        self.spawn_export(
            "导出接收数据为",
            "serial-export",
            format,
            content,
            rows.len(),
        );
        self.status_message = "正在选择导出位置…".to_owned();
    }

    pub(crate) fn export_logs(&mut self, format: ExportFormat) {
        let rows: Vec<export::LogExportRow> = self
            .logs
            .visible
            .iter()
            .filter_map(|index| self.logs.rows.get(*index))
            .map(|row| export::LogExportRow {
                time: row.timestamp.clone(),
                level: level_label(row.level),
                source: row.source.clone(),
                message: row.message.clone(),
            })
            .collect();
        let content = export::export_logs(&rows, format);
        self.spawn_export("导出日志为", "log-export", format, content, rows.len());
        self.status_message = "正在选择导出位置…".to_owned();
    }
}
