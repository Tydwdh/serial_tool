use super::*;
use crate::terminal_text::TerminalTextBounds;
use gpui::{HighlightStyle, StyledText};

impl Showcase {
    pub(crate) fn terminal_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let geometry = self.terminal_geometry_canvas(cx);
        let list_area = self.terminal_list_area(cx);
        let list_area = list_area.child(geometry);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.terminal_toolbar(cx))
            .child(self.terminal_header())
            .child(list_area)
            .when_some(self.terminal.ctx_menu, |el, menu| {
                el.child(self.terminal_context_menu_popover(menu, cx))
            })
    }

    fn terminal_geometry_canvas(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list_height = self.terminal.list_height.clone();
        let list_left = self.terminal.list_left.clone();
        let char_width = self.terminal.char_width.clone();
        let weak = cx.weak_entity();
        let mono_size = self.settings.monospace_font_size;
        canvas(
            move |bounds, window, _| {
                list_left.set(bounds.origin.x.as_f32());
                let height = bounds.size.height.as_f32();
                let mut refresh = false;
                if (list_height.get() - height).abs() > 0.5 {
                    list_height.set(height);
                    refresh = true;
                }
                if char_width.get() <= 0.0 {
                    let run = gpui::TextRun {
                        len: 10,
                        font: tool_ui::theme::mono_font(FontWeight::NORMAL),
                        color: gpui::black(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let width = window
                        .text_system()
                        .shape_line("0000000000".into(), px(mono_size), &[run], None)
                        .width()
                        .as_f32()
                        / 10.0;
                    char_width.set(width.max(4.0));
                    refresh = true;
                }
                if refresh {
                    let weak = weak.clone();
                    window.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    fn terminal_list_area(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let count = self.terminal.visible.len();
        let focus = self.terminal.focus.clone();
        let focus_right = focus.clone();
        let text_bounds = self.terminal_text_bounds();
        let mut list_area = div()
            .id("terminal-list")
            .role(Role::List)
            .aria_label("接收区")
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _, cx| this.terminal_mouse_up(cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(focus) = focus_right.as_ref() {
                        window.focus(focus, cx);
                    }
                    cx.stop_propagation();
                    this.terminal_right_click_blank(event.position, cx);
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.));
        if count > 0 {
            list_area = list_area.child(
                uniform_list(
                    "hardware-terminal-list",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let mut rows = Vec::with_capacity(range.len().min(96));
                        for index in range {
                            let Some(row_index) = this.terminal.visible.get(index).copied() else {
                                break;
                            };
                            let Some(row) = this.terminal.rows.get(row_index) else {
                                break;
                            };
                            rows.push(this.terminal_row(index, row, text_bounds, cx));
                        }
                        rows
                    }),
                )
                .track_scroll(&self.terminal.scroll)
                .w_full()
                .h(px(self.terminal.list_height.get())),
            );
        } else {
            list_area = list_area.child(self.terminal_empty_state());
        }
        if let Some(focus) = focus {
            list_area = list_area
                .track_focus(&focus)
                .on_key_down(cx.listener(Self::terminal_key_down))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _event: &MouseUpEvent, _, cx| this.terminal_mouse_up(cx)),
                );
        }
        list_area
    }

    fn terminal_empty_state(&self) -> Div {
        if self.terminal.rows.is_empty() {
            if self.connected_port().is_some() {
                empty_state(
                    icons::ACTIVITY,
                    "等待接收数据",
                    "发送指令或等待设备返回数据",
                )
            } else {
                empty_state(
                    icons::TERMINAL,
                    "暂无接收数据",
                    "连接串口后，收发数据会显示在这里",
                )
            }
        } else {
            empty_state(icons::SEARCH, "无匹配数据", "试着清除搜索或方向筛选")
        }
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
                    this.terminal.text_selection.clear();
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
            .when(self.terminal.selection.selected_count() > 0, |el| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(CYAN))
                        .child(format!(
                            "已选 {} 行",
                            self.terminal.selection.selected_count()
                        )),
                )
            })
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
            .child(self.terminal_clear_button(cx))
    }

    fn terminal_clear_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self
            .terminal
            .clear_armed_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        link_button(
            "term-clear",
            if armed { "确认清空" } else { "清空" },
            cx.listener(|this, _, _, cx| this.terminal_request_clear(cx)),
        )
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
                                this.terminal.text_selection.clear();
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

    fn terminal_row(
        &self,
        index: usize,
        row: &TermRow,
        text_bounds: Option<TerminalTextBounds>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (fg, bg, body_color) = match row.direction {
            Direction::Tx => (ACCENT_SOFT, ACCENT_SOFT_BG, ACCENT_SOFT),
            Direction::Rx => (CYAN, CYAN_SOFT_BG, TEXT_PRIMARY),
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
        let selected = self.terminal.selection.is_selected(row.id);
        let nav_bg = self.terminal_navigation_bg(row.id);
        let text_range = self.terminal_text_range_for_row(text_bounds, index, row.id);
        let focus = self.terminal.focus.clone();
        let focus_left = focus.clone();
        let focus_right = focus;
        let row_id = row.id;
        div()
            .flex()
            .w_full()
            .items_center()
            .gap(px(9.))
            .h(px(self.settings.monospace_font_size + 15.0))
            .flex_shrink_0()
            .px(px(14.))
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF08)))
            .when(selected, |el| {
                el.bg(tool_ui::theme::accent_with_alpha(0.16))
            })
            .when_some(nav_bg, |el, bg| el.bg(bg))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(focus) = focus_left.as_ref() {
                        window.focus(focus, cx);
                    }
                    this.terminal_row_mouse_down(index, row_id, event, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                if this.terminal_row_pointer_move(index, row_id, event.position) {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(focus) = focus_right.as_ref() {
                        window.focus(focus, cx);
                    }
                    cx.stop_propagation();
                    this.terminal_right_click(row_id, event.position, cx);
                }),
            )
            .child(self.terminal_time_cell(&row.timestamp))
            .child(self.terminal_port_cell(&row.port))
            .child(self.terminal_direction_cell(dir_label, fg, bg))
            .child(self.terminal_body_cell(body, body_color, text_range))
    }

    fn terminal_time_cell(&self, timestamp: &str) -> Div {
        div()
            .w(px(86.))
            .flex_shrink_0()
            .truncate()
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(10.5))
            .text_color(tool_ui::theme::c(TEXT_FAINT))
            .child(timestamp.to_owned())
    }

    fn terminal_port_cell(&self, port: &str) -> Div {
        div()
            .w(px(54.))
            .flex_shrink_0()
            .truncate()
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(10.))
            .text_color(tool_ui::theme::c(TEXT_MUTED))
            .child(short_port(port))
    }

    pub(crate) fn terminal_invalidate_text_metrics(&self) {
        self.terminal.char_width.set(0.0);
    }

    fn terminal_direction_cell(&self, label: &'static str, fg: u32, bg: u32) -> Div {
        div().w(px(38.)).flex_shrink_0().child(badge(label, fg, bg))
    }

    fn terminal_body_cell(
        &self,
        body: String,
        body_color: u32,
        text_range: Option<std::ops::Range<usize>>,
    ) -> Div {
        let cell = div()
            .flex_1()
            .min_w(px(0.))
            .truncate()
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(self.settings.monospace_font_size))
            .text_color(tool_ui::theme::c(body_color));
        if let Some(range) = text_range {
            cell.child(
                StyledText::new(body)
                    .with_highlights([(
                        range,
                        HighlightStyle {
                            background_color: Some(tool_ui::theme::accent_with_alpha(0.30).into()),
                            ..Default::default()
                        },
                    )])
                    .into_any_element(),
            )
        } else {
            cell.child(body)
        }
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
