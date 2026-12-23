use std::ops::Range;

use gpui::{
    AnyElement, Bounds, Div, FontWeight, HighlightStyle, Pixels, Point, StyledText, TextRun, div,
    prelude::*, px,
};
use tool_ui::theme::{ACCENT, TEXT_FAINT, TEXT_PRIMARY};

use crate::TERMINAL_HEX_COLUMN_WIDTH;
use crate::WorkbenchApp;
use crate::terminal::text::{char_is_wide, offset_for_cells};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HexHoverTarget {
    pub(crate) row_id: u64,
    pub(crate) byte_range: Range<usize>,
    pub(crate) primary_byte: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HexPreviewSpan {
    pub(crate) byte_range: Range<usize>,
    pub(crate) text_range: Range<usize>,
    pub(crate) cell_start: f32,
    pub(crate) cell_end: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HexDisplayLayout {
    pub(crate) display_hex: String,
    pub(crate) byte_count: usize,
    pub(crate) display_byte_ranges: Vec<Range<usize>>,
    pub(crate) display_cell_ranges: Vec<(f32, f32)>,
    pub(crate) separator_ranges: Vec<Range<usize>>,
    pub(crate) preview_text: String,
    pub(crate) preview_spans: Vec<HexPreviewSpan>,
}

pub(crate) fn parse_hex_bytes(raw_hex: &str) -> Vec<u8> {
    raw_hex
        .split_whitespace()
        .filter_map(|token| u8::from_str_radix(token, 16).ok())
        .collect()
}

pub(crate) fn build_hex_layout(raw_hex: &str) -> HexDisplayLayout {
    let bytes = parse_hex_bytes(raw_hex);
    let mut display_hex = String::with_capacity(bytes.len() * 3 + bytes.len() / 8 * 2);
    let mut display_byte_ranges = Vec::with_capacity(bytes.len());
    let mut display_cell_ranges = Vec::with_capacity(bytes.len());
    let mut separator_ranges = Vec::new();
    let mut cell_cursor: f32 = 0.0;

    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            if index % 8 == 0 {
                display_hex.push(' ');
                let dot_start = display_hex.len();
                display_hex.push('·');
                let dot_end = display_hex.len();
                separator_ranges.push(dot_start..dot_end);
                display_hex.push(' ');
                cell_cursor += 3.0;
            } else {
                display_hex.push(' ');
                cell_cursor += 1.0;
            }
        }
        let hex_start = display_hex.len();
        display_hex.push(hex_nibble(byte >> 4));
        display_hex.push(hex_nibble(byte & 0x0F));
        let hex_end = display_hex.len();
        display_byte_ranges.push(hex_start..hex_end);
        display_cell_ranges.push((cell_cursor, cell_cursor + 2.0));
        cell_cursor += 2.0;
    }

    let (preview_text, preview_spans) = build_preview_spans(&bytes);
    HexDisplayLayout {
        display_hex,
        byte_count: bytes.len(),
        display_byte_ranges,
        display_cell_ranges,
        separator_ranges,
        preview_text,
        preview_spans,
    }
}

fn hex_nibble(value: u8) -> char {
    match value {
        0..=9 => (b'0' + value) as char,
        10..=15 => (b'A' + (value - 10)) as char,
        _ => '0',
    }
}

fn trim_trailing_line_ending(bytes: &[u8]) -> &[u8] {
    if let Some(stripped) = bytes.strip_suffix(b"\r\n") {
        stripped
    } else if let Some(stripped) = bytes.strip_suffix(b"\n") {
        stripped
    } else if let Some(stripped) = bytes.strip_suffix(b"\r") {
        stripped
    } else {
        bytes
    }
}

fn build_preview_spans(raw_bytes: &[u8]) -> (String, Vec<HexPreviewSpan>) {
    let trimmed = trim_trailing_line_ending(raw_bytes);
    let mut text = String::with_capacity(trimmed.len());
    let mut spans: Vec<HexPreviewSpan> = Vec::new();
    let mut byte_offset = 0usize;
    let mut cell_cursor = 0.0f32;

    for chunk in trimmed.utf8_chunks() {
        let valid = chunk.valid();
        append_valid_preview_chunk(
            valid,
            &mut byte_offset,
            &mut text,
            &mut spans,
            &mut cell_cursor,
        );
        let invalid = chunk.invalid();
        if !invalid.is_empty() {
            let start_byte = byte_offset;
            byte_offset += invalid.len();
            push_preview_char(
                '\u{FFFD}',
                start_byte..byte_offset,
                &mut text,
                &mut spans,
                &mut cell_cursor,
            );
        }
    }
    (text, spans)
}

fn append_valid_preview_chunk(
    valid: &str,
    byte_offset: &mut usize,
    text: &mut String,
    spans: &mut Vec<HexPreviewSpan>,
    cell_cursor: &mut f32,
) {
    let bytes = valid.as_bytes();
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        if bytes[cursor] == b'\x1b' {
            let skipped = skip_escape_bytes(bytes, cursor);
            cursor += skipped;
            *byte_offset += skipped;
            continue;
        }
        let ch = valid[cursor..].chars().next().unwrap_or('\u{FFFD}');
        let ch_len = ch.len_utf8();
        let raw_range = *byte_offset..(*byte_offset + ch_len);
        cursor += ch_len;
        *byte_offset += ch_len;
        match ch {
            '\r' => {}
            '\u{0008}' => {
                if let Some(last) = spans.pop() {
                    text.truncate(last.text_range.start);
                    *cell_cursor = last.cell_start;
                }
            }
            '\t' => push_preview_char('\t', raw_range, text, spans, cell_cursor),
            ch if ch.is_control() && ch != '\n' => {
                push_preview_char('\u{00B7}', raw_range, text, spans, cell_cursor);
            }
            ch => push_preview_char(ch, raw_range, text, spans, cell_cursor),
        }
    }
}

fn skip_escape_bytes(bytes: &[u8], start: usize) -> usize {
    if start + 1 >= bytes.len() {
        return 1;
    }
    match bytes[start + 1] {
        b'[' => {
            let mut idx = start + 2;
            while idx < bytes.len() {
                let b = bytes[idx];
                idx += 1;
                if (0x40..=0x7E).contains(&b) {
                    break;
                }
            }
            idx - start
        }
        b']' => {
            let mut idx = start + 2;
            while idx < bytes.len() {
                if bytes[idx] == b'\x07' {
                    return (idx + 1) - start;
                }
                if bytes[idx] == b'\x1b' && idx + 1 < bytes.len() && bytes[idx + 1] == b'\\' {
                    return (idx + 2) - start;
                }
                idx += 1;
            }
            idx - start
        }
        _ => 2,
    }
}

fn push_preview_char(
    ch: char,
    byte_range: Range<usize>,
    text: &mut String,
    spans: &mut Vec<HexPreviewSpan>,
    cell_cursor: &mut f32,
) {
    let start = text.len();
    text.push(ch);
    let end = text.len();
    let width = if ch == '\t' {
        1.0
    } else if char_is_wide(ch) {
        2.0
    } else {
        1.0
    };
    spans.push(HexPreviewSpan {
        byte_range,
        text_range: start..end,
        cell_start: *cell_cursor,
        cell_end: *cell_cursor + width,
    });
    *cell_cursor += width;
}

pub(crate) fn display_offset_for_raw_hex(layout: &HexDisplayLayout, raw_offset: usize) -> usize {
    if layout.byte_count == 0 {
        return 0;
    }
    let byte_index = raw_offset / 3;
    if byte_index >= layout.byte_count {
        return layout.display_hex.len();
    }
    let intra = raw_offset % 3;
    let range = &layout.display_byte_ranges[byte_index];
    match intra {
        0 => range.start,
        1 => range.start + 1,
        _ => range.end,
    }
}

pub(crate) fn display_range_for_raw_range(
    layout: &HexDisplayLayout,
    raw_range: Range<usize>,
) -> Range<usize> {
    let start = display_offset_for_raw_hex(layout, raw_range.start);
    let end = display_offset_for_raw_hex(layout, raw_range.end);
    if start < end {
        start..end
    } else {
        start..start
    }
}

pub(crate) fn raw_hex_offset_at_cell(
    layout: &HexDisplayLayout,
    raw_hex: &str,
    target_cell: f32,
    clamp: bool,
) -> Option<usize> {
    if layout.byte_count == 0 {
        return offset_for_cells(raw_hex, target_cell, clamp);
    }
    let total_cells = layout
        .display_cell_ranges
        .last()
        .map(|(_, end)| *end)
        .unwrap_or(0.0);
    if !clamp && (total_cells <= 0.0 || target_cell < 0.0 || target_cell > total_cells) {
        return None;
    }
    let cell = target_cell.clamp(0.0, total_cells);
    for (index, (start_col, end_col)) in layout.display_cell_ranges.iter().enumerate() {
        let next_start = layout
            .display_cell_ranges
            .get(index + 1)
            .map(|(s, _)| *s)
            .unwrap_or(*end_col);
        if cell < *start_col + 0.5 {
            return Some((index * 3).min(raw_hex.len()));
        }
        if cell < *start_col + 1.5 {
            return Some((index * 3 + 1).min(raw_hex.len()));
        }
        if cell < (*end_col + next_start) * 0.5 {
            return Some((index * 3 + 2).min(raw_hex.len()));
        }
    }
    Some(raw_hex.len())
}

pub(crate) fn byte_index_at_hex_cell(layout: &HexDisplayLayout, cell: f32) -> Option<usize> {
    for (index, (start_col, end_col)) in layout.display_cell_ranges.iter().enumerate() {
        if cell >= *start_col - 0.45 && cell <= *end_col + 0.45 {
            return Some(index);
        }
    }
    None
}

pub(crate) fn hover_from_hex_cell(
    layout: &HexDisplayLayout,
    row_id: u64,
    cell: f32,
) -> Option<HexHoverTarget> {
    let byte_index = byte_index_at_hex_cell(layout, cell)?;
    let byte_range = layout
        .preview_spans
        .iter()
        .find(|span| byte_index >= span.byte_range.start && byte_index < span.byte_range.end)
        .map(|span| span.byte_range.clone())
        .unwrap_or(byte_index..byte_index + 1);
    Some(HexHoverTarget {
        row_id,
        byte_range,
        primary_byte: Some(byte_index),
    })
}

pub(crate) fn hover_from_preview_cell(
    layout: &HexDisplayLayout,
    row_id: u64,
    cell: f32,
) -> Option<HexHoverTarget> {
    let span = layout
        .preview_spans
        .iter()
        .find(|span| cell >= span.cell_start && cell < span.cell_end)?;
    Some(HexHoverTarget {
        row_id,
        byte_range: span.byte_range.clone(),
        primary_byte: None,
    })
}

pub(crate) fn hex_hover_from_point(
    row_id: u64,
    raw_hex: &str,
    position: Point<Pixels>,
    col_bounds: Option<(Bounds<Pixels>, Bounds<Pixels>)>,
    char_width: f32,
    line_height: f32,
) -> Option<HexHoverTarget> {
    let (hex_bounds, preview_bounds) = col_bounds?;
    if char_width <= 0.0 || line_height <= 0.0 {
        return None;
    }
    let layout = build_hex_layout(raw_hex);
    if point_in_bounds(position, hex_bounds) {
        let cell = cell_in_bounds(position, hex_bounds, char_width, line_height);
        return hover_from_hex_cell(&layout, row_id, cell);
    }
    if point_in_bounds(position, preview_bounds) {
        let cell = cell_in_bounds(position, preview_bounds, char_width, line_height);
        return hover_from_preview_cell(&layout, row_id, cell);
    }
    None
}

fn point_in_bounds(position: Point<Pixels>, bounds: Bounds<Pixels>) -> bool {
    let x = position.x.as_f32();
    let y = position.y.as_f32();
    let left = bounds.origin.x.as_f32();
    let top = bounds.origin.y.as_f32();
    x >= left
        && x <= left + bounds.size.width.as_f32()
        && y >= top
        && y <= top + bounds.size.height.as_f32()
}

fn cell_in_bounds(
    position: Point<Pixels>,
    bounds: Bounds<Pixels>,
    char_width: f32,
    line_height: f32,
) -> f32 {
    let columns = (bounds.size.width.as_f32() / char_width).floor().max(1.0);
    let line = ((position.y.as_f32() - bounds.origin.y.as_f32()).max(0.0) / line_height).floor();
    let col = ((position.x.as_f32() - bounds.origin.x.as_f32()).max(0.0)) / char_width;
    line * columns + col
}

pub(crate) fn hex_styled_body(
    layout: &HexDisplayLayout,
    text_range: Option<Range<usize>>,
    hovered: Option<&HexHoverTarget>,
) -> AnyElement {
    let mut layers: Vec<(Range<usize>, HighlightStyle)> = layout
        .separator_ranges
        .iter()
        .cloned()
        .map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(tool_ui::theme::c(TEXT_FAINT).into()),
                    ..Default::default()
                },
            )
        })
        .collect();
    if let Some(raw_range) = text_range {
        let range = display_range_for_raw_range(layout, raw_range);
        if !range.is_empty() {
            layers.push((
                range,
                HighlightStyle {
                    background_color: Some(tool_ui::theme::accent_with_alpha(0.30).into()),
                    ..Default::default()
                },
            ));
        }
    }
    if let Some(target) = hovered {
        let group_alpha = if target.primary_byte.is_some() {
            0.18
        } else {
            0.34
        };
        for byte_index in target.byte_range.clone() {
            if let Some(range) = layout.display_byte_ranges.get(byte_index).cloned() {
                let is_primary = target.primary_byte == Some(byte_index);
                layers.push((
                    range,
                    HighlightStyle {
                        background_color: Some(
                            tool_ui::theme::accent_with_alpha(if is_primary {
                                0.42
                            } else {
                                group_alpha
                            })
                            .into(),
                        ),
                        color: Some(tool_ui::theme::c(TEXT_PRIMARY).into()),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    let merged = merge_highlights(layout.display_hex.len(), &layers);
    if merged.is_empty() {
        div().child(layout.display_hex.clone()).into_any_element()
    } else {
        StyledText::new(layout.display_hex.clone())
            .with_highlights(merged)
            .into_any_element()
    }
}

pub(crate) fn hex_styled_preview(
    layout: &HexDisplayLayout,
    fallback_text: &str,
    hovered: Option<&HexHoverTarget>,
) -> AnyElement {
    let text = if layout.byte_count > 0 {
        layout.preview_text.clone()
    } else {
        fallback_text.to_owned()
    };
    let Some(target) = hovered else {
        return div().truncate().child(text).into_any_element();
    };
    let mut layers: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for span in &layout.preview_spans {
        if span.byte_range.start < target.byte_range.end
            && span.byte_range.end > target.byte_range.start
        {
            layers.push((
                span.text_range.clone(),
                HighlightStyle {
                    background_color: Some(tool_ui::theme::accent_with_alpha(0.36).into()),
                    color: Some(tool_ui::theme::c(ACCENT).into()),
                    ..Default::default()
                },
            ));
        }
    }
    let merged = merge_highlights(text.len(), &layers);
    if merged.is_empty() {
        div().truncate().child(text).into_any_element()
    } else {
        StyledText::new(text)
            .with_highlights(merged)
            .into_any_element()
    }
}

pub(crate) fn merge_highlights(
    text_len: usize,
    layers: &[(Range<usize>, HighlightStyle)],
) -> Vec<(Range<usize>, HighlightStyle)> {
    if text_len == 0 || layers.is_empty() {
        return Vec::new();
    }
    let mut cuts = Vec::with_capacity(layers.len() * 2);
    for (range, _) in layers {
        let start = range.start.min(text_len);
        let end = range.end.min(text_len);
        if start < end {
            cuts.push(start);
            cuts.push(end);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut result: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for pair in cuts.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end {
            continue;
        }
        let mut style = HighlightStyle::default();
        let mut active = false;
        for (range, layer) in layers {
            if range.start <= start && range.end >= end {
                active = true;
                if layer.color.is_some() {
                    style.color = layer.color;
                }
                if layer.background_color.is_some() {
                    style.background_color = layer.background_color;
                }
            }
        }
        if active && (style.color.is_some() || style.background_color.is_some()) {
            result.push((start..end, style));
        }
    }
    // Keep clippy/GPUI satisfied if TextRun type ever needed alignment check.
    let _: Option<TextRun> = None;
    result
}

impl WorkbenchApp {
    pub(crate) fn terminal_hex_body_cells(
        &self,
        row_id: u64,
        raw_hex: &str,
        fallback_preview: &str,
        text_range: Option<Range<usize>>,
        body_color: u32,
    ) -> Div {
        let layout = build_hex_layout(raw_hex);
        let hovered = self
            .terminal
            .hovered_hex
            .as_ref()
            .filter(|target| target.row_id == row_id);
        let hex_el = hex_styled_body(&layout, text_range, hovered);
        let preview_el = hex_styled_preview(&layout, fallback_preview, hovered);
        let col_bounds = self.terminal.hex_col_bounds.clone();
        let font_size = self.settings.monospace_font_size;
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_start()
            .gap(px(9.))
            .on_children_prepainted(move |bounds, _, _| {
                if bounds.len() >= 2 {
                    col_bounds
                        .borrow_mut()
                        .insert(row_id, (bounds[0], bounds[1]));
                }
            })
            .child(
                div()
                    .w(px(TERMINAL_HEX_COLUMN_WIDTH))
                    .min_w(px(0.))
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(font_size))
                    .text_color(tool_ui::theme::c(body_color))
                    .child(hex_el),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(font_size))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(preview_el),
            )
    }

    pub(crate) fn terminal_update_hex_hover(&mut self, row_id: u64, pos: Point<Pixels>) -> bool {
        let char_w = self
            .terminal
            .char_width
            .get()
            .max(self.settings.monospace_font_size * 0.6);
        let line_h = self.settings.monospace_font_size * 1.618;
        let bounds = self.terminal.hex_col_bounds.borrow().get(&row_id).copied();
        let next = self
            .terminal
            .rows
            .binary_search_by_key(&row_id, |r| r.id)
            .ok()
            .and_then(|idx| self.terminal.rows.get(idx))
            .and_then(|row| hex_hover_from_point(row_id, &row.hex, pos, bounds, char_w, line_h));
        if self.terminal.hovered_hex != next {
            self.terminal.hovered_hex = next;
            true
        } else {
            false
        }
    }

    pub(crate) fn terminal_clear_hex_hover(&mut self, row_id: u64) -> bool {
        if self
            .terminal
            .hovered_hex
            .as_ref()
            .is_some_and(|target| target.row_id == row_id)
        {
            self.terminal.hovered_hex = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{HighlightStyle, rgba};

    use super::*;

    #[test]
    fn hex_layout_groups_every_eight_bytes_without_altering_raw_hex() {
        let raw = "01 02 03 04 05 06 07 08 09 0A";
        let layout = build_hex_layout(raw);
        assert_eq!(layout.byte_count, 10);
        assert_eq!(layout.display_hex, "01 02 03 04 05 06 07 08 · 09 0A");
        assert_eq!(layout.separator_ranges.len(), 1);
        assert_eq!(&layout.display_hex[layout.separator_ranges[0].clone()], "·");
        assert_eq!(
            &layout.display_hex[layout.display_byte_ranges[8].clone()],
            "09"
        );
    }

    #[test]
    fn preview_maps_utf8_multibyte_chars_and_links_bidirectionally() {
        // "中A\r\n" => E4 B8 AD 41 0D 0A
        let raw = "E4 B8 AD 41 0D 0A";
        let layout = build_hex_layout(raw);
        assert_eq!(layout.preview_text, "中A");
        assert_eq!(layout.preview_spans.len(), 2);
        assert_eq!(layout.preview_spans[0].byte_range, 0..3);
        assert_eq!(layout.preview_spans[1].byte_range, 3..4);

        // Hover middle byte of '中' (byte 1) -> covers UTF-8 range 0..3
        let from_hex = hover_from_hex_cell(&layout, 7, 3.5).expect("hex hover");
        assert_eq!(from_hex.row_id, 7);
        assert_eq!(from_hex.primary_byte, Some(1));
        assert_eq!(from_hex.byte_range, 0..3);

        // Hover 'A' at cell 2.2 in preview -> links to byte 3..4
        let from_preview = hover_from_preview_cell(&layout, 7, 2.2).expect("preview hover");
        assert_eq!(from_preview.byte_range, 3..4);
        assert_eq!(from_preview.primary_byte, None);
    }

    #[test]
    fn raw_hex_selection_mapping_round_trips_across_group_divider() {
        let raw = "01 02 03 04 05 06 07 08 09 0A";
        let layout = build_hex_layout(raw);
        // Click start of byte 8 ('09') at display cell 26.2 -> maps to raw byte index 8 * 3 = 24
        let offset = raw_hex_offset_at_cell(&layout, raw, 26.2, false).expect("offset");
        assert_eq!(offset, 24);
        let mapped = display_range_for_raw_range(&layout, 24..29);
        assert_eq!(&layout.display_hex[mapped], "09 0A");
    }

    #[test]
    fn merge_highlights_produces_sorted_non_overlapping_char_boundaries() {
        let text = "01 02 · 03 04";
        let dot_start = text.find('·').unwrap();
        let dot_end = dot_start + '·'.len_utf8();
        let base = HighlightStyle {
            color: Some(rgba(0x8888_88FF).into()),
            ..Default::default()
        };
        let sel = HighlightStyle {
            background_color: Some(rgba(0x0A84_FF40).into()),
            ..Default::default()
        };
        let hover = HighlightStyle {
            background_color: Some(rgba(0x0A84_FF80).into()),
            color: Some(rgba(0xFFFF_FFFF).into()),
            ..Default::default()
        };
        let merged = merge_highlights(
            text.len(),
            &[
                (dot_start..dot_end, base),
                (3..dot_end + 3, sel),
                (dot_end + 1..dot_end + 3, hover),
            ],
        );
        for pair in merged.windows(2) {
            assert!(pair[0].0.end <= pair[1].0.start);
        }
        for (range, _) in &merged {
            assert!(text.is_char_boundary(range.start));
            assert!(text.is_char_boundary(range.end));
        }
    }
}
