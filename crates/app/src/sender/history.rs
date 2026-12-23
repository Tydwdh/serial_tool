//! 发送历史悬浮菜单：Apple 风格的分组浮层、过滤框、可滚动条目与两步清空。

use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, Focusable, FontWeight, IntoElement, MouseButton, ParentElement,
    Role, Styled, Window, div, point, prelude::*, px,
};
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::{
    ACCENT, BORDER_SUBTLE, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use crate::WorkbenchApp;
use crate::app::helpers::{fade_in_element, tooltip_view};
use crate::terminal::search::SearchQuery;

const HISTORY_POPUP_WIDTH: f32 = 384.0;
const HISTORY_ROW_HEIGHT: f32 = 34.0;
const HISTORY_LIST_PADDING: f32 = 4.0;
const HISTORY_SCROLLBAR_WIDTH: f32 = 3.0;
const HISTORY_POPUP_CHROME: f32 = 144.0;
const HISTORY_POPUP_GAP: f32 = 6.0;
const HISTORY_POPUP_EDGE: f32 = 8.0;
const HISTORY_LIST_MIN: f32 = 76.0;
const HISTORY_LIST_MAX: f32 = 320.0;

fn history_popup_metrics(viewport_height: f32, sender_top: f32, sender_height: f32) -> (bool, f32) {
    let space_above = (sender_top - HISTORY_POPUP_GAP - HISTORY_POPUP_EDGE).max(0.0);
    let space_below =
        (viewport_height - sender_top - sender_height - HISTORY_POPUP_GAP - HISTORY_POPUP_EDGE)
            .max(0.0);
    let place_above =
        space_above >= HISTORY_POPUP_CHROME + HISTORY_LIST_MIN || space_above >= space_below;
    let side_space = if place_above {
        space_above
    } else {
        space_below
    };
    (
        place_above,
        (side_space - HISTORY_POPUP_CHROME).clamp(HISTORY_LIST_MIN, HISTORY_LIST_MAX),
    )
}

impl WorkbenchApp {
    pub(crate) fn sender_history_popup(
        &self,
        window: &mut Window,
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
        let viewport = window.viewport_size();
        let sender_bounds = self
            .sender_panel_bounds
            .borrow()
            .unwrap_or_else(|| Bounds::new(point(px(14.), px(240.)), viewport));
        let (place_above, list_max_height) = history_popup_metrics(
            viewport.height.as_f32(),
            sender_bounds.top().as_f32(),
            sender_bounds.size.height.as_f32(),
        );
        let left = (sender_bounds.origin.x + px(12.))
            .min((viewport.width - px(HISTORY_POPUP_WIDTH + 8.)).max(px(8.)));
        let mut popup = div()
            .occlude()
            .absolute()
            .left(left)
            .w(px(HISTORY_POPUP_WIDTH))
            .flex()
            .flex_col()
            .rounded(px(tool_ui::theme::RADIUS_LG))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
            .shadow(vec![
                gpui::BoxShadow::new(px(0.), px(12.), tool_ui::theme::a(0x00000099).into())
                    .blur_radius(px(36.)),
            ])
            .overflow_hidden()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.dismiss_sender_history(cx);
            }))
            .child(self.history_popup_header(count_label, cx))
            .child(self.history_popup_search(window, cx))
            .child(self.history_popup_body(entries, list_max_height, cx))
            .child(self.history_popup_footer(cx));
        if place_above {
            popup = popup.bottom(viewport.height - sender_bounds.origin.y + px(HISTORY_POPUP_GAP));
        } else {
            popup = popup
                .top(sender_bounds.origin.y + sender_bounds.size.height + px(HISTORY_POPUP_GAP));
        }
        fade_in_element("sender-history-in", popup, 140)
    }

    pub(crate) fn history_entries(&self, cx: &Context<Self>) -> Vec<String> {
        let query = SearchQuery::new(self.sender_history_search.read(cx).value(), false);
        self.settings
            .send_history
            .iter()
            .rev()
            .filter(|item| query.is_empty() || query.matches(item))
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
            .h(px(44.))
            .px(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(13.))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child("发送历史"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(count_label),
                    ),
            )
            .child(
                div()
                    .id("send-history-close")
                    .role(Role::Button)
                    .aria_label("关闭发送历史")
                    .tooltip(tooltip_view("关闭发送历史（Esc）".to_owned()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
                    .child(icon(icons::CLOSE, 11.0, tool_ui::theme::c(TEXT_SECONDARY)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_sender_history_and_focus(window, cx);
                    })),
            )
    }

    fn history_popup_search(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self
            .sender_history_search
            .focus_handle(cx)
            .is_focused(window);
        div().px(px(12.)).pb(px(10.)).child(
            div()
                .id("send-history-search")
                .flex()
                .items_center()
                .gap(px(7.))
                .h(px(32.))
                .px(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(if focused {
                    tool_ui::theme::c(ACCENT)
                } else {
                    tool_ui::theme::a(0xFFFFFF00)
                })
                .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
                .when(focused, |el| {
                    el.shadow(vec![
                        gpui::BoxShadow::new(
                            px(0.),
                            px(0.),
                            tool_ui::theme::accent_with_alpha(0.30).into(),
                        )
                        .blur_radius(px(7.)),
                    ])
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        let handle = this.sender_history_search.focus_handle(cx);
                        window.focus(&handle, cx);
                        window.prevent_default();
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
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .h(px(86.))
                .child(icon(icons::SEARCH, 18.0, tool_ui::theme::c(TEXT_FAINT)))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(tool_ui::theme::c(TEXT_MUTED))
                        .child("没有匹配的发送历史"),
                )
                .into_any_element();
        }
        let visible_rows = (((list_max_height - HISTORY_LIST_PADDING * 2.0) / HISTORY_ROW_HEIGHT)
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
        let content_height = shown as f32 * HISTORY_ROW_HEIGHT + HISTORY_LIST_PADDING * 2.0;
        let last_index = shown.saturating_sub(1);
        let rows = visible
            .into_iter()
            .enumerate()
            .map(|(slot, (index, item))| {
                self.history_row(item, index, slot == last_index, cx)
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let mut list = div()
            .id("sender-history-scroll")
            .role(Role::List)
            .aria_label("发送历史")
            .relative()
            .flex()
            .flex_col()
            .py(px(HISTORY_LIST_PADDING))
            .max_h(px(list_max_height))
            .overflow_hidden()
            .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, cx| {
                let step = history_scroll_step(event, HISTORY_ROW_HEIGHT);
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

    fn history_row(
        &self,
        item: String,
        index: usize,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pick_value = item.clone();
        let display = item.lines().next().unwrap_or_default().to_owned();
        let extra_lines = item.lines().count().saturating_sub(1);
        let pick_label = if extra_lines > 0 {
            format!("{display}，另有 {extra_lines} 行")
        } else {
            display.clone()
        };
        div()
            .id(("send-history-row", index))
            .relative()
            .flex()
            .items_center()
            .h(px(HISTORY_ROW_HEIGHT))
            .flex_shrink_0()
            .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)))
            .when(!is_last, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(12.))
                        .right(px(12.))
                        .bottom(px(0.))
                        .h(px(1.))
                        .bg(tool_ui::theme::c(BORDER_SUBTLE)),
                )
            })
            .child(
                div()
                    .id(("send-history-pick", index))
                    .role(Role::Button)
                    .aria_label(format!("填入发送框：{pick_label}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .px(px(12.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let value = pick_value.clone();
                        this.sender.input.update(cx, |input, cx| {
                            input.set_value(value, window, cx);
                        });
                        this.close_sender_history_and_focus(window, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(display),
                    )
                    .when(extra_lines > 0, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.5))
                                .text_color(tool_ui::theme::c(TEXT_MUTED))
                                .child(format!("{extra_lines} 行")),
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
        let preview = item.lines().next().unwrap_or_default().to_owned();
        div()
            .id(("send-history-delete", index))
            .role(Role::Button)
            .aria_label(format!("删除发送历史条目：{preview}"))
            .tooltip(tooltip_view(format!("删除发送历史：{preview}")))
            .flex()
            .items_center()
            .justify_center()
            .size(px(26.))
            .mr(px(6.))
            .rounded_full()
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
            .child(icon(icons::TRASH, 12.0, tool_ui::theme::c(TEXT_FAINT)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.settings.send_history.retain(|entry| entry != &item);
                this.sender_history_clear_armed = None;
                this.persist();
                this.status_message = "已删除该条发送历史".to_owned();
                if this.settings.send_history.is_empty() {
                    this.close_sender_history_and_focus(window, cx);
                } else {
                    this.restore_focus_before_pointer_down(window, cx);
                    cx.notify();
                }
            }))
    }

    fn history_popup_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self.sender_history_clear_armed.is_some();
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(44.))
            .px(px(14.))
            .border_t_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(if armed {
                        "再次点击确认清空全部历史"
                    } else {
                        "点击条目或按 Enter 填入发送框"
                    }),
            )
            .child(self.history_clear_button(armed, cx))
    }

    fn history_clear_button(&self, armed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let fg = if armed {
            tool_ui::theme::c(0xFFFFFF)
        } else {
            tool_ui::theme::c(RED)
        };
        div()
            .id("send-history-clear-all")
            .role(Role::Button)
            .aria_label(if armed {
                "确认清空全部发送历史"
            } else {
                "清空全部发送历史"
            })
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(7.))
            .bg(if armed {
                tool_ui::theme::c(RED)
            } else {
                tool_ui::theme::a(0x00000000)
            })
            .when(!armed, |el| {
                el.hover(|style| {
                    let mut wash = tool_ui::theme::c(RED);
                    wash.a = 0.12;
                    style.bg(wash)
                })
            })
            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
            .text_size(px(12.))
            .text_color(fg)
            .cursor_pointer()
            .child(icon(icons::TRASH, 12.0, fg))
            .child(if armed {
                "确认清空全部"
            } else {
                "清空全部"
            })
            .on_click(cx.listener(|this, _, window, cx| {
                if this.sender_history_clear_armed.is_some() {
                    this.settings.send_history.clear();
                    this.sender_history_clear_armed = None;
                    this.persist();
                    this.status_message = "已清空发送历史".to_owned();
                    this.close_sender_history_and_focus(window, cx);
                } else {
                    this.sender_history_clear_armed = Some(Instant::now());
                    this.restore_focus_before_pointer_down(window, cx);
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
    thumb_color.a = 0.50;
    div()
        .absolute()
        .inset_0()
        .child(history_scroll_track(
            track_height,
            thumb_top,
            thumb_height,
            thumb_color,
        ))
        .into_any_element()
}

fn history_scroll_track(
    track_height: f32,
    thumb_top: f32,
    thumb_height: f32,
    thumb_color: gpui::Rgba,
) -> AnyElement {
    div()
        .absolute()
        .right(px(3.))
        .top(px(HISTORY_LIST_PADDING))
        .w(px(HISTORY_SCROLLBAR_WIDTH))
        .h(px(track_height))
        .child(
            div()
                .absolute()
                .top(px(thumb_top - HISTORY_LIST_PADDING))
                .w(px(HISTORY_SCROLLBAR_WIDTH))
                .h(px(thumb_height))
                .rounded_full()
                .bg(thumb_color),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_popup_uses_whichever_side_has_more_space() {
        let (above, height) = history_popup_metrics(900.0, 80.0, 180.0);
        assert!(!above);
        assert_eq!(height, HISTORY_LIST_MAX);

        let (above, height) = history_popup_metrics(900.0, 600.0, 200.0);
        assert!(above);
        assert_eq!(height, HISTORY_LIST_MAX);

        let (above, height) = history_popup_metrics(900.0, 250.0, 200.0);
        assert!(above);
        assert!(
            (height - (250.0 - HISTORY_POPUP_GAP - HISTORY_POPUP_EDGE - HISTORY_POPUP_CHROME))
                .abs()
                < 0.01
        );
    }
}
