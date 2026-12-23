pub(crate) mod menu;
pub(crate) mod scrollbar;
pub(crate) mod state;
pub(crate) mod text;
pub(crate) mod toolbar;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, FollowMode, FontWeight, IntoElement, KeyDownEvent, ListState,
    MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Role, Stateful, Styled, Window,
    canvas, div, list, prelude::*, px,
};
use tool_ui::components::{empty_state, ghost_button};
use tool_ui::controls::empty_state_with_action;
use tool_ui::icons;
use tool_ui::theme::{BORDER_SUBTLE, TEXT_FAINT};

use crate::WorkbenchApp;
use crate::app::helpers::{
    NAV_HIGHLIGHT_DURATION, NAV_HIGHLIGHT_FADE, level_label, level_style, nav_highlight_alpha,
};
use crate::app::types::{center_pending_row, record_row_bounds};
use crate::logs::state::LogRow;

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
    list_top: Rc<Cell<f32>>,
    scroll: ListState,
    weak: gpui::WeakEntity<WorkbenchApp>,
) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            list_top.set(bounds.origin.y.as_f32());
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

impl WorkbenchApp {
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
        let list_top = self.logs.list_top.clone();
        let weak = cx.weak_entity();
        let mut list_area = div()
            .id("logs-list")
            .role(Role::List)
            .aria_label("系统日志")
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, _, cx| {
                    this.logs_scrollbar_drag_end(cx);
                    this.logs_mouse_up(cx);
                }),
            )
            .on_mouse_move(cx.listener(Self::logs_scrollbar_mouse_move))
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
                list_top,
                self.logs.scroll.clone(),
                weak.clone(),
            ));
        if count > 0 {
            list_area = list_area.child(self.logs_virtual_list(cx));
        } else {
            list_area = list_area.child(self.logs_empty_state(cx));
        }
        list_area = list_area.child(self.logs_scrollbar(cx));
        if let Some(focus) = self.logs.focus.clone() {
            list_area = list_area
                .track_focus(&focus)
                .on_key_down(cx.listener(Self::logs_key_down))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.logs_scrollbar_drag_end(cx);
                        this.logs_mouse_up(cx);
                    }),
                );
        }
        list_area
    }

    fn logs_virtual_list(&self, cx: &Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let scroll = self.logs.scroll.clone();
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
        .w_full()
        .into_any_element()
    }

    fn logs_empty_state(&self, cx: &mut Context<Self>) -> Div {
        if self.logs.rows.is_empty() {
            empty_state(icons::TERMINAL, "暂无日志", "系统日志会显示在这里")
        } else {
            empty_state_with_action(
                icons::SEARCH,
                "无匹配日志",
                "试着清除搜索、来源或级别筛选",
                Some(ghost_button(
                    "logs-empty-clear",
                    Some(icons::REFRESH),
                    "清除筛选",
                    cx.listener(|this, _, _, cx| this.logs_clear_filters(cx)),
                )),
            )
        }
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
            self.logs.selection.select_only(row_id);
            self.logs.scroll.set_follow_mode(FollowMode::Normal);
            self.logs.row_bounds.borrow_mut().remove(&row_id);
            self.logs.scroll.scroll_to_reveal_item(position);
            self.logs.center_pending = Some(row_id);
            self.logs.nav_highlight = Some((row_id, Instant::now()));
        } else {
            self.logs.center_pending = None;
            self.logs.nav_highlight = None;
        }
        cx.notify();
    }

    fn logs_navigation_bg(&self, row_id: u64) -> Option<gpui::Rgba> {
        let (target, start) = self.logs.nav_highlight?;
        if target != row_id {
            return None;
        }
        let alpha = nav_highlight_alpha(
            start.elapsed().as_secs_f32(),
            NAV_HIGHLIGHT_DURATION,
            NAV_HIGHLIGHT_FADE,
            self.settings.reduce_motion,
        )?;
        Some(tool_ui::theme::accent_with_alpha(alpha))
    }

    pub(crate) fn tick_logs_nav_highlight(&mut self) -> bool {
        center_pending_row(
            &mut self.logs.center_pending,
            &self.logs.row_bounds,
            &self.logs.list_top,
            &self.logs.list_height,
            &self.logs.scroll,
        );
        let Some((_, start)) = self.logs.nav_highlight else {
            self.logs.center_pending = None;
            return false;
        };
        if start.elapsed() >= Duration::from_secs_f32(NAV_HIGHLIGHT_DURATION) {
            self.logs.nav_highlight = None;
            self.logs.center_pending = None;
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

    fn logs_header(&self) -> impl IntoElement {
        let font_size = self.settings.monospace_font_size;
        let (time_w, level_w, source_w) = text::logs_column_widths(font_size);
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
            .child(div().w(px(level_w)).flex_shrink_0().child("级别"))
            .child(div().w(px(source_w)).flex_shrink_0().child("来源"))
            .child(div().flex_1().min_w(px(0.)).child("消息"))
    }

    fn logs_row(
        &self,
        index: usize,
        row: &LogRow,
        weak: gpui::WeakEntity<WorkbenchApp>,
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
}
