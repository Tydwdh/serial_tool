//! Text input entity (single-line and multiline) with full IME, UTF-16 selection,
//! clipboard and grapheme-aware editing.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, EntityInputHandler, FocusHandle,
    Focusable, Font, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Role, ShapedLine, SharedString, UTF16Selection, Window, actions, div, point,
    prelude::*, px, relative,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme;

mod element;
mod helpers;
mod scroll;
use element::TextElement;
use helpers::{
    cursor_at_first_line, cursor_at_last_line, line_index_for_offset, line_ranges, normalize_paste,
    scroll_line_for_cursor, visible_rows_for_height,
};

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Enter,
        Submit,
        Escape,
    ]
);

/// Input entity rendered by parent views inside their own styled border;
/// values are polled on tick. Multiline inputs insert `\n` on Enter and expose
/// Ctrl+Enter through [`TextInput::submit_count`].
pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    a11y_label: Option<SharedString>,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_lines: Vec<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    last_scroll_line: usize,
    last_visible_rows: usize,
    manual_scroll: Option<(usize, usize)>,
    is_selecting: bool,
    multiline: bool,
    max_lines: usize,
    masked: bool,
    text_size: Pixels,
    line_height: Pixels,
    font: Font,
    text_color: Hsla,
    placeholder_color: Hsla,
    cursor_color: Hsla,
    selection_color: Hsla,
    scrollbar_color: Hsla,
    submit_count: u64,
    submit_on_enter: bool,
    history_navigation: bool,
    history_up_count: u64,
    history_down_count: u64,
    escape_count: u64,
}

impl TextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        initial: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: initial.into(),
            placeholder: placeholder.into(),
            a11y_label: None,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_lines: Vec::new(),
            last_bounds: None,
            last_scroll_line: 0,
            last_visible_rows: 1,
            manual_scroll: None,
            is_selecting: false,
            multiline: false,
            max_lines: 1,
            masked: false,
            text_size: px(12.),
            line_height: px(20.),
            font: theme::ui_font(FontWeight::NORMAL),
            text_color: theme::c(theme::TEXT_PRIMARY).into(),
            placeholder_color: theme::c(theme::TEXT_MUTED).into(),
            cursor_color: theme::c(theme::ACCENT).into(),
            selection_color: theme::accent_with_alpha(0.28).into(),
            scrollbar_color: theme::c(theme::TEXT_MUTED).into(),
            submit_count: 0,
            submit_on_enter: false,
            history_navigation: false,
            history_up_count: 0,
            history_down_count: 0,
            escape_count: 0,
        }
    }

    pub fn mono(mut self) -> Self {
        self.font = theme::mono_font(FontWeight::NORMAL);
        self
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self.max_lines = 5;
        self
    }

    pub fn max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = max_lines.max(1);
        self
    }

    /// 以等字节宽度的圆点遮蔽显示，但保留真实内容供表单读取。
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    pub fn line_count(&self) -> usize {
        if !self.multiline {
            return 1;
        }
        self.content.bytes().filter(|byte| *byte == b'\n').count() + 1
    }

    pub fn font_size(mut self, size: Pixels) -> Self {
        self.text_size = size;
        self.line_height = size + px(5.);
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.a11y_label = Some(label.into());
        self
    }

    pub fn value(&self) -> &str {
        &self.content
    }

    pub fn set_text_silent(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        self.content = text;
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_lines.clear();
        self.last_scroll_line = 0;
        self.manual_scroll = None;
        cx.notify();
    }

    pub fn set_value(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.content = text.into();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_lines.clear();
        self.last_scroll_line = 0;
        self.manual_scroll = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn submit_count(&self) -> u64 {
        self.submit_count
    }

    /// 单行输入按 Enter 直接触发提交计数，而不是插入内容。
    pub fn submit_on_enter(mut self) -> Self {
        self.submit_on_enter = true;
        self
    }

    /// Up/Down 不再移动单行光标，而是递增历史翻页计数供宿主轮询。
    pub fn history_navigation(mut self) -> Self {
        self.history_navigation = true;
        self
    }

    pub fn history_up_count(&self) -> u64 {
        self.history_up_count
    }

    pub fn history_down_count(&self) -> u64 {
        self.history_down_count
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.submit_on_enter && !self.multiline {
            self.submit_count = self.submit_count.wrapping_add(1);
            cx.notify();
            return;
        }
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    fn submit(&mut self, _: &Submit, _window: &mut Window, cx: &mut Context<Self>) {
        self.submit_count = self.submit_count.wrapping_add(1);
        cx.notify();
    }
}

impl TextInput {
    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.current_line_range().start;
        self.move_to(target, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.current_line_range().end;
        self.move_to(target, window, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_navigation
            && cursor_at_first_line(&self.content, self.cursor_offset(), self.multiline)
        {
            self.history_up_count = self.history_up_count.wrapping_add(1);
            cx.notify();
            return;
        }
        self.move_vertical(-1, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        if self.history_navigation
            && cursor_at_last_line(&self.content, self.cursor_offset(), self.multiline)
        {
            self.history_down_count = self.history_down_count.wrapping_add(1);
            cx.notify();
            return;
        }
        self.move_vertical(1, window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        window.request_virtual_keyboard();

        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let normalized = normalize_paste(&text, self.multiline);
            self.replace_text_in_range(None, &normalized, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        self.index_for_point(position)
    }

    fn visible_line_count(&self) -> usize {
        if !self.multiline {
            return 1;
        }
        self.line_count().min(self.max_lines)
    }

    fn index_for_point(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(bounds) = self.last_bounds.as_ref() else {
            return 0;
        };
        let ranges = line_ranges(&self.content);
        let visible_rows = visible_rows_for_height(bounds.size.height, self.line_height);
        let relative_y = (position.y - bounds.top()).as_f32().max(0.0);
        let line_height = self.line_height.as_f32().max(1.0);
        let row_in_view = ((relative_y / line_height).floor() as usize).min(visible_rows - 1);
        let index = (self.last_scroll_line + row_in_view).min(ranges.len().saturating_sub(1));
        let (Some(range), Some(line)) = (ranges.get(index), self.last_lines.get(index)) else {
            return self.content.len();
        };
        let local = line
            .closest_index_for_x(position.x - bounds.left())
            .min(range.len());
        (range.start + local).min(range.end)
    }

    fn point_for_offset(&self, offset: usize, bounds: &Bounds<Pixels>) -> Option<Point<Pixels>> {
        let ranges = line_ranges(&self.content);
        let index = line_index_for_offset(&ranges, offset);
        let range = ranges.get(index)?;
        let line = self.last_lines.get(index)?;
        let local = offset.saturating_sub(range.start).min(range.len());
        let row = index.saturating_sub(self.last_scroll_line) as f32;
        Some(point(
            bounds.left() + line.x_for_index(local),
            bounds.top() + px(row * self.line_height.as_f32()),
        ))
    }

    fn current_line_range(&self) -> Range<usize> {
        let ranges = line_ranges(&self.content);
        let index = line_index_for_offset(&ranges, self.cursor_offset());
        ranges.get(index).cloned().unwrap_or(0..self.content.len())
    }

    fn move_vertical(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline {
            return;
        }
        let ranges = line_ranges(&self.content);
        let current = line_index_for_offset(&ranges, self.cursor_offset());
        let target = (current as isize + delta).clamp(0, ranges.len().saturating_sub(1) as isize);
        let Some(range) = ranges.get(target as usize) else {
            return;
        };
        let local = self.cursor_offset().saturating_sub(ranges[current].start);
        let offset = (range.start + local).min(range.end);
        self.move_to(offset, window, cx);
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    pub fn reset(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_lines.clear();
        self.last_bounds = None;
        self.last_scroll_line = 0;
        self.manual_scroll = None;
        self.is_selecting = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        self.manual_scroll = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.manual_scroll = None;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.last_lines.is_empty() {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let start = self.point_for_offset(range.start, &bounds)?;
        let end = self.point_for_offset(range.end, &bounds)?;
        Some(Bounds::from_corners(
            start,
            point(end.x, end.y + self.line_height),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let _ = self.last_bounds?;
        Some(self.offset_to_utf16(self.index_for_point(point)))
    }
}

impl TextInput {
    fn sync_theme(&mut self) {
        self.text_color = theme::c(theme::TEXT_PRIMARY).into();
        self.placeholder_color = theme::c(theme::TEXT_MUTED).into();
        self.cursor_color = theme::c(theme::ACCENT).into();
        let mut selection = theme::c(theme::ACCENT);
        selection.a = 0.28;
        self.selection_color = selection.into();
        let mut scrollbar = theme::c(theme::TEXT_MUTED);
        scrollbar.a = 0.55;
        self.scrollbar_color = scrollbar.into();
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_theme();
        let height = px((self.line_height.as_f32() * self.visible_line_count() as f32).ceil());
        let focus_handle = self.focus_handle(cx);
        let a11y_label = self
            .a11y_label
            .clone()
            .unwrap_or_else(|| self.placeholder.clone());
        let a11y_value = self.content.clone();
        div()
            .id(ElementId::from(&focus_handle))
            .role(Role::TextInput)
            .aria_label(a11y_label)
            .aria_value(a11y_value)
            .aria_placeholder(self.placeholder.clone())
            .flex()
            .w_full()
            .h(height)
            .max_h(relative(1.))
            .min_h(px(0.))
            .overflow_hidden()
            .key_context("TextInput")
            .track_focus(&focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::escape))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .font(self.font.clone())
            .text_size(self.text_size)
            .line_height(self.line_height)
            .child(
                div()
                    .h_full()
                    .w_full()
                    .min_h(px(0.))
                    .child(TextElement { input: cx.entity() }),
            )
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ranges_splits_on_newlines_including_trailing_empty_line() {
        assert_eq!(line_ranges(""), vec![0..0]);
        assert_eq!(line_ranges("ab\ncd"), vec![0..2, 3..5]);
        assert_eq!(line_ranges("a\n"), vec![0..1, 2..2]);
        assert_eq!(line_ranges("\n\n"), vec![0..0, 1..1, 2..2]);
    }

    #[test]
    fn line_index_for_offset_maps_newline_to_previous_line_end() {
        let ranges = line_ranges("ab\ncd");
        assert_eq!(line_index_for_offset(&ranges, 0), 0);
        assert_eq!(line_index_for_offset(&ranges, 2), 0);
        assert_eq!(line_index_for_offset(&ranges, 3), 1);
        assert_eq!(line_index_for_offset(&ranges, 5), 1);
    }

    #[test]
    fn visible_rows_follow_available_height_with_at_least_one_row() {
        assert_eq!(visible_rows_for_height(px(17.5), px(17.5)), 1);
        assert_eq!(visible_rows_for_height(px(35.0), px(17.5)), 2);
        assert_eq!(visible_rows_for_height(px(50.0), px(17.5)), 2);
        assert_eq!(visible_rows_for_height(px(0.0), px(17.5)), 1);
        assert_eq!(visible_rows_for_height(px(30.0), px(0.0)), 1);
    }

    #[test]
    fn scroll_line_keeps_cursor_within_visible_rows() {
        assert_eq!(scroll_line_for_cursor(0, 10, 3), 0);
        assert_eq!(scroll_line_for_cursor(1, 10, 3), 0);
        assert_eq!(scroll_line_for_cursor(2, 10, 3), 0);
        assert_eq!(scroll_line_for_cursor(4, 10, 3), 2);
        assert_eq!(scroll_line_for_cursor(9, 10, 3), 7);
        assert_eq!(scroll_line_for_cursor(9, 2, 3), 0);
        assert_eq!(scroll_line_for_cursor(5, 10, 2), 4);
    }

    #[test]
    fn paste_normalizes_crlf_without_double_spaces() {
        assert_eq!(normalize_paste("a\r\nb", false), "a b");
        assert_eq!(normalize_paste("a\rb\nc", false), "a b c");
        assert_eq!(normalize_paste("a\r\nb", true), "a\nb");
        assert_eq!(normalize_paste("a\rb", true), "a\nb");
    }
}
