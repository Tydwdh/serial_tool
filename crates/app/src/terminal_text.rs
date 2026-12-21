use super::*;
use crate::terminal_selection::{terminal_content, terminal_full_text};

/// 接收区元数据列宽随等宽字号同步缩放，保证整行字号一致且不截断常规值。
pub(crate) fn terminal_column_widths(font_size: f32) -> (f32, f32, f32) {
    let time = (font_size * 7.25 + 4.0).max(86.0);
    let port = (font_size * 4.8 + 8.0).max(54.0);
    let dir = (font_size * 1.9 + 16.0).max(38.0);
    (time, port, dir)
}
const NAV_HIGHLIGHT_DURATION: f32 = 1.5;
const NAV_HIGHLIGHT_FADE: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextPoint {
    pub(crate) row_id: u64,
    pub(crate) offset: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TerminalTextBounds {
    pub(crate) start_pos: usize,
    pub(crate) start: TextPoint,
    pub(crate) end_pos: usize,
    pub(crate) end: TextPoint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TerminalRowPressAction {
    Navigate,
    CharSelect,
    LineSelect,
}

fn terminal_row_press_action(
    click_count: usize,
    ctrl: bool,
    shift: bool,
    has_text_point: bool,
) -> TerminalRowPressAction {
    if click_count >= 2 {
        TerminalRowPressAction::Navigate
    } else if !ctrl && !shift && has_text_point {
        TerminalRowPressAction::CharSelect
    } else {
        TerminalRowPressAction::LineSelect
    }
}

#[derive(Debug, Default)]
pub(crate) struct TerminalTextSelection {
    anchor: Option<TextPoint>,
    focus: Option<TextPoint>,
    dragging: bool,
    moved: bool,
}

impl TerminalTextSelection {
    pub(crate) fn sync_rows(&mut self, keys: &[u64]) {
        let visible = |point: TextPoint| keys.contains(&point.row_id);
        if self.anchor.is_some_and(|point| !visible(point))
            || self.focus.is_some_and(|point| !visible(point))
        {
            self.clear();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
        self.moved = false;
    }

    pub(crate) fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub(crate) fn begin(&mut self, point: TextPoint) {
        self.anchor = Some(point);
        self.focus = Some(point);
        self.dragging = true;
        self.moved = false;
    }

    pub(crate) fn update(&mut self, point: TextPoint) -> bool {
        if !self.dragging || self.focus == Some(point) {
            return false;
        }
        self.focus = Some(point);
        if self.anchor != Some(point) {
            self.moved = true;
        }
        true
    }

    /// 结束字符拖选；若只是原地点击文本（未拖动），返回待整行选中的行 id。
    pub(crate) fn release(&mut self) -> Option<u64> {
        if !self.dragging {
            return None;
        }
        self.dragging = false;
        if self.moved {
            return None;
        }
        let row_id = self.anchor.map(|point| point.row_id);
        self.clear();
        row_id
    }

    pub(crate) fn points(&self) -> Option<(TextPoint, TextPoint)> {
        Some((self.anchor?, self.focus?))
    }
}

pub(crate) fn char_is_wide(ch: char) -> bool {
    let code = ch as u32;
    matches!(code,
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1FAFF
        | 0x20000..=0x3FFFD
    )
}

fn text_x_in_body(x: f32, body_left: f32, body_width: f32, clamp: bool) -> bool {
    clamp || (x >= body_left && x <= body_left + body_width)
}

pub(crate) fn offset_for_cells(text: &str, target_cell: f32, clamp: bool) -> Option<usize> {
    let total_cells: f32 = text
        .chars()
        .map(|ch| if char_is_wide(ch) { 2.0 } else { 1.0 })
        .sum();
    if !clamp && (total_cells <= 0.0 || target_cell < 0.0 || target_cell > total_cells) {
        return None;
    }
    let target_cell = target_cell.clamp(0.0, total_cells);
    let mut cursor = 0.0;
    let mut byte = 0;
    for ch in text.chars() {
        let width = if char_is_wide(ch) { 2.0 } else { 1.0 };
        if target_cell < cursor + width {
            return Some(if target_cell < cursor + width * 0.5 {
                byte
            } else {
                byte + ch.len_utf8()
            });
        }
        cursor += width;
        byte += ch.len_utf8();
    }
    Some(text.len())
}

fn clamp_char_boundary(text: &str, offset: usize, round_up: bool) -> usize {
    let mut offset = offset.min(text.len());
    if round_up {
        while offset < text.len() && !text.is_char_boundary(offset) {
            offset += 1;
        }
    } else {
        while offset > 0 && !text.is_char_boundary(offset) {
            offset -= 1;
        }
    }
    offset
}

pub(crate) fn selection_range_for_row(
    text: &str,
    row_pos: usize,
    bounds: TerminalTextBounds,
) -> std::ops::Range<usize> {
    let len = text.len();
    let (first, last) = if bounds.start_pos == bounds.end_pos {
        (bounds.start.offset.min(len), bounds.end.offset.min(len))
    } else if row_pos == bounds.start_pos {
        (bounds.start.offset.min(len), len)
    } else if row_pos == bounds.end_pos {
        (0, bounds.end.offset.min(len))
    } else {
        (0, len)
    };
    let first = clamp_char_boundary(text, first, true);
    let last = clamp_char_boundary(text, last, false);
    if first < last {
        first..last
    } else {
        first..first
    }
}

pub(crate) fn join_selected_parts(parts: Vec<String>, single_row: bool) -> Option<String> {
    if parts.is_empty() {
        return None;
    }
    let text = parts.join("\n");
    if single_row && text.is_empty() {
        None
    } else {
        Some(text)
    }
}

impl Showcase {
    fn terminal_row_by_id(&self, row_id: u64) -> Option<&TermRow> {
        self.terminal
            .rows
            .binary_search_by_key(&row_id, |row| row.id)
            .ok()
            .and_then(|index| self.terminal.rows.get(index))
    }

    fn terminal_text_point_at(
        &self,
        row_id: u64,
        position: Point<Pixels>,
        clamp: bool,
    ) -> Option<TextPoint> {
        let row = self.terminal_row_by_id(row_id)?;
        let text = terminal_content(row, self.terminal.view_mode);
        let char_width = self.terminal.char_width.get();
        let char_width = if char_width > 0.0 {
            char_width
        } else {
            self.settings.monospace_font_size * 0.6
        };
        let visible_pos = self.terminal.visible.iter().position(|index| {
            self.terminal
                .rows
                .get(*index)
                .is_some_and(|candidate| candidate.id == row_id)
        })?;
        let bounds = self
            .terminal
            .row_bounds
            .borrow()
            .get(&row_id)
            .copied()
            .or_else(|| self.terminal.scroll.bounds_for_item(visible_pos));
        let (row_left, row_top, row_width) = match bounds {
            Some(bounds) => (
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
            ),
            None => (
                self.terminal.list_left.get(),
                position.y.as_f32() - 7.0,
                self.terminal.list_width.get(),
            ),
        };
        let (time_w, port_w, dir_w) = terminal_column_widths(self.settings.monospace_font_size);
        let body_offset = 14.0 + time_w + 9.0 + port_w + 9.0 + dir_w + 9.0;
        let body_width = if self.terminal.view_mode == TerminalMode::Hex {
            TERMINAL_HEX_COLUMN_WIDTH.min((row_width - body_offset - 14.0 - 9.0).max(char_width))
        } else {
            (row_width - body_offset - 14.0).max(char_width)
        };
        let columns = (body_width / char_width).floor().max(1.0);
        let line_height = self.settings.monospace_font_size * 1.618;
        let relative_y = (position.y.as_f32() - row_top - 7.0).max(0.0);
        let line = (relative_y / line_height).floor();
        let body_left = row_left + body_offset;
        if !text_x_in_body(position.x.as_f32(), body_left, body_width, clamp) {
            return None;
        }
        let column = ((position.x.as_f32() - body_left) / char_width).max(0.0);
        let offset = offset_for_cells(&text, line * columns + column, clamp)?;
        Some(TextPoint { row_id, offset })
    }

    pub(crate) fn terminal_text_bounds(&self) -> Option<TerminalTextBounds> {
        let (anchor, focus) = self.terminal.text_selection.points()?;
        let keys = &self.terminal.selection.row_keys;
        let anchor_pos = keys.iter().position(|key| *key == anchor.row_id)?;
        let focus_pos = keys.iter().position(|key| *key == focus.row_id)?;
        if anchor_pos < focus_pos || (anchor_pos == focus_pos && anchor.offset <= focus.offset) {
            Some(TerminalTextBounds {
                start_pos: anchor_pos,
                start: anchor,
                end_pos: focus_pos,
                end: focus,
            })
        } else {
            Some(TerminalTextBounds {
                start_pos: focus_pos,
                start: focus,
                end_pos: anchor_pos,
                end: anchor,
            })
        }
    }

    pub(crate) fn terminal_text_range_for_row(
        &self,
        bounds: Option<TerminalTextBounds>,
        row_pos: usize,
        row_id: u64,
    ) -> Option<std::ops::Range<usize>> {
        let bounds = bounds?;
        if row_pos < bounds.start_pos || row_pos > bounds.end_pos {
            return None;
        }
        if self.terminal.selection.row_keys.get(row_pos) != Some(&row_id) {
            return None;
        }
        let row = self.terminal_row_by_id(row_id)?;
        let text = terminal_content(row, self.terminal.view_mode);
        let range = selection_range_for_row(&text, row_pos, bounds);
        if range.is_empty() { None } else { Some(range) }
    }

    pub(crate) fn terminal_selected_text(&self) -> Option<String> {
        let bounds = self.terminal_text_bounds()?;
        let mut parts = Vec::with_capacity(bounds.end_pos - bounds.start_pos + 1);
        for position in bounds.start_pos..=bounds.end_pos {
            let Some(row_id) = self.terminal.selection.row_keys.get(position).copied() else {
                parts.push(String::new());
                continue;
            };
            let Some(row) = self.terminal_row_by_id(row_id) else {
                parts.push(String::new());
                continue;
            };
            let text = terminal_content(row, self.terminal.view_mode);
            let range = selection_range_for_row(&text, position, bounds);
            parts.push(text[range].to_owned());
        }
        join_selected_parts(parts, bounds.start_pos == bounds.end_pos)
    }

    pub(crate) fn terminal_row_mouse_down(
        &mut self,
        index: usize,
        row_id: u64,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.term_export_menu = false;
        let ctrl = event.modifiers.control || event.modifiers.platform;
        let shift = event.modifiers.shift;
        let text_point = if ctrl || shift {
            None
        } else {
            self.terminal_text_point_at(row_id, event.position, false)
        };
        match terminal_row_press_action(event.click_count, ctrl, shift, text_point.is_some()) {
            TerminalRowPressAction::Navigate => self.terminal_navigate_to_row(row_id, cx),
            TerminalRowPressAction::CharSelect => {
                let Some(point) = text_point else {
                    return;
                };
                self.terminal.selection.clear();
                self.terminal.ctx_menu = None;
                self.terminal.text_selection.begin(point);
                cx.notify();
            }
            TerminalRowPressAction::LineSelect => {
                self.terminal.text_selection.clear();
                self.terminal_left_press(index, ctrl, shift, cx);
            }
        }
    }

    pub(crate) fn terminal_row_pointer_move(
        &mut self,
        index: usize,
        row_id: u64,
        position: Point<Pixels>,
    ) -> bool {
        if self.terminal.text_selection.is_dragging() {
            let Some(point) = self.terminal_text_point_at(row_id, position, true) else {
                return false;
            };
            return self.terminal.text_selection.update(point);
        }
        self.terminal_drag_to(index)
    }

    pub(crate) fn terminal_mouse_up(&mut self, cx: &mut Context<Self>) {
        if let Some(row_id) = self.terminal.text_selection.release() {
            self.terminal.selection.select_only(row_id);
            self.terminal.text_selection.clear();
            cx.notify();
            return;
        }
        let was_dragging = self.terminal.selection.pointer_active;
        self.terminal_end_drag();
        if was_dragging {
            cx.notify();
        }
    }

    pub(crate) fn terminal_navigate_to_row(&mut self, row_id: u64, cx: &mut Context<Self>) {
        self.terminal.clear_armed_at = None;
        self.terminal.query.clear();
        self.terminal.filter = TermFilter::All;
        self.terminal.dirty_visible = true;
        self.terminal.auto_follow = false;
        self.terminal.follow_paused_by_scroll = false;
        self.terminal.ctx_menu = None;
        self.terminal.text_selection.clear();
        self.term_search.update(cx, |input, cx| {
            input.set_text_silent(String::new(), cx);
        });
        self.terminal.rebuild_visible();
        self.terminal.search_match_row = None;
        let position = self.terminal.visible.iter().position(|index| {
            self.terminal
                .rows
                .get(*index)
                .is_some_and(|row| row.id == row_id)
        });
        if let Some(position) = position {
            self.terminal.selection.select_only(row_id);
            self.terminal.scroll.set_follow_mode(FollowMode::Normal);
            self.terminal.row_bounds.borrow_mut().remove(&row_id);
            self.terminal.scroll.scroll_to_reveal_item(position);
            self.terminal.center_pending = Some(row_id);
            self.terminal.nav_highlight = Some((row_id, Instant::now()));
        } else {
            self.terminal.center_pending = None;
            self.terminal.nav_highlight = None;
        }
        cx.notify();
    }

    pub(crate) fn terminal_step_search_match(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.terminal.rebuild_visible();
        let len = self.terminal.selection.row_keys.len();
        if len == 0 {
            return;
        }
        let current = self.terminal.search_match_row.and_then(|row_id| {
            self.terminal
                .selection
                .row_keys
                .iter()
                .position(|key| *key == row_id)
        });
        let next = match current {
            Some(position) => ((position as i32 + delta).rem_euclid(len as i32)) as usize,
            None if delta < 0 => len - 1,
            None => 0,
        };
        let row_id = self.terminal.selection.row_keys[next];
        self.terminal.search_match_row = Some(row_id);
        self.terminal.clear_armed_at = None;
        self.terminal.ctx_menu = None;
        self.terminal.text_selection.clear();
        self.terminal.selection.select_only(row_id);
        self.terminal.auto_follow = false;
        self.terminal.follow_paused_by_scroll = false;
        self.terminal.scroll.set_follow_mode(FollowMode::Normal);
        self.terminal.row_bounds.borrow_mut().remove(&row_id);
        self.terminal.scroll.scroll_to_reveal_item(next);
        self.terminal.center_pending = Some(row_id);
        self.terminal.nav_highlight = Some((row_id, Instant::now()));
        cx.notify();
    }

    pub(crate) fn terminal_navigation_bg(&self, row_id: u64) -> Option<gpui::Rgba> {
        let (target, start) = self.terminal.nav_highlight?;
        if target != row_id {
            return None;
        }
        let elapsed = start.elapsed().as_secs_f32();
        if elapsed >= NAV_HIGHLIGHT_DURATION {
            return None;
        }
        let alpha = if elapsed > NAV_HIGHLIGHT_DURATION - NAV_HIGHLIGHT_FADE {
            ((NAV_HIGHLIGHT_DURATION - elapsed) / NAV_HIGHLIGHT_FADE).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let alpha = (70.0 * alpha).round() as u32;
        Some(tool_ui::theme::accent_with_alpha(alpha as f32 / 255.0))
    }

    pub(crate) fn tick_terminal_nav_highlight(&mut self) -> bool {
        crate::app_types::center_pending_row(
            &mut self.terminal.center_pending,
            &self.terminal.row_bounds,
            &self.terminal.list_top,
            &self.terminal.list_height,
            &self.terminal.scroll,
        );
        let Some((_, start)) = self.terminal.nav_highlight else {
            self.terminal.center_pending = None;
            return false;
        };
        if start.elapsed() >= Duration::from_secs_f32(NAV_HIGHLIGHT_DURATION) {
            self.terminal.nav_highlight = None;
            self.terminal.center_pending = None;
        }
        true
    }

    pub(crate) fn terminal_copy_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.terminal.selection.selected_count() > 0 {
            let rows = self.terminal_selected_rows();
            let text = terminal_full_text(&rows, self.terminal.view_mode);
            let count = rows.len();
            self.copy_terminal_clipboard(
                text,
                format!("已复制 {count} 行（含时间、端口和方向）"),
                cx,
            );
            return;
        }
        if let Some(text) = self.terminal_selected_text() {
            self.terminal.text_selection.clear();
            self.copy_terminal_clipboard(text, "已复制所选文本".to_owned(), cx);
            return;
        }
        self.status_message = "请先选择要复制的接收行或文本".to_owned();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_initial_click_requires_body_bounds() {
        assert!(text_x_in_body(100.0, 100.0, 360.0, false));
        assert!(text_x_in_body(460.0, 100.0, 360.0, false));
        assert!(!text_x_in_body(99.9, 100.0, 360.0, false));
        assert!(!text_x_in_body(460.1, 100.0, 360.0, false));
        assert!(text_x_in_body(500.0, 100.0, 360.0, true));
    }

    #[test]
    fn offset_for_cells_maps_ascii_wide_and_clamped_offsets() {
        assert_eq!(offset_for_cells("ABC", 0.0, false), Some(0));
        assert_eq!(offset_for_cells("ABC", 0.4, false), Some(0));
        assert_eq!(offset_for_cells("ABC", 0.6, false), Some(1));
        assert_eq!(offset_for_cells("ABC", 3.0, false), Some(3));
        assert_eq!(offset_for_cells("ABC", 9.9, false), None);
        assert_eq!(offset_for_cells("中A", 1.5, false), Some(3));
        assert_eq!(offset_for_cells("A", 9.9, true), Some(1));
    }

    #[test]
    fn row_press_action_keeps_modifiers_out_of_char_selection() {
        assert_eq!(
            terminal_row_press_action(1, false, false, true),
            TerminalRowPressAction::CharSelect
        );
        assert_eq!(
            terminal_row_press_action(1, true, false, true),
            TerminalRowPressAction::LineSelect
        );
        assert_eq!(
            terminal_row_press_action(1, false, true, true),
            TerminalRowPressAction::LineSelect
        );
        assert_eq!(
            terminal_row_press_action(1, true, true, true),
            TerminalRowPressAction::LineSelect
        );
        assert_eq!(
            terminal_row_press_action(1, false, false, false),
            TerminalRowPressAction::LineSelect
        );
        assert_eq!(
            terminal_row_press_action(2, false, false, true),
            TerminalRowPressAction::Navigate
        );
    }

    #[test]
    fn selected_text_keeps_empty_rows_and_drops_single_empty_selection() {
        let p1 = TextPoint {
            row_id: 1,
            offset: 0,
        };
        let p2 = TextPoint {
            row_id: 3,
            offset: 0,
        };
        let range = selection_range_for_row(
            "abc",
            1,
            TerminalTextBounds {
                start_pos: 0,
                start: p1,
                end_pos: 2,
                end: p2,
            },
        );
        assert_eq!(range, 0..3);
        // 中间空行必须生成空片段，joined 结果保留两个换行。
        assert_eq!(
            join_selected_parts(vec!["a".to_owned(), String::new(), String::new()], false),
            Some("a\n\n".to_owned())
        );
        assert_eq!(join_selected_parts(vec![String::new()], true), None);
        assert_eq!(
            join_selected_parts(vec!["a".to_owned()], true),
            Some("a".to_owned())
        );
    }

    #[test]
    fn terminal_row_hover_is_suppressed_during_selection() {
        use crate::terminal::terminal_row_hover_enabled;

        assert!(terminal_row_hover_enabled(false, false, false));
        assert!(!terminal_row_hover_enabled(true, false, false));
        assert!(!terminal_row_hover_enabled(false, true, false));
        assert!(!terminal_row_hover_enabled(false, false, true));
    }

    #[test]
    fn text_selection_release_selects_row_only_without_drag() {
        let p1 = TextPoint {
            row_id: 7,
            offset: 1,
        };
        let p2 = TextPoint {
            row_id: 7,
            offset: 3,
        };
        let mut sel = TerminalTextSelection::default();
        sel.begin(p1);
        assert_eq!(sel.release(), Some(7));
        assert!(sel.points().is_none());
        sel.begin(p1);
        assert!(sel.update(p2));
        assert_eq!(sel.release(), None);
        assert_eq!(sel.points(), Some((p1, p2)));
        sel.sync_rows(&[8]);
        assert!(sel.points().is_none());
    }
}
