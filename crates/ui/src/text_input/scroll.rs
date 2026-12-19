//! Multiline wheel scrolling for the custom text input.

use super::TextInput;
use gpui::{Context, ScrollDelta, ScrollEvent, Window};

impl TextInput {
    pub(super) fn on_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.multiline {
            return;
        }
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => -delta.y.as_f32() / self.line_height.as_f32().max(1.0),
            ScrollDelta::Lines(delta) => -delta.y,
        };
        if !delta.is_finite() || delta == 0.0 {
            return;
        }
        let total = self.line_count();
        let visible = self.last_visible_rows.max(1);
        let max_scroll = total.saturating_sub(visible);
        if max_scroll == 0 {
            self.manual_scroll = None;
            return;
        }
        let cursor = self.cursor_offset();
        let current = self
            .manual_scroll
            .filter(|(override_cursor, _)| *override_cursor == cursor)
            .map(|(_, line)| line)
            .unwrap_or(self.last_scroll_line)
            .min(max_scroll);
        let step = if delta.abs() >= 1.0 {
            delta.round() as isize
        } else if delta > 0.0 {
            1
        } else {
            -1
        };
        let next = (current as isize + step).clamp(0, max_scroll as isize) as usize;
        if next != current {
            self.manual_scroll = Some((cursor, next));
            self.last_scroll_line = next;
            cx.notify();
        }
    }
}
