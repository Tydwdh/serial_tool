use super::*;
use gpui::{HighlightStyle, StyledText};

const LOG_NAV_HIGHLIGHT_DURATION: f32 = 1.5;
const LOG_NAV_HIGHLIGHT_FADE: f32 = 0.3;

fn logs_row_surface(
    row: gpui::Stateful<Div>,
    selected: bool,
    nav_bg: Option<gpui::Rgba>,
    has_text_selection: bool,
) -> gpui::Stateful<Div> {
    let hover =
        crate::terminal::terminal_row_hover_enabled(selected, nav_bg.is_some(), has_text_selection);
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

fn logs_metrics_canvas(
    list_height: Rc<Cell<f32>>,
    list_width: Rc<Cell<f32>>,
    scroll: ListState,
    weak: gpui::WeakEntity<Showcase>,
) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let height = bounds.size.height.as_f32();
            let width = bounds.size.width.as_f32();
            let mut changed = false;
            if (list_height.get() - height).abs() > 0.5 {
                list_height.set(height);
                changed = true;
            }
            if (list_width.get() - width).abs() > 0.5 {
                list_width.set(width);
                scroll.remeasure();
                changed = true;
            }
            if changed {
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

impl Showcase {
    pub(crate) fn logs_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let list_area = self.logs_list_area(cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.logs_toolbar(cx))
            .child(self.logs_header())
            .child(list_area)
            .when_some(self.logs.ctx_menu, |el, menu| {
                el.child(self.logs_context_menu_popover(menu, cx))
            })
    }

    fn logs_list_area(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let count = self.logs.visible.len();
        let list_height = self.logs.list_height.clone();
        let list_width = self.logs.list_width.clone();
        let weak = cx.weak_entity();
        let mut list_area = div()
            .id("logs-list")
            .role(Role::List)
            .aria_label("系统日志")
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _, cx| {
                    this.logs_mouse_up(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if let Some(focus) = this.logs.focus.clone() {
                        window.focus(&focus, cx);
                    }
                    cx.stop_propagation();
                    this.logs_right_click_blank(event.position, cx);
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .min_h(px(0.))
            .child(logs_metrics_canvas(
                list_height,
                list_width,
                self.logs.scroll.clone(),
                weak.clone(),
            ));
        if count > 0 {
            let weak = cx.weak_entity();
            let scroll = self.logs.scroll.clone();
            list_area = list_area.child(
                list(scroll, move |index, _window, cx| {
                    let weak_for_row = weak.clone();
                    weak.read_with(cx, |this, _| {
                        let Some(row_index) = this.logs.visible.get(index).copied() else {
                            return div().into_any_element();
                        };
                        let Some(row) = this.logs.rows.get(row_index) else {
                            return div().into_any_element();
                        };
                        this.logs_row(index, row, weak_for_row.clone())
                            .into_any_element()
                    })
                    .unwrap_or_else(|_| div().into_any_element())
                })
                .flex_1()
                .min_h(px(0.))
                .w_full(),
            );
        } else {
            list_area = list_area.child(self.logs_empty_state());
        }
        if let Some(focus) = self.logs.focus.clone() {
            list_area = list_area
                .track_focus(&focus)
                .on_key_down(cx.listener(Self::logs_key_down))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.logs_mouse_up(cx)),
                );
        }
        list_area
    }

    fn logs_empty_state(&self) -> Div {
        if self.logs.rows.is_empty() {
            empty_state(icons::TERMINAL, "暂无日志", "系统日志会显示在这里")
        } else {
            empty_state(icons::SEARCH, "无匹配日志", "试着清除搜索、来源或级别筛选")
        }
    }

    fn logs_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(self.logs_level_filter(cx))
            .child(self.logs_search_controls(cx))
            .child(div().flex_1())
            .child(self.logs_toolbar_actions(cx))
    }

    fn logs_level_filter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.logs.filter;
        div().flex().items_center().gap(px(2.)).children(
            [
                (LogFilter::Trace, "log-trace", "TRACE"),
                (LogFilter::Debug, "log-debug", "DEBUG"),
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
                    cx.listener(move |this, _, window, cx| {
                        this.logs.filter = option;
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if filter == option {
                    format!("{label}，当前最低日志级别")
                } else {
                    format!("切换到最低日志级别 {label}")
                })
            }),
        )
    }

    fn logs_search_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.logs_search_box(cx))
            .child(
                chip(
                    "log-case",
                    "Aa",
                    self.logs.case_sensitive,
                    cx.listener(|this, _, window, cx| {
                        this.logs.case_sensitive = !this.logs.case_sensitive;
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if self.logs.case_sensitive {
                    "区分大小写，当前开启"
                } else {
                    "区分大小写，当前关闭"
                })
                .tooltip(tooltip_view("区分大小写（Aa）".to_owned())),
            )
            .child(self.logs_source_toggle_chip(cx))
            .when(self.logs.invalid_regex, |el| {
                el.child(
                    div()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(AMBER))
                        .child("正则无效，已按字面量"),
                )
            })
            .when(
                !self.logs.query.is_empty() || self.logs.source_filter.is_some(),
                |el| {
                    el.child(link_button(
                        "log-clear-filters",
                        "清除筛选",
                        cx.listener(|this, _, window, cx| {
                            this.logs_clear_filters(cx);
                            this.restore_focus_before_pointer_down(window, cx);
                        }),
                    ))
                },
            )
    }

    fn logs_toolbar_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected_count = self.logs.selection.selected_count();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.logs_follow_chip(cx))
            .child(self.logs_export_chip(cx))
            .when(self.log_export_menu, |el| {
                el.child(Self::logs_export_menu_chips(cx))
            })
            .when(self.logs.source_menu, |el| {
                el.child(Self::logs_source_menu_chips(
                    self.logs.source_menu_names.clone(),
                    self.logs.source_filter.clone(),
                    cx,
                ))
            })
            .when(selected_count > 0, |el| {
                el.child(link_button(
                    "log-copy-selection",
                    format!("复制 {selected_count} 行"),
                    cx.listener(|this, _, window, cx| {
                        this.logs_copy_selection(cx);
                        this.restore_focus_before_pointer_down(window, cx);
                    }),
                ))
            })
            .child(self.logs_clear_button(cx))
    }

    fn logs_clear_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self
            .logs
            .clear_armed_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        link_button(
            "log-clear",
            if armed { "确认清空" } else { "清空" },
            cx.listener(|this, _, window, cx| {
                this.logs_request_clear(cx);
                this.restore_focus_before_pointer_down(window, cx);
            }),
        )
    }

    pub(crate) fn logs_request_clear(&mut self, cx: &mut Context<Self>) {
        let armed = self
            .logs
            .clear_armed_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        if armed {
            self.logs.clear_armed_at = None;
            self.logs.clear();
            self.logs.source_menu = false;
            self.logs.source_menu_names.clear();
            self.log_export_menu = false;
            self.log_search.update(cx, |input, cx| {
                input.set_text_silent(String::new(), cx);
            });
            self.status_message = "已清空系统日志".to_owned();
        } else {
            self.logs.clear_armed_at = Some(Instant::now());
            self.status_message = "再次点击“确认清空”以清空系统日志".to_owned();
        }
        cx.notify();
    }

    pub(crate) fn logs_clear_filters(&mut self, cx: &mut Context<Self>) {
        self.logs.clear_armed_at = None;
        self.logs.query.clear();
        self.logs.case_sensitive = false;
        self.logs.invalid_regex = false;
        self.logs.source_filter = None;
        self.logs.message_selection.clear();
        self.logs.dirty_visible = true;
        self.logs.rebuild_visible();
        self.logs.source_menu = false;
        self.log_export_menu = false;
        self.log_search.update(cx, |input, cx| {
            input.set_text_silent(String::new(), cx);
        });
        cx.notify();
    }

    pub(crate) fn logs_navigate_to_row(&mut self, row_id: u64, cx: &mut Context<Self>) {
        self.logs.clear_armed_at = None;
        self.logs.query.clear();
        self.logs.source_filter = None;
        self.logs.dirty_visible = true;
        self.logs.auto_follow = false;
        self.logs.follow_paused_by_scroll = false;
        self.logs.selection.clear();
        self.logs.message_selection.clear();
        self.logs.selection.end_pointer();
        self.logs.source_menu = false;
        self.log_export_menu = false;
        self.log_search.update(cx, |input, cx| {
            input.set_text_silent(String::new(), cx);
        });
        self.logs.rebuild_visible();
        let position = self.logs.visible.iter().position(|index| {
            self.logs
                .rows
                .get(*index)
                .is_some_and(|row| row.id == row_id)
        });
        if let Some(position) = position {
            self.logs.scroll.scroll_to_reveal_item(position);
            self.logs.nav_highlight = Some((row_id, Instant::now()));
        } else {
            self.logs.nav_highlight = None;
        }
        cx.notify();
    }

    fn logs_navigation_bg(&self, row_id: u64) -> Option<gpui::Rgba> {
        let (target, start) = self.logs.nav_highlight?;
        if target != row_id {
            return None;
        }
        let elapsed = start.elapsed().as_secs_f32();
        if elapsed >= LOG_NAV_HIGHLIGHT_DURATION {
            return None;
        }
        let alpha = if elapsed > LOG_NAV_HIGHLIGHT_DURATION - LOG_NAV_HIGHLIGHT_FADE {
            ((LOG_NAV_HIGHLIGHT_DURATION - elapsed) / LOG_NAV_HIGHLIGHT_FADE).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let alpha = (70.0 * alpha).round() as u32;
        Some(tool_ui::theme::accent_with_alpha(alpha as f32 / 255.0))
    }

    pub(crate) fn tick_logs_nav_highlight(&mut self) -> bool {
        let Some((_, start)) = self.logs.nav_highlight else {
            return false;
        };
        if start.elapsed() >= Duration::from_secs_f32(LOG_NAV_HIGHLIGHT_DURATION) {
            self.logs.nav_highlight = None;
        }
        true
    }

    pub(crate) fn tick_logs_clear_confirm(&mut self) -> bool {
        let expired = self
            .logs
            .clear_armed_at
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(3));
        if expired {
            self.logs.clear_armed_at = None;
        }
        expired
    }

    pub(crate) fn logs_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let control = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        match (event.keystroke.key.as_str(), control) {
            ("a", true) => {
                self.logs.message_selection.clear();
                self.logs.selection.select_all();
                let count = self.logs.selection.selected_count();
                self.status_message = format!("已选择 {count} 行系统日志");
                cx.notify();
            }
            ("c", true) => self.logs_copy_shortcut(cx),
            ("escape", _) => {
                self.logs.selection.clear();
                self.logs.message_selection.clear();
                self.logs.clear_armed_at = None;
                self.logs.source_menu = false;
                self.log_export_menu = false;
                self.logs.ctx_menu = None;
                cx.notify();
            }
            _ => {}
        }
    }

    pub(crate) fn logs_copy_selection(&mut self, cx: &mut Context<Self>) {
        let rows = self.logs_selected_rows();
        if rows.is_empty() {
            self.status_message = "请先选择要复制的日志行".to_owned();
            cx.notify();
            return;
        }
        let text = rows
            .iter()
            .map(|row| {
                format!(
                    "{} {} {} {}",
                    row.timestamp,
                    level_label(row.level),
                    row.source,
                    row.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.status_message = format!("已复制 {} 行系统日志", rows.len());
        cx.notify();
    }

    pub(crate) fn logs_selected_rows(&self) -> Vec<&LogRow> {
        let mut rows = Vec::new();
        for (position, key) in self.logs.selection.row_keys.iter().enumerate() {
            if !self.logs.selection.is_selected(*key) {
                continue;
            }
            if let Some(index) = self.logs.visible.get(position)
                && let Some(row) = self.logs.rows.get(*index)
            {
                rows.push(row);
            }
        }
        rows
    }

    fn logs_search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("log-search-box")
            .tooltip(tooltip_view(
                search::SearchQuery::hover_hint(self.logs.invalid_regex).to_owned(),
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
                    let handle = this.log_search.focus_handle(cx);
                    window.focus(&handle, cx);
                    window.prevent_default();
                    this.log_export_menu = false;
                    this.logs.source_menu = false;
                    cx.notify();
                }),
            )
            .child(self.log_search.clone())
    }

    fn logs_source_toggle_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let source = self.logs.source_filter.as_deref().unwrap_or("全部");
        let label = format!("来源: {source}");
        let aria_label = if self.logs.source_menu {
            format!("日志来源筛选，已展开，当前 {source}")
        } else {
            format!("打开日志来源筛选，当前 {source}")
        };
        chip(
            "log-source-toggle",
            label,
            self.logs.source_menu,
            cx.listener(|this, _, window, cx| {
                this.logs.source_menu = !this.logs.source_menu;
                if this.logs.source_menu {
                    this.log_export_menu = false;
                    this.logs.source_menu_names = this.logs.source_names();
                }
                this.restore_focus_before_pointer_down(window, cx);
                cx.notify();
            }),
        )
        .aria_label(aria_label)
    }

    fn logs_source_menu_chips(
        sources: Vec<String>,
        active: Option<String>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .child(
                chip(
                    "log-source-all",
                    "全部",
                    active.is_none(),
                    cx.listener(|this, _, window, cx| {
                        this.logs.source_filter = None;
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.logs.source_menu = false;
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if active.is_none() {
                    "日志来源 全部，当前"
                } else {
                    "筛选日志来源 全部"
                }),
            )
            .children(sources.into_iter().enumerate().map(|(index, source)| {
                let selected = active.as_deref() == Some(source.as_str());
                let value = source.clone();
                let aria_label = if selected {
                    format!("日志来源 {source}，当前")
                } else {
                    format!("筛选日志来源 {source}")
                };
                chip(
                    ("log-source-option", index as u64),
                    source,
                    selected,
                    cx.listener(move |this, _, window, cx| {
                        this.logs.source_filter = Some(value.clone());
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.logs.source_menu = false;
                        this.logs.ctx_menu = None;
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(aria_label)
            }))
    }

    fn logs_follow_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "log-follow",
            "跟随尾部",
            self.logs.auto_follow,
            cx.listener(|this, _, window, cx| {
                this.logs.auto_follow = !this.logs.auto_follow;
                this.logs.follow_paused_by_scroll = false;
                if this.logs.auto_follow {
                    this.logs.scroll.set_follow_mode(FollowMode::Tail);
                    this.logs.scroll.scroll_to_end();
                } else {
                    this.logs.scroll.set_follow_mode(FollowMode::Normal);
                }
                this.restore_focus_before_pointer_down(window, cx);
                cx.notify();
            }),
        )
    }

    fn logs_export_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "log-export",
            "导出",
            self.log_export_menu,
            cx.listener(|this, _, window, cx| {
                this.log_export_menu = !this.log_export_menu;
                if this.log_export_menu {
                    this.logs.source_menu = false;
                }
                this.restore_focus_before_pointer_down(window, cx);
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
                    cx.listener(move |this, _, window, cx| {
                        this.export_logs(format);
                        this.log_export_menu = false;
                        this.restore_focus_before_pointer_down(window, cx);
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
            .child(div().w(px(86.)).flex_shrink_0().child("时间"))
            .child(div().w(px(48.)).flex_shrink_0().child("级别"))
            .child(div().w(px(108.)).flex_shrink_0().child("来源"))
            .child(div().flex_1().min_w(px(0.)).child("消息"))
    }

    fn logs_row(
        &self,
        index: usize,
        row: &LogRow,
        weak: gpui::WeakEntity<Showcase>,
    ) -> Stateful<Div> {
        let (fg, bg) = level_style(row.level);
        let selected = self.logs.selection.is_selected(row.id);
        let nav_bg = self.logs_navigation_bg(row.id);
        let has_text_selection = self.logs.message_selection.points().is_some();
        let focus_left = self.logs.focus.clone();
        let row_id = row.id;
        let weak_left = weak.clone();
        let weak_move = weak.clone();
        let weak_up = weak.clone();
        let weak_right = weak;
        let surface = div()
            .id(("log-row", row.id))
            .relative()
            .role(Role::ListItem)
            .aria_label(format!(
                "{} {} {} {}",
                row.timestamp,
                level_label(row.level),
                row.source,
                row.message
            ))
            .flex()
            .w_full()
            .items_start()
            .gap(px(9.))
            .py(px(7.))
            .flex_shrink_0()
            .px(px(14.));
        logs_row_surface(surface, selected, nav_bg, has_text_selection)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let _ = weak_left.update(cx, |this, cx| {
                    if let Some(focus) = focus_left.as_ref() {
                        window.focus(focus, cx);
                    }
                    window.prevent_default();
                    this.logs_row_mouse_down(index, row_id, event, cx);
                });
            })
            .on_mouse_move(move |event, _, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let _ = weak_move.update(cx, |this, cx| {
                    if this.logs_row_pointer_move(index, row_id, event.position) {
                        cx.notify();
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                let _ = weak_up.update(cx, |this, cx| this.logs_mouse_up(cx));
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                let _ = weak_right.update(cx, |this, cx| {
                    if let Some(focus) = this.logs.focus.clone() {
                        window.focus(&focus, cx);
                    }
                    cx.stop_propagation();
                    this.logs_right_click_row(row_id, event.position, cx);
                });
            })
            .child(record_row_bounds(row_id, self.logs.row_bounds.clone()))
            .children(self.logs_row_cells(index, row, fg, bg))
    }

    fn logs_row_cells(&self, index: usize, row: &LogRow, fg: u32, bg: u32) -> Vec<Div> {
        vec![
            div()
                .w(px(86.))
                .flex_shrink_0()
                .truncate()
                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(row.timestamp.clone()),
            div()
                .w(px(48.))
                .flex_shrink_0()
                .child(badge(level_label(row.level), fg, bg)),
            div()
                .w(px(108.))
                .flex_shrink_0()
                .truncate()
                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                .text_size(px(11.))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(row.source.clone()),
            {
                let color = if row.level == LogLevel::Error {
                    RED
                } else if row.level == LogLevel::Warn {
                    AMBER
                } else {
                    TEXT_PRIMARY
                };
                let message = div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(self.settings.monospace_font_size))
                    .text_color(tool_ui::theme::c(color));
                match self.logs_text_range_for_row(index, row.id) {
                    Some(range) => message.child(
                        StyledText::new(row.message.clone())
                            .with_highlights([(
                                range,
                                HighlightStyle {
                                    background_color: Some(
                                        tool_ui::theme::accent_with_alpha(0.30).into(),
                                    ),
                                    ..Default::default()
                                },
                            )])
                            .into_any_element(),
                    ),
                    None => message.child(row.message.clone()),
                }
            },
        ]
    }
}
