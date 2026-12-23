//! Receiver scrollbar: row-indexed geometry, track clicks, drag, markers, and follow-tail restore.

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
    pub(crate) fn terminal_scrollbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((geometry, _, _, _)) = self.terminal_scroll_metrics() else {
            return div().into_any_element();
        };
        let markers = self.terminal_scrollbar_markers();
        let dragging = self.terminal.scroll.is_scrollbar_dragging();
        let following = self.terminal.scroll.is_following_tail();
        let focus = self.terminal.focus.clone();
        fine_scrollbar_shell(
            "terminal-scrollbar",
            "terminal-scrollbar-group",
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
                this.terminal.clear_armed_at = None;
                this.terminal.ctx_menu = None;
                this.terminal.scroll.scrollbar_drag_started();
                this.terminal_scrollbar_drag_to(event.position.y, cx);
                cx.stop_propagation();
            }),
        )
        .into_any_element()
    }

    fn terminal_scrollbar_markers(&self) -> Vec<f32> {
        if self.terminal.query.trim().is_empty() {
            return Vec::new();
        }
        let total = self.terminal.visible.len();
        bucket_marker_fractions(total, 0..total, 36)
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

    fn terminal_scroll_metrics(&self) -> Option<(ScrollbarGeometry, f32, f32, f32)> {
        let count = self.terminal.visible.len();
        if count == 0 {
            return None;
        }
        let viewport = self.terminal.list_height.get();
        let row_height = self.terminal_row_height_estimate();
        let total = count as f32 * row_height;
        let max = (total - viewport).max(0.0);
        let position = self.terminal.scroll.logical_scroll_top();
        let offset = if self.terminal.scroll.is_following_tail() || position.item_ix >= count {
            max
        } else {
            position.item_ix as f32 * row_height + position.offset_in_item.as_f32()
        }
        .clamp(0.0, max);
        let geometry = compute_scrollbar_geometry(viewport, total, offset, 28.0, 4.0)?;
        Some((geometry, row_height, max, offset))
    }

    fn terminal_scrollbar_drag_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        if !self.terminal.scroll.is_scrollbar_dragging() {
            return;
        }
        let Some((_, row_height, max, _)) = self.terminal_scroll_metrics() else {
            return;
        };
        let offset = scrollable_offset_from_y(
            y,
            self.terminal.list_top.get(),
            self.terminal.list_height.get(),
            max,
            4.0,
        );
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
