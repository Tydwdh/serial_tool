//! Pointer selection handling for `TextInput`, including drags that leave the
//! element or the OS window (GPUI window-level listeners keep receiving events
//! while the platform holds mouse capture).

use super::TextInput;
use gpui::{
    Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
};

use super::helpers::{line_range_at, word_range_at};

impl TextInput {
    pub(super) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.request_virtual_keyboard();
        let offset = self.index_for_mouse_position(event.position);

        if event.click_count >= 3 {
            self.select_click_range(line_range_at(&self.content, offset), window, cx);
            return;
        }
        if event.click_count == 2 {
            self.select_click_range(word_range_at(&self.content, offset), window, cx);
            return;
        }

        self.is_selecting = true;
        if event.modifiers.shift {
            self.select_to(offset, window, cx);
        } else {
            self.move_to(offset, window, cx)
        }
    }

    fn select_click_range(
        &mut self,
        range: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = range;
        self.selection_reversed = false;
        self.is_selecting = false;
        self.history.break_coalescing();
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    pub(super) fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_selection(event.position, window, cx);
    }

    pub(super) fn on_window_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.is_selecting = false;
            cx.notify();
            return;
        }
        self.select_to(self.index_for_mouse_position(event.position), window, cx);
    }

    pub(super) fn finish_selection(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        self.select_to(self.index_for_mouse_position(position), window, cx);
        self.is_selecting = false;
        cx.notify();
    }
}
