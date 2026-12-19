//! 发送历史悬浮菜单：标题、过滤框、可滚动条目、单条删除与两步清空。

use crate::*;

const HISTORY_POPUP_WIDTH: f32 = 396.0;
const HISTORY_ROW_HEIGHT: f32 = 32.0;
const HISTORY_ROW_GAP: f32 = 2.0;
const HISTORY_LIST_PADDING: f32 = 4.0;
const HISTORY_SCROLLBAR_WIDTH: f32 = 3.0;
const HISTORY_POPUP_CHROME: f32 = 144.0;

impl Showcase {
    pub(super) fn sender_history_popup(
        &self,
        window: &mut Window,
        sender_height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entries = self.history_entries(cx);
        let total = self.settings.send_history.len();
        let query_active = !self
            .sender_history_search
            .read(cx)
            .value()
            .trim()
            .is_empty();
        let count_label = if query_active {
            format!("{} / {total} 条", entries.len())
        } else {
            format!("{total} 条")
        };
        let viewport_height = window.viewport_size().height.as_f32();
        let card_top =
            viewport_height - layout::STATUS_BAR_HEIGHT - layout::DOCK_V_PADDING - sender_height;
        let above = card_top - (layout::TOP_BAR_HEIGHT + layout::DOCK_V_PADDING);
        let list_max_height = (above - HISTORY_POPUP_CHROME).clamp(68.0, 320.0);
        div()
            .occlude()
            .absolute()
            .left(px(12.))
            .bottom(px(sender_height + 6.0))
            .w(px(HISTORY_POPUP_WIDTH))
            .flex()
            .flex_col()
            .rounded(px(tool_ui::theme::RADIUS_LG))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
            .shadow(vec![
                gpui::BoxShadow::new(px(0.), px(12.), tool_ui::theme::a(0x00000080).into())
                    .blur_radius(px(30.)),
            ])
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.sender.show_history {
                    this.close_sender_history(cx);
                    this.sender_history_closed_at = Some(Instant::now());
                }
            }))
            .child(self.history_popup_header(count_label, cx))
            .child(self.history_popup_search(window, cx))
            .child(self.history_popup_body(entries, list_max_height, cx))
            .child(self.history_popup_footer(cx))
    }

    fn history_entries(&self, cx: &Context<Self>) -> Vec<String> {
        let query = self
            .sender_history_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        self.settings
            .send_history
            .iter()
            .rev()
            .filter(|item| query.is_empty() || item.to_lowercase().contains(&query))
            .cloned()
            .collect()
    }

    fn history_popup_header(
        &self,
        count_label: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(40.))
            .px(px(12.))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child("发送历史"),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(count_label),
                    ),
            )
            .child(
                div()
                    .id("send-history-close")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
                    .child(icon(icons::CLOSE, 12.0, tool_ui::theme::c(TEXT_MUTED)))
                    .on_click(cx.listener(|this, _, _, cx| this.close_sender_history(cx))),
            )
    }

    fn history_popup_search(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self
            .sender_history_search
            .focus_handle(cx)
            .is_focused(window);
        let mut focus_line = tool_ui::theme::c(ACCENT);
        focus_line.a = 0.55;
        div().px(px(12.)).py(px(8.)).child(
            div()
                .id("send-history-search")
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(9.))
                .rounded(px(6.))
                .border_1()
                .border_color(if focused {
                    focus_line
                } else {
                    tool_ui::theme::c(BORDER_SUBTLE)
                })
                .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        let handle = this.sender_history_search.focus_handle(cx);
                        window.focus(&handle, cx);
                        cx.notify();
                    }),
                )
                .child(icon(icons::SEARCH, 12.0, tool_ui::theme::c(TEXT_MUTED)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(self.sender_history_search.clone()),
                ),
        )
    }

    fn history_popup_body(
        &self,
        entries: Vec<String>,
        list_max_height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if entries.is_empty() {
            return div()
                .h(px(72.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child("没有匹配的发送历史")
                .into_any_element();
        }
        let pitch = HISTORY_ROW_HEIGHT + HISTORY_ROW_GAP;
        let visible_rows = (((list_max_height - HISTORY_LIST_PADDING * 2.0 + HISTORY_ROW_GAP)
            / pitch)
            .floor() as usize)
            .max(1);
        let total = entries.len();
        let max_scroll = total.saturating_sub(visible_rows);
        let scroll = self.sender_history_scroll.min(max_scroll);
        let visible = entries
            .into_iter()
            .enumerate()
            .skip(scroll)
            .take(visible_rows)
            .collect::<Vec<_>>();
        let shown = visible.len();
        let content_height = shown as f32 * HISTORY_ROW_HEIGHT
            + shown.saturating_sub(1) as f32 * HISTORY_ROW_GAP
            + HISTORY_LIST_PADDING * 2.0;
        let rows = visible
            .into_iter()
            .map(|(index, item)| self.history_row(item, index, cx).into_any_element())
            .collect::<Vec<_>>();
        let mut list = div()
            .id("sender-history-scroll")
            .relative()
            .flex()
            .flex_col()
            .gap(px(HISTORY_ROW_GAP))
            .py(px(HISTORY_LIST_PADDING))
            .pl(px(HISTORY_LIST_PADDING))
            .pr(px(10.))
            .max_h(px(list_max_height))
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| {
                let step = history_scroll_step(event, pitch);
                if step == 0 {
                    return;
                }
                let current = this.sender_history_scroll.min(max_scroll);
                let next = (current as isize + step).clamp(0, max_scroll as isize) as usize;
                if next != current {
                    this.sender_history_scroll = next;
                    cx.notify();
                }
            }))
            .children(rows);
        if max_scroll > 0 {
            list = list.child(history_scrollbar(
                scroll,
                total,
                visible_rows,
                content_height,
                max_scroll,
            ));
        }
        list.into_any_element()
    }

    fn history_row(&self, item: String, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let pick_value = item.clone();
        let display = item.lines().next().unwrap_or_default().to_owned();
        let extra_lines = item.lines().count().saturating_sub(1);
        div()
            .id(("send-history-row", index))
            .flex()
            .items_center()
            .h(px(HISTORY_ROW_HEIGHT))
            .flex_shrink_0()
            .rounded(px(6.))
            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
            .child(
                div()
                    .id(("send-history-pick", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .px(px(6.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let value = pick_value.clone();
                        this.sender.input.update(cx, |input, cx| {
                            input.set_value(value, window, cx);
                        });
                        let handle = this.sender.input.focus_handle(cx);
                        window.focus(&handle, cx);
                        this.close_sender_history(cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(display),
                    )
                    .when(extra_lines > 0, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.))
                                .text_color(tool_ui::theme::c(TEXT_FAINT))
                                .child(format!("+{extra_lines} 行")),
                        )
                    }),
            )
            .child(self.history_delete_button(item, index, cx))
    }

    fn history_delete_button(
        &self,
        item: String,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(("send-history-delete", index))
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0C)))
            .child(icon(icons::TRASH, 12.0, tool_ui::theme::c(TEXT_MUTED)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settings.send_history.retain(|entry| entry != &item);
                this.sender_history_clear_armed = false;
                this.persist();
                this.status_message = "已删除该条发送历史".to_owned();
                if this.settings.send_history.is_empty() {
                    this.close_sender_history(cx);
                } else {
                    cx.notify();
                }
            }))
    }

    fn history_popup_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self.sender_history_clear_armed;
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(44.))
            .px(px(12.))
            .border_t_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(if armed {
                        "再次点击清空全部历史"
                    } else {
                        "点击条目填入发送框"
                    }),
            )
            .child(self.history_clear_button(armed, cx))
    }

    fn history_clear_button(&self, armed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let mut danger_bg = tool_ui::theme::c(RED);
        danger_bg.a = 0.14;
        div()
            .id("send-history-clear-all")
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(if armed {
                tool_ui::theme::c(RED)
            } else {
                tool_ui::theme::c(BORDER_SUBTLE)
            })
            .bg(if armed {
                danger_bg
            } else {
                tool_ui::theme::a(0x00000000)
            })
            .text_color(if armed {
                tool_ui::theme::c(RED)
            } else {
                tool_ui::theme::c(TEXT_SECONDARY)
            })
            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
            .text_size(px(11.))
            .cursor_pointer()
            .hover(|style| {
                if armed {
                    style
                } else {
                    style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                }
            })
            .child(icon(
                icons::TRASH,
                12.0,
                tool_ui::theme::c(if armed { RED } else { TEXT_MUTED }),
            ))
            .child(if armed {
                "再次点击确认清空"
            } else {
                "清空全部"
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if this.sender_history_clear_armed {
                    this.settings.send_history.clear();
                    this.sender_history_clear_armed = false;
                    this.persist();
                    this.status_message = "已清空发送历史".to_owned();
                    this.close_sender_history(cx);
                } else {
                    this.sender_history_clear_armed = true;
                    cx.notify();
                }
            }))
    }
}

fn history_scroll_step(event: &gpui::ScrollEvent, pitch: f32) -> isize {
    let delta_rows = match event.delta {
        gpui::ScrollDelta::Pixels(delta) => -delta.y.as_f32() / pitch,
        gpui::ScrollDelta::Lines(delta) => -delta.y,
    };
    if !delta_rows.is_finite() || delta_rows == 0.0 {
        return 0;
    }
    if delta_rows.abs() >= 1.0 {
        delta_rows.round() as isize
    } else if delta_rows > 0.0 {
        1
    } else {
        -1
    }
}

fn history_scrollbar(
    scroll: usize,
    total: usize,
    visible_rows: usize,
    content_height: f32,
    max_scroll: usize,
) -> AnyElement {
    let track_height = (content_height - HISTORY_LIST_PADDING * 2.0).max(1.0);
    let thumb_height =
        (track_height * visible_rows as f32 / total as f32).clamp(24.0, track_height);
    let thumb_top =
        HISTORY_LIST_PADDING + (track_height - thumb_height) * (scroll as f32 / max_scroll as f32);
    let mut thumb_color = tool_ui::theme::c(TEXT_MUTED);
    thumb_color.a = 0.55;
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .absolute()
                .right(px(3.))
                .top(px(HISTORY_LIST_PADDING))
                .w(px(HISTORY_SCROLLBAR_WIDTH))
                .h(px(track_height))
                .rounded_full()
                .bg(tool_ui::theme::a(0xFFFFFF0A)),
        )
        .child(
            div()
                .absolute()
                .right(px(3.))
                .top(px(thumb_top))
                .w(px(HISTORY_SCROLLBAR_WIDTH))
                .h(px(thumb_height))
                .rounded_full()
                .bg(thumb_color),
        )
        .into_any_element()
}
