//! 日志消息列的字符级选择、点映射与选区复制。

use super::*;
use crate::terminal_text::{
    TerminalTextBounds, TextPoint, join_selected_parts, offset_for_cells, selection_range_for_row,
};
use gpui::{HighlightStyle, StyledText};

pub(crate) fn logs_column_widths(font_size: f32) -> (f32, f32, f32) {
    let time = (font_size * 7.25 + 4.0).max(86.0);
    let level = (font_size * 3.2 + 14.0).max(48.0);
    let source = (font_size * 9.8).max(108.0);
    (time, level, source)
}
const LOG_RIGHT_PADDING: f32 = 14.0;
const LOG_ROW_PAD_Y: f32 = 7.0;

fn log_row_by_id(logs: &LogState, row_id: u64) -> Option<&LogRow> {
    logs.rows.iter().find(|row| row.id == row_id)
}

fn log_message_cell_width(row_width: f32, char_width: f32, font_size: f32) -> f32 {
    let (time, level, source) = logs_column_widths(font_size);
    let message_x = 14.0 + time + 9.0 + level + 9.0 + source + 9.0;
    (row_width - message_x - LOG_RIGHT_PADDING).max(char_width)
}

impl Showcase {
    fn logs_text_point_at(
        &self,
        row_id: u64,
        position: Point<Pixels>,
        clamp: bool,
    ) -> Option<TextPoint> {
        let row = log_row_by_id(&self.logs, row_id)?;
        let text = row.message.as_str();
        let char_width = (self.settings.monospace_font_size * 0.58).max(4.0);
        let visible_pos = self.logs.visible.iter().position(|index| {
            self.logs
                .rows
                .get(*index)
                .is_some_and(|candidate| candidate.id == row_id)
        })?;
        let bounds = self
            .logs
            .row_bounds
            .borrow()
            .get(&row_id)
            .copied()
            .or_else(|| self.logs.scroll.bounds_for_item(visible_pos))?;
        let row_left = bounds.origin.x.as_f32();
        let row_top = bounds.origin.y.as_f32();
        let row_width = bounds.size.width.as_f32();
        let font_size = self.settings.monospace_font_size;
        let (time, level, source) = logs_column_widths(font_size);
        let message_x = 14.0 + time + 9.0 + level + 9.0 + source + 9.0;
        let message_width = log_message_cell_width(row_width, char_width, font_size);
        let columns = (message_width / char_width).floor().max(1.0);
        let line_height = font_size * 1.618;
        let relative_y = (position.y.as_f32() - row_top - LOG_ROW_PAD_Y).max(0.0);
        let line = (relative_y / line_height).floor();
        let message_left = row_left + message_x;
        let column = ((position.x.as_f32() - message_left) / char_width).max(0.0);
        let offset = offset_for_cells(text, line * columns + column, clamp)?;
        Some(TextPoint { row_id, offset })
    }

    fn logs_text_bounds(&self) -> Option<TerminalTextBounds> {
        let (anchor, focus) = self.logs.message_selection.points()?;
        let keys = &self.logs.selection.row_keys;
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

    pub(crate) fn logs_text_range_for_row(
        &self,
        index: usize,
        row_id: u64,
    ) -> Option<std::ops::Range<usize>> {
        if self.logs.selection.row_keys.get(index) != Some(&row_id) {
            return None;
        }
        let bounds = self.logs_text_bounds()?;
        let row = log_row_by_id(&self.logs, row_id)?;
        let range = selection_range_for_row(&row.message, index, bounds);
        if range.is_empty() { None } else { Some(range) }
    }

    pub(crate) fn logs_selected_message_text(&self) -> Option<String> {
        let bounds = self.logs_text_bounds()?;
        let mut parts = Vec::with_capacity(bounds.end_pos - bounds.start_pos + 1);
        for position in bounds.start_pos..=bounds.end_pos {
            let Some(row_id) = self.logs.selection.row_keys.get(position).copied() else {
                parts.push(String::new());
                continue;
            };
            let Some(row) = log_row_by_id(&self.logs, row_id) else {
                parts.push(String::new());
                continue;
            };
            let range = selection_range_for_row(&row.message, position, bounds);
            parts.push(row.message[range].to_owned());
        }
        join_selected_parts(parts, bounds.start_pos == bounds.end_pos)
    }

    pub(crate) fn logs_row_mouse_down(
        &mut self,
        index: usize,
        row_id: u64,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.log_export_menu = false;
        self.logs.source_menu = false;
        if event.click_count >= 2 {
            self.logs.message_selection.clear();
            self.logs_navigate_to_row(row_id, cx);
            return;
        }
        let ctrl = event.modifiers.control || event.modifiers.platform;
        let shift = event.modifiers.shift;
        let text_point = if ctrl || shift {
            None
        } else {
            self.logs_text_point_at(row_id, event.position, false)
        };
        if let Some(point) = text_point {
            self.logs.selection.clear();
            self.logs.message_selection.begin(point);
        } else {
            self.logs.message_selection.clear();
            self.logs.selection.begin_pointer(index, ctrl, shift);
        }
        self.logs.ctx_menu = None;
        cx.notify();
    }

    pub(crate) fn logs_row_pointer_move(
        &mut self,
        index: usize,
        row_id: u64,
        position: Point<Pixels>,
    ) -> bool {
        if self.logs.message_selection.is_dragging() {
            let Some(point) = self.logs_text_point_at(row_id, position, true) else {
                return false;
            };
            return self.logs.message_selection.update(point);
        }
        self.logs.selection.drag_to(index)
    }

    pub(crate) fn logs_mouse_up(&mut self, cx: &mut Context<Self>) {
        if let Some(row_id) = self.logs.message_selection.release() {
            self.logs.selection.select_only(row_id);
            self.logs.message_selection.clear();
        }
        self.logs.selection.end_pointer();
        cx.notify();
    }

    pub(crate) fn logs_copy_shortcut(&mut self, cx: &mut Context<Self>) {
        if self.logs.selection.selected_count() > 0 {
            self.logs_copy_selection(cx);
            return;
        }
        let Some(text) = self.logs_selected_message_text() else {
            self.status_message = "请先选择要复制的日志行或文本".to_owned();
            cx.notify();
            return;
        };
        self.logs.message_selection.clear();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.status_message = "已复制所选文本".to_owned();
        cx.notify();
    }
}

impl Showcase {
    pub(crate) fn logs_step_search_match(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.logs.rebuild_visible();
        let len = self.logs.selection.row_keys.len();
        if len == 0 {
            return;
        }
        let current = self.logs.search_match_row.and_then(|row_id| {
            self.logs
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
        let row_id = self.logs.selection.row_keys[next];
        self.logs.search_match_row = Some(row_id);
        self.logs.clear_armed_at = None;
        self.logs.ctx_menu = None;
        self.logs.message_selection.clear();
        self.logs.selection.select_only(row_id);
        self.logs.auto_follow = false;
        self.logs.follow_paused_by_scroll = false;
        self.logs.scroll.set_follow_mode(FollowMode::Normal);
        self.logs.row_bounds.borrow_mut().remove(&row_id);
        self.logs.scroll.scroll_to_reveal_item(next);
        self.logs.center_pending = Some(row_id);
        self.logs.nav_highlight = Some((row_id, Instant::now()));
        cx.notify();
    }

    pub(crate) fn logs_row_cells(&self, index: usize, row: &LogRow, fg: u32, bg: u32) -> Vec<Div> {
        let font_size = self.settings.monospace_font_size;
        let (time_w, level_w, source_w) = logs_column_widths(font_size);
        vec![
            div()
                .w(px(time_w))
                .flex_shrink_0()
                .truncate()
                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                .text_size(px(font_size))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(row.timestamp.clone()),
            div().w(px(level_w)).flex_shrink_0().child(badge_sized(
                level_label(row.level),
                fg,
                bg,
                px(font_size),
            )),
            div()
                .w(px(source_w))
                .flex_shrink_0()
                .truncate()
                .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                .text_size(px(font_size))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(row.source.clone()),
            {
                let color = if row.level == LogLevel::Error {
                    RED
                } else if row.level == LogLevel::Warn {
                    AMBER
                } else {
                    TEXT_PRIMARY
                };
                let message = div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(font_size))
                    .text_color(tool_ui::theme::c(color));
                match self.logs_text_range_for_row(index, row.id) {
                    Some(range) => message.child(
                        StyledText::new(row.message.clone())
                            .with_highlights([(
                                range,
                                HighlightStyle {
                                    background_color: Some(
                                        tool_ui::theme::accent_with_alpha(0.30).into(),
                                    ),
                                    ..Default::default()
                                },
                            )])
                            .into_any_element(),
                    ),
                    None => message.child(row.message.clone()),
                }
            },
        ]
    }
}
