use super::*;
use crate::terminal_text::TerminalTextBounds;
use gpui::{HighlightStyle, StyledText};

pub(crate) fn terminal_row_hover_enabled(
    selected: bool,
    has_nav_highlight: bool,
    has_text_selection: bool,
) -> bool {
    !selected && !has_nav_highlight && !has_text_selection
}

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
        let list_width = self.terminal.list_width.clone();
        let list_left = self.terminal.list_left.clone();
        let list_top = self.terminal.list_top.clone();
        let char_width = self.terminal.char_width.clone();
        let scroll = self.terminal.scroll.clone();
        let weak = cx.weak_entity();
        let mono_size = self.settings.monospace_font_size;
        canvas(
            move |bounds, window, _| {
                list_left.set(bounds.origin.x.as_f32());
                list_top.set(bounds.origin.y.as_f32());
                let height = bounds.size.height.as_f32();
                let mut refresh = false;
                if (list_height.get() - height).abs() > 0.5 {
                    list_height.set(height);
                    refresh = true;
                }
                let width = bounds.size.width.as_f32();
                if (list_width.get() - width).abs() > 0.5 {
                    list_width.set(width);
                    scroll.remeasure();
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
                cx.listener(|this, _event: &MouseUpEvent, _, cx| {
                    this.terminal_scrollbar_drag_end(cx);
                    this.terminal_mouse_up(cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _, cx| {
                    this.terminal_scrollbar_drag_end(cx);
                    this.terminal_mouse_up(cx);
                }),
            )
            .on_mouse_move(cx.listener(Self::terminal_scrollbar_mouse_move))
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
            let weak = cx.weak_entity();
            let scroll = self.terminal.scroll.clone();
            list_area = list_area.child(
                list(scroll, move |index, _window, cx| {
                    let weak_for_row = weak.clone();
                    weak.read_with(cx, |this, _| {
                        let Some(row_index) = this.terminal.visible.get(index).copied() else {
                            return div().into_any_element();
                        };
                        let Some(row) = this.terminal.rows.get(row_index) else {
                            return div().into_any_element();
                        };
                        this.terminal_row(index, row, text_bounds, weak_for_row.clone())
                            .into_any_element()
                    })
                    .unwrap_or_else(|_| div().into_any_element())
                })
                .flex_1()
                .min_h(px(0.))
                .w_full(),
            );
        } else {
            list_area = list_area.child(self.terminal_empty_state());
        }
        list_area = list_area.child(self.terminal_scrollbar(cx));
        if let Some(focus) = focus {
            list_area = list_area
                .track_focus(&focus)
                .on_key_down(cx.listener(Self::terminal_key_down));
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
            .child(self.terminal_view_chips(cx))
            .child(self.terminal_search_controls(cx))
            .child(self.terminal_count_labels())
            .child(div().flex_1())
            .child(self.terminal_toolbar_actions(cx))
    }

    fn terminal_view_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.terminal.filter;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.terminal_filter_tabs(filter, cx))
            .child(self.terminal_mode_chip("term-text", "文本", TerminalMode::Text, cx))
            .child(self.terminal_mode_chip("term-hex", "HEX", TerminalMode::Hex, cx))
            .child(self.terminal_mode_chip("term-raw", "原始", TerminalMode::Raw, cx))
    }

    fn terminal_mode_chip(
        &self,
        id: &'static str,
        label: &'static str,
        mode: TerminalMode,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.terminal.view_mode == mode;
        let aria = if active {
            format!("{label}视图，当前")
        } else {
            format!("切换到{label}视图")
        };
        chip(
            id,
            label,
            active,
            cx.listener(move |this, _, window, cx| {
                if this.terminal.view_mode != mode {
                    this.terminal.view_mode = mode;
                    this.terminal.clear_armed_at = None;
                    this.terminal.text_selection.clear();
                    this.terminal.scroll.remeasure();
                }
                this.restore_focus_before_pointer_down(window, cx);
                cx.notify();
            }),
        )
        .aria_label(aria)
    }

    fn terminal_search_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.terminal.filter;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.terminal_search_box(cx))
            .child(
                chip(
                    "term-case",
                    "Aa",
                    self.terminal.case_sensitive,
                    cx.listener(|this, _, window, cx| {
                        this.terminal.case_sensitive = !this.terminal.case_sensitive;
                        this.terminal.clear_armed_at = None;
                        this.terminal.dirty_visible = true;
                        this.terminal.rebuild_visible();
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if self.terminal.case_sensitive {
                    "区分大小写，当前开启"
                } else {
                    "区分大小写，当前关闭"
                })
                .tooltip(tooltip_view("区分大小写（Aa）".to_owned())),
            )
            .when(
                !self.terminal.query.is_empty() || filter != TermFilter::All,
                |el| {
                    el.child(link_button(
                        "term-clear-filters",
                        "清除筛选",
                        cx.listener(|this, _, window, cx| {
                            this.terminal_clear_filters(cx);
                            this.restore_focus_before_pointer_down(window, cx);
                        }),
                    ))
                },
            )
            .when(self.terminal.invalid_regex, |el| {
                el.child(
                    div()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(AMBER))
                        .child("正则无效，已按字面量"),
                )
            })
    }

    fn terminal_count_labels(&self) -> impl IntoElement {
        let total = self.terminal.rows.len();
        let selected = self.terminal.selection.selected_count();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("{} 行 / 上限 {}", total, self.terminal.max_rows)),
            )
            .when(selected > 0, |el| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(CYAN))
                        .child(format!("已选 {selected} 行")),
                )
            })
    }

    fn terminal_toolbar_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let auto_follow = self.terminal.auto_follow;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(chip(
                "term-follow",
                "跟随尾部",
                auto_follow,
                cx.listener(|this, _, window, cx| {
                    this.terminal.auto_follow = !this.terminal.auto_follow;
                    this.terminal.follow_paused_by_scroll = false;
                    if this.terminal.auto_follow {
                        this.terminal.scroll.set_follow_mode(FollowMode::Tail);
                        this.terminal.scroll.scroll_to_end();
                    } else {
                        this.terminal.scroll.set_follow_mode(FollowMode::Normal);
                    }
                    this.restore_focus_before_pointer_down(window, cx);
                    cx.notify();
                }),
            ))
            .child(chip(
                "term-export",
                "导出",
                self.term_export_menu,
                cx.listener(|this, _, window, cx| {
                    this.term_export_menu = !this.term_export_menu;
                    this.restore_focus_before_pointer_down(window, cx);
                    cx.notify();
                }),
            ))
            .when(self.term_export_menu, |el| {
                el.child(Self::terminal_export_menu_chips(cx))
            })
            .child(self.terminal_clear_button(cx))
    }

    pub(crate) fn terminal_clear_filters(&mut self, cx: &mut Context<Self>) {
        self.terminal.clear_armed_at = None;
        self.terminal.query.clear();
        self.terminal.case_sensitive = false;
        self.terminal.filter = TermFilter::All;
        self.terminal.invalid_regex = false;
        self.terminal.text_selection.clear();
        self.terminal.dirty_visible = true;
        self.terminal.rebuild_visible();
        self.term_export_menu = false;
        self.term_search
            .update(cx, |input, cx| input.set_text_silent("", cx));
        cx.notify();
    }

    fn terminal_clear_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self
            .terminal
            .clear_armed_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        link_button(
            "term-clear",
            if armed { "确认清空" } else { "清空" },
            cx.listener(|this, _, window, cx| {
                this.terminal_request_clear(cx);
                this.restore_focus_before_pointer_down(window, cx);
            }),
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
                            cx.listener(move |this, _, window, cx| {
                                this.terminal.filter = option;
                                this.terminal.clear_armed_at = None;
                                this.terminal.text_selection.clear();
                                this.terminal.dirty_visible = true;
                                this.terminal.rebuild_visible();
                                this.restore_focus_before_pointer_down(window, cx);
                                cx.notify();
                            }),
                        )
                        .aria_label(if filter == option {
                            format!("{}，当前方向筛选", option.label())
                        } else {
                            format!("切换到方向筛选 {}", option.label())
                        })
                    }),
            )
    }

    fn terminal_search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("term-search-box")
            .tooltip(tooltip_view(
                search::SearchQuery::hover_hint(self.terminal.invalid_regex).to_owned(),
            ))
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
                    window.prevent_default();
                    this.term_export_menu = false;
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
                    cx.listener(move |this, _, window, cx| {
                        this.export_terminal(format);
                        this.term_export_menu = false;
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
            }))
    }

    fn terminal_header(&self) -> impl IntoElement {
        let hex_mode = self.terminal.view_mode == TerminalMode::Hex;
        let font_size = self.settings.monospace_font_size;
        let (time_w, port_w, dir_w) = crate::terminal_text::terminal_column_widths(font_size);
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
            .text_size(px(font_size))
            .text_color(tool_ui::theme::c(TEXT_FAINT))
            .child(div().w(px(time_w)).flex_shrink_0().child("时间"))
            .child(div().w(px(port_w)).flex_shrink_0().child("端口"))
            .child(div().w(px(dir_w)).flex_shrink_0().child("方向"))
            .when(hex_mode, |el| {
                el.child(
                    div()
                        .w(px(TERMINAL_HEX_COLUMN_WIDTH))
                        .min_w(px(0.))
                        .child("HEX 内容"),
                )
                .child(div().flex_1().min_w(px(0.)).child("UTF-8 预览"))
            })
            .when(!hex_mode, |el| {
                el.child(div().flex_1().min_w(px(0.)).child("内容"))
            })
    }

    fn terminal_row(
        &self,
        index: usize,
        row: &TermRow,
        text_bounds: Option<TerminalTextBounds>,
        weak: gpui::WeakEntity<Showcase>,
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
        let body = self.terminal.view_mode.content(row).into_owned();
        let preview = (self.terminal.view_mode == TerminalMode::Hex)
            .then(|| format_terminal_text(strip_terminal_line_ending(&row.text)));
        let selected = self.terminal.selection.is_selected(row.id);
        let nav_bg = self.terminal_navigation_bg(row.id);
        let text_range = self.terminal_text_range_for_row(text_bounds, index, row.id);
        let focus = self.terminal.focus.clone();
        let focus_left = focus.clone();
        let focus_right = focus.clone();
        let row_id = row.id;
        let font_size = self.settings.monospace_font_size;
        let (time_w, port_w, dir_w) = crate::terminal_text::terminal_column_widths(font_size);
        let weak_left = weak.clone();
        let weak_move = weak.clone();
        let weak_right = weak;
        let row = div()
            .relative()
            .flex()
            .w_full()
            .items_start()
            .gap(px(9.))
            .py(px(7.))
            .flex_shrink_0()
            .px(px(14.))
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let _ = weak_left.update(cx, |this, cx| {
                    if let Some(focus) = focus_left.as_ref() {
                        window.focus(focus, cx);
                    }
                    window.prevent_default();
                    this.terminal_row_mouse_down(index, row_id, event, cx);
                });
            })
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let _ = weak_move.update(cx, |this, cx| {
                    if this.terminal.scroll.is_scrollbar_dragging() {
                        return;
                    }
                    if this.terminal_row_pointer_move(index, row_id, event.position) {
                        cx.notify();
                    }
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                let _ = weak_right.update(cx, |this, cx| {
                    if let Some(focus) = focus_right.as_ref() {
                        window.focus(focus, cx);
                    }
                    cx.stop_propagation();
                    this.terminal_right_click(row_id, event.position, cx);
                });
            })
            .child(record_row_bounds(row_id, self.terminal.row_bounds.clone()))
            .child(self.terminal_time_cell(&row.timestamp, time_w))
            .child(self.terminal_port_cell(&row.port, row.id, port_w))
            .child(self.terminal_direction_cell(dir_label, fg, bg, dir_w))
            .child(self.terminal_body_cell(body, body_color, text_range, preview));
        self.terminal_row_surface(row, selected, nav_bg)
    }

    fn terminal_row_surface(&self, row: Div, selected: bool, nav_bg: Option<gpui::Rgba>) -> Div {
        let hover = terminal_row_hover_enabled(
            selected,
            nav_bg.is_some(),
            self.terminal.text_selection.points().is_some(),
        );
        if let Some(bg) = nav_bg {
            row.bg(bg)
        } else if selected {
            row.bg(tool_ui::theme::accent_with_alpha(0.16))
        } else if hover {
            row.hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF08)))
        } else {
            row
        }
    }

    fn terminal_time_cell(&self, timestamp: &str, width: f32) -> Div {
        div()
            .w(px(width))
            .flex_shrink_0()
            .truncate()
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(self.settings.monospace_font_size))
            .text_color(tool_ui::theme::c(TEXT_FAINT))
            .child(timestamp.to_owned())
    }

    fn terminal_port_cell(&self, port: &str, row_id: u64, width: f32) -> impl IntoElement {
        let display = short_port_display(port, &self.settings.port_aliases);
        let shortened = display != port;
        let cell = div()
            .id(("term-port", row_id))
            .w(px(width))
            .flex_shrink_0()
            .truncate()
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(self.settings.monospace_font_size))
            .text_color(tool_ui::theme::c(TEXT_MUTED));
        if shortened {
            cell.tooltip(tooltip_view(format!("完整端口：{port}")))
                .child(display)
        } else {
            cell.child(display)
        }
    }

    pub(crate) fn terminal_invalidate_text_metrics(&self) {
        self.terminal.char_width.set(0.0);
    }

    fn terminal_direction_cell(&self, label: &'static str, fg: u32, bg: u32, width: f32) -> Div {
        div().w(px(width)).flex_shrink_0().child(badge_sized(
            label,
            fg,
            bg,
            px(self.settings.monospace_font_size),
        ))
    }

    fn terminal_body_cell(
        &self,
        body: String,
        body_color: u32,
        text_range: Option<std::ops::Range<usize>>,
        preview: Option<String>,
    ) -> Div {
        let text = if let Some(range) = text_range {
            StyledText::new(body)
                .with_highlights([(
                    range,
                    HighlightStyle {
                        background_color: Some(tool_ui::theme::accent_with_alpha(0.30).into()),
                        ..Default::default()
                    },
                )])
                .into_any_element()
        } else {
            body.into_any_element()
        };
        let body_cell = div()
            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
            .text_size(px(self.settings.monospace_font_size))
            .text_color(tool_ui::theme::c(body_color))
            .child(text);
        let Some(preview) = preview else {
            return body_cell.flex_1().min_w(px(0.));
        };
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_start()
            .gap(px(9.))
            .child(body_cell.w(px(TERMINAL_HEX_COLUMN_WIDTH)).min_w(px(0.)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .pt(px(0.))
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(self.settings.monospace_font_size))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(preview),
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
        let content = export::export_terminal(&rows, format, self.terminal.view_mode);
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
