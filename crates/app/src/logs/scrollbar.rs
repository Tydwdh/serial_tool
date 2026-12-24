//! System log panel scrollbar: row-indexed geometry, drag, search markers, and follow-tail.

use gpui::{
    AnyElement, Context, FollowMode, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Window, div, prelude::*, px,
};

use crate::WorkbenchApp;
use crate::app::scrollbar::{
    ScrollbarGeometry, bucket_marker_fractions, compute_scrollbar_geometry, fine_scrollbar_shell,
    scrollable_offset_from_y,
};

impl WorkbenchApp {
    pub(crate) fn logs_scrollbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((geometry, _, _)) = self.logs_scroll_metrics() else {
            return div().into_any_element();
        };
        let markers = if self.logs.query.trim().is_empty() {
            Vec::new()
        } else {
            let total = self.logs.visible.len();
            bucket_marker_fractions(total, 0..total, 36)
        };
        let dragging = self.logs.scroll.is_scrollbar_dragging();
        let following = self.logs.scroll.is_following_tail();
        let focus = self.logs.focus.clone();
        fine_scrollbar_shell(
            "logs-scrollbar",
            "logs-scrollbar-group",
            4.0,
            geometry,
            following,
            dragging,
            &markers,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if let Some(focus) = focus.as_ref() {
                    window.focus(focus, cx);
                }
                this.logs.clear_armed_at = None;
                this.logs.ctx_menu = None;
                this.logs.scroll.scrollbar_drag_started();
                this.logs_scrollbar_drag_to(event.position.y, cx);
                cx.stop_propagation();
            }),
        )
        .into_any_element()
    }

    fn logs_row_height_estimate(&self) -> f32 {
        let bounds = self.logs.row_bounds.borrow();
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

    fn logs_scroll_metrics(&self) -> Option<(ScrollbarGeometry, f32, f32)> {
        let count = self.logs.visible.len();
        if count == 0 {
            return None;
        }
        let viewport = self.logs.list_height.get();
        let row_height = self.logs_row_height_estimate();
        let total = count as f32 * row_height;
        let max = (total - viewport).max(0.0);
        let position = self.logs.scroll.logical_scroll_top();
        let offset = if self.logs.scroll.is_following_tail() || position.item_ix >= count {
            max
        } else {
            position.item_ix as f32 * row_height + position.offset_in_item.as_f32()
        }
        .clamp(0.0, max);
        let geometry = compute_scrollbar_geometry(viewport, total, offset, 28.0, 4.0)?;
        Some((geometry, row_height, max))
    }

    fn logs_scrollbar_drag_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        if !self.logs.scroll.is_scrollbar_dragging() {
            return;
        }
        let Some((_, row_height, max)) = self.logs_scroll_metrics() else {
            return;
        };
        let offset = scrollable_offset_from_y(
            y,
            self.logs.list_top.get(),
            self.logs.list_height.get(),
            max,
            4.0,
        );
        if offset >= max - 0.5 {
            self.logs.auto_follow = true;
            self.logs.follow_paused_by_scroll = false;
            self.logs.scroll.set_follow_mode(FollowMode::Tail);
            self.logs.scroll.scroll_to_end();
        } else {
            self.logs.auto_follow = false;
            self.logs.follow_paused_by_scroll = true;
            let count = self.logs.visible.len();
            let position = (offset / row_height.max(1.0)).clamp(0.0, count as f32);
            let item_ix = (position.floor() as usize).min(count.saturating_sub(1));
            let offset_in_item = px(((position - item_ix as f32) * row_height).max(0.0));
            self.logs.scroll.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item,
            });
        }
        cx.notify();
    }

    pub(crate) fn logs_scrollbar_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.logs.scroll.is_scrollbar_dragging() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.logs_scrollbar_drag_end(cx);
            return;
        }
        self.logs_scrollbar_drag_to(event.position.y, cx);
    }

    pub(crate) fn logs_scrollbar_drag_end(&mut self, cx: &mut Context<Self>) {
        if !self.logs.scroll.is_scrollbar_dragging() {
            return;
        }
        self.logs.scroll.scrollbar_drag_ended();
        cx.notify();
    }
}
