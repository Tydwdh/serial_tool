//! TextInput 的纯文本/滚动辅助函数（便于独立测试与保持主文件预算）。

use super::{Escape, TextInput};
use gpui::{Context, Pixels, Window};
use std::ops::Range;

impl TextInput {
    pub fn escape_count(&self) -> u64 {
        self.escape_count
    }

    pub(super) fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        self.escape_count = self.escape_count.wrapping_add(1);
        cx.notify();
    }
}

pub(super) fn normalize_paste(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.replace("\r\n", " ").replace(['\n', '\r'], " ")
    }
}

pub(super) fn visible_rows_for_height(height: Pixels, line_height: Pixels) -> usize {
    let line_height = line_height.as_f32();
    if !line_height.is_finite() || line_height <= 0.0 {
        return 1;
    }
    let ratio = height.as_f32() / line_height;
    if !ratio.is_finite() || ratio <= 0.0 {
        return 1;
    }
    ((ratio + 0.001).floor() as usize).max(1)
}

pub(super) fn scroll_line_for_cursor(
    cursor_line: usize,
    line_count: usize,
    visible_rows: usize,
) -> usize {
    if visible_rows == 0 || line_count <= visible_rows {
        return 0;
    }
    let max_scroll = line_count - visible_rows;
    cursor_line.saturating_sub(visible_rows - 1).min(max_scroll)
}

pub(super) fn line_ranges(content: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (index, byte) in content.bytes().enumerate() {
        if byte == b'\n' {
            ranges.push(start..index);
            start = index + 1;
        }
    }
    ranges.push(start..content.len());
    ranges
}

pub(super) fn cursor_at_first_line(content: &str, offset: usize, multiline: bool) -> bool {
    if !multiline {
        return true;
    }
    let ranges = line_ranges(content);
    line_index_for_offset(&ranges, offset) == 0
}

pub(super) fn cursor_at_last_line(content: &str, offset: usize, multiline: bool) -> bool {
    if !multiline {
        return true;
    }
    let ranges = line_ranges(content);
    line_index_for_offset(&ranges, offset) + 1 >= ranges.len()
}

pub(super) fn line_index_for_offset(ranges: &[Range<usize>], offset: usize) -> usize {
    for (index, range) in ranges.iter().enumerate() {
        if offset <= range.end {
            return index;
        }
    }
    ranges.len().saturating_sub(1)
}
