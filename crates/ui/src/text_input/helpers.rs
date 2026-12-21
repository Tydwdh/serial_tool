//! TextInput 的纯文本/滚动辅助函数（便于独立测试与保持主文件预算）。

use super::{Escape, TextInput};
use gpui::{Context, Pixels, Window};
use std::ops::Range;

impl TextInput {
    pub fn escape_count(&self) -> u64 {
        self.escape_count
    }

    pub(super) fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        self.escape_count = self.escape_count.wrapping_add(1);
        cx.propagate();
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum WordClass {
    Whitespace,
    Word,
    Punctuation,
}

fn word_class(ch: char) -> WordClass {
    if ch.is_whitespace() {
        WordClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' || ch == '-' {
        WordClass::Word
    } else {
        WordClass::Punctuation
    }
}

fn clamp_char_boundary(text: &str, mut offset: usize) -> usize {
    offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset = offset.saturating_sub(1);
    }
    offset
}

pub(super) fn word_range_at(text: &str, offset: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let offset = clamp_char_boundary(text, offset);
    let probe = if offset == text.len() {
        text.char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    } else {
        offset
    };
    let Some(ch) = text[probe..].chars().next() else {
        return 0..0;
    };
    let class = word_class(ch);
    let mut start = probe;
    for (index, previous) in text[..probe].char_indices().rev() {
        if word_class(previous) == class {
            start = index;
        } else {
            break;
        }
    }
    let mut end = probe + ch.len_utf8();
    for next in text[end..].chars() {
        if word_class(next) == class {
            end += next.len_utf8();
        } else {
            break;
        }
    }
    start..end
}

pub(super) fn line_range_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clamp_char_boundary(text, offset);
    let start = text[..offset].rfind('\n').map_or(0, |index| index + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |index| {
        let end = offset + index;
        if end < text.len() { end + 1 } else { end }
    });
    start..end
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn word_ranges_follow_token_classes() {
        assert_eq!(word_range_at("hello world", 0), 0..5);
        assert_eq!(word_range_at("hello world", 7), 6..11);
        assert_eq!(word_range_at("gcode-sender", 3), 0..12);
        assert_eq!(word_range_at("alpha,beta", 5), 5..6);
        let chinese = "温度正常 65";
        let first = word_range_at(chinese, 0);
        assert_eq!(&chinese[first], "温度正常");
        let digits = word_range_at(chinese, chinese.len());
        assert_eq!(&chinese[digits], "65");
    }

    #[test]
    fn line_ranges_include_trailing_newline() {
        assert_eq!(line_range_at("first\nsecond\n", 2), 0..6);
        assert_eq!(line_range_at("first\nsecond\n", 7), 6..13);
        assert_eq!(line_range_at("a\nb", 3), 2..3);
        assert_eq!(line_range_at("", 0), 0..0);
    }

    #[test]
    fn word_range_clamps_invalid_utf8_boundary() {
        let text = "温度";
        let range = word_range_at(text, 1);
        assert_eq!(&text[range], "温度");
    }
}
