//! Receiver scrollbar: row-indexed geometry, track clicks, drag, and follow-tail restore.

use gpui::{
    AnyElement, Context, FollowMode, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Styled, Window, div, prelude::*, px,
};

use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(crate) fn terminal_scrollbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((_, max, offset, viewport)) = self.terminal_scroll_metrics() else {
            return div().into_any_element();
        };
        let total = viewport + max;
        let track_height = (viewport - 8.0).max(1.0);
        let thumb_height = (track_height * viewport / total).clamp(28.0, track_height);
        let top = ((track_height - thumb_height) * (offset / max))
            .clamp(0.0, (track_height - thumb_height).max(0.0));
        let dragging = self.terminal.scroll.is_scrollbar_dragging();
        let thumb_alpha = if dragging {
            0.72
        } else if self.terminal.scroll.is_following_tail() {
            0.26
        } else {
            0.56
        };
        let focus = self.terminal.focus.clone();
        div()
            .id("terminal-scrollbar")
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .right(px(0.))
            .w(px(10.))
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::accent_with_alpha(0.06)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if let Some(focus) = focus.as_ref() {
                        window.focus(focus, cx);
                    }
                    this.terminal.clear_armed_at = None;
                    this.terminal.ctx_menu = None;
                    this.terminal.scroll.scrollbar_drag_started();
                    this.terminal_scrollbar_drag_to(event.position.y, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(4.0 + top))
                    .right(px(3.))
                    .w(px(4.))
                    .h(px(thumb_height))
                    .rounded(px(2.))
                    .bg(tool_ui::theme::accent_with_alpha(thumb_alpha)),
            )
            .into_any_element()
    }

    fn terminal_row_height_estimate(&self) -> f32 {
        let bounds = self.terminal.row_bounds.borrow();
        let measured = bounds
            .values()
            .map(|bounds| bounds.size.height.as_f32())
            .filter(|height| *height > 1.0)
            .fold(f32::INFINITY, f32::min);
        if measured.is_finite() {
            measured
        } else {
            self.settings.monospace_font_size * 1.45 + 14.0
        }
    }

    fn terminal_scroll_metrics(&self) -> Option<(f32, f32, f32, f32)> {
        let count = self.terminal.visible.len();
        if count == 0 {
            return None;
        }
        let viewport = self.terminal.list_height.get();
        if viewport <= 0.0 {
            return None;
        }
        let row_height = self.terminal_row_height_estimate();
        let total = count as f32 * row_height;
        if total <= viewport + 0.5 {
            return None;
        }
        let max = total - viewport;
        let position = self.terminal.scroll.logical_scroll_top();
        let offset = if self.terminal.scroll.is_following_tail() || position.item_ix >= count {
            max
        } else {
            position.item_ix as f32 * row_height + position.offset_in_item.as_f32()
        }
        .clamp(0.0, max);
        Some((row_height, max, offset, viewport))
    }

    fn terminal_scrollbar_offset_at(&self, y: Pixels) -> Option<f32> {
        let (_, max, _, _) = self.terminal_scroll_metrics()?;
        let top = self.terminal.list_top.get() + 4.0;
        let height = (self.terminal.list_height.get() - 8.0).max(1.0);
        let ratio = ((y.as_f32() - top) / height).clamp(0.0, 1.0);
        Some(ratio * max)
    }

    fn terminal_scrollbar_drag_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        if !self.terminal.scroll.is_scrollbar_dragging() {
            return;
        }
        let Some((row_height, max, _, _)) = self.terminal_scroll_metrics() else {
            return;
        };
        let Some(offset) = self.terminal_scrollbar_offset_at(y) else {
            return;
        };
        if offset >= max - 0.5 {
            self.terminal.auto_follow = true;
            self.terminal.follow_paused_by_scroll = false;
            self.terminal.scroll.set_follow_mode(FollowMode::Tail);
            self.terminal.scroll.scroll_to_end();
        } else {
            self.terminal.auto_follow = false;
            self.terminal.follow_paused_by_scroll = true;
            let count = self.terminal.visible.len();
            let position = (offset / row_height.max(1.0)).clamp(0.0, count as f32);
            let item_ix = (position.floor() as usize).min(count.saturating_sub(1));
            let offset_in_item = px(((position - item_ix as f32) * row_height).max(0.0));
            self.terminal.scroll.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item,
            });
        }
        cx.notify();
    }

    pub(crate) fn terminal_scrollbar_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.terminal.scroll.is_scrollbar_dragging() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.terminal_scrollbar_drag_end(cx);
            return;
        }
        self.terminal_scrollbar_drag_to(event.position.y, cx);
    }

    pub(crate) fn terminal_scrollbar_drag_end(&mut self, cx: &mut Context<Self>) {
        if !self.terminal.scroll.is_scrollbar_dragging() {
            return;
        }
        self.terminal.scroll.scrollbar_drag_ended();
        cx.notify();
    }
}
