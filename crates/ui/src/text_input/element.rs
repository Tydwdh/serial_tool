//! Custom GPUI element painting multiline text, selection, cursor and IME.

use std::ops::Range;

use super::{
    TextInput, line_index_for_offset, line_ranges, scroll_line_for_cursor, visible_rows_for_height,
};
use gpui::{
    App, Bounds, DispatchPhase, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, LayoutId, MouseButton, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels,
    ShapedLine, SharedString, Style, TextRun, TextStyle, UnderlineStyle, Window, fill, point, px,
    relative, size,
};

pub(super) struct TextElement {
    pub(super) input: Entity<TextInput>,
}

pub(super) struct PrepaintState {
    lines: Vec<ShapedLine>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    scroll_line: usize,
    visible_rows: usize,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let visible_rows = if input.multiline {
            visible_rows_for_height(bounds.size.height, input.line_height)
        } else {
            1
        };
        let lines = shape_lines(input, window);
        let max_scroll = lines.len().saturating_sub(visible_rows);
        let scroll_line = input
            .manual_scroll
            .filter(|(cursor, _)| *cursor == input.cursor_offset())
            .map(|(_, line)| line.min(max_scroll))
            .unwrap_or_else(|| scroll_line_for(input, &lines, visible_rows));
        let (selections, cursor) = paint_geometry(input, &lines, bounds, scroll_line);
        PrepaintState {
            lines,
            selections,
            cursor,
            scroll_line,
            visible_rows,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus_handle, line_height, scrollbar_color) = {
            let input = self.input.read(cx);
            (
                input.focus_handle.clone(),
                input.line_height,
                input.scrollbar_color,
            )
        };
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        window.on_mouse_event({
            let input = self.input.clone();
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || !input.read(cx).is_selecting {
                    return;
                }
                input.update(cx, |input, cx| {
                    input.on_window_mouse_move(event, window, cx);
                });
            }
        });
        window.on_mouse_event({
            let input = self.input.clone();
            move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || event.button != MouseButton::Left
                    || !input.read(cx).is_selecting
                {
                    return;
                }
                input.update(cx, |input, cx| {
                    input.finish_selection(event.position, window, cx);
                });
            }
        });
        paint_lines(prepaint, bounds, line_height, window, cx);
        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
        paint_scrollbar(prepaint, bounds, scrollbar_color, window);
        let lines = prepaint.lines.clone();
        let scroll_line = prepaint.scroll_line;
        let visible_rows = prepaint.visible_rows;
        self.input.update(cx, |input, _cx| {
            input.last_lines = lines;
            input.last_bounds = Some(bounds);
            input.last_scroll_line = scroll_line;
            input.last_visible_rows = visible_rows;
        });
    }
}

fn shape_lines(input: &TextInput, window: &Window) -> Vec<ShapedLine> {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    if input.content.is_empty() {
        let display = input.placeholder.clone();
        return vec![shape_one(
            &display,
            &(0..display.len()),
            input,
            &style,
            font_size,
            window,
            None,
        )];
    }
    let content: SharedString = if input.masked {
        mask_bytes(&input.content).into()
    } else {
        input.content.clone()
    };
    let ranges = line_ranges(&content);
    ranges
        .iter()
        .map(|range| {
            let raw: SharedString = content[range.clone()].to_owned().into();
            let display = if raw.is_empty() {
                SharedString::from(" ")
            } else {
                raw
            };
            let marked = input.marked_range.as_ref();
            shape_one(&display, range, input, &style, font_size, window, marked)
        })
        .collect()
}

pub(super) fn mask_bytes(content: &str) -> String {
    let mut masked = String::with_capacity(content.len());
    for ch in content.chars() {
        for _ in 0..ch.len_utf8() {
            masked.push('•');
        }
    }
    masked
}

fn shape_one(
    display: &SharedString,
    global_range: &Range<usize>,
    input: &TextInput,
    style: &TextStyle,
    font_size: Pixels,
    window: &Window,
    marked: Option<&Range<usize>>,
) -> ShapedLine {
    let run = TextRun {
        len: display.len(),
        font: style.font(),
        color: if input.content.is_empty() {
            input.placeholder_color
        } else {
            input.text_color
        },
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = build_line_runs(display, run, marked, global_range);
    window
        .text_system()
        .shape_line(display.clone(), font_size, &runs, None)
}

fn build_line_runs(
    display: &SharedString,
    run: TextRun,
    marked: Option<&Range<usize>>,
    line: &Range<usize>,
) -> Vec<TextRun> {
    let Some(marked) = marked else {
        return vec![run];
    };
    if marked.end <= line.start || marked.start >= line.end {
        return vec![run];
    }
    let start = marked.start.saturating_sub(line.start).min(display.len());
    let end = marked.end.saturating_sub(line.start).min(display.len());
    let underline = UnderlineStyle {
        color: Some(run.color),
        thickness: px(1.0),
        wavy: false,
    };
    vec![
        TextRun {
            len: start,
            ..run.clone()
        },
        TextRun {
            len: end.saturating_sub(start),
            underline: Some(underline),
            ..run.clone()
        },
        TextRun {
            len: display.len().saturating_sub(end),
            ..run
        },
    ]
    .into_iter()
    .filter(|run| run.len > 0)
    .collect()
}

fn scroll_line_for(input: &TextInput, lines: &[ShapedLine], visible_rows: usize) -> usize {
    if !input.multiline || visible_rows == 0 || lines.len() <= visible_rows {
        return 0;
    }
    let ranges = line_ranges(&input.content);
    let cursor_line = line_index_for_offset(&ranges, input.cursor_offset());
    scroll_line_for_cursor(cursor_line, lines.len(), visible_rows)
}

fn paint_geometry(
    input: &TextInput,
    lines: &[ShapedLine],
    bounds: Bounds<Pixels>,
    scroll_line: usize,
) -> (Vec<PaintQuad>, Option<PaintQuad>) {
    let selections = if input.selected_range.is_empty() {
        Vec::new()
    } else {
        selection_quads(input, lines, bounds, scroll_line)
    };
    let cursor = if input.selected_range.is_empty() {
        cursor_quad(input, lines, bounds, scroll_line)
    } else {
        None
    };
    (selections, cursor)
}

fn selection_quads(
    input: &TextInput,
    lines: &[ShapedLine],
    bounds: Bounds<Pixels>,
    scroll_line: usize,
) -> Vec<PaintQuad> {
    let ranges = line_ranges(&input.content);
    let selected = &input.selected_range;
    let mut quads = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(range) = ranges.get(index) else {
            break;
        };
        if selected.end < range.start || selected.start > range.end {
            continue;
        }
        if index < scroll_line {
            continue;
        }
        let start = selected.start.max(range.start).saturating_sub(range.start);
        let end = selected.end.min(range.end).saturating_sub(range.start);
        let x1 = line.x_for_index(start.min(range.len()));
        let mut x2 = line.x_for_index(end.min(range.len()));
        if range.end < input.content.len() && selected.end > range.end {
            x2 += px(4.);
        }
        let width = (x2 - x1).max(px(2.));
        let row = index - scroll_line;
        let y = bounds.top() + input.line_height * row as f32;
        quads.push(fill(
            Bounds::new(point(bounds.left() + x1, y), size(width, input.line_height)),
            input.selection_color,
        ));
    }
    quads
}

fn cursor_quad(
    input: &TextInput,
    lines: &[ShapedLine],
    bounds: Bounds<Pixels>,
    scroll_line: usize,
) -> Option<PaintQuad> {
    let ranges = line_ranges(&input.content);
    let offset = input.cursor_offset();
    let index = line_index_for_offset(&ranges, offset);
    let range = ranges.get(index)?;
    let line = lines.get(index)?;
    let local = offset.saturating_sub(range.start).min(range.len());
    let x = line.x_for_index(local);
    let row = index.saturating_sub(scroll_line);
    let y = bounds.top() + input.line_height * row as f32;
    Some(fill(
        Bounds::new(point(bounds.left() + x, y), size(px(2.), input.line_height)),
        input.cursor_color,
    ))
}

fn paint_scrollbar(
    prepaint: &PrepaintState,
    bounds: Bounds<Pixels>,
    color: gpui::Hsla,
    window: &mut Window,
) {
    let total = prepaint.lines.len();
    let visible = prepaint.visible_rows.max(1);
    if total <= visible || bounds.size.height <= px(4.) {
        return;
    }
    let track_top = bounds.top() + px(2.);
    let track_height = bounds.size.height - px(4.);
    let thumb_height = (track_height * (visible as f32 / total as f32))
        .max(px(18.))
        .min(track_height);
    let max_scroll = total.saturating_sub(visible) as f32;
    let scroll_fraction = if max_scroll > 0.0 {
        prepaint.scroll_line as f32 / max_scroll
    } else {
        0.0
    };
    let thumb_top = track_top + (track_height - thumb_height) * scroll_fraction;
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.right() - px(5.), thumb_top),
            size(px(3.), thumb_height),
        ),
        color,
    ));
}

fn paint_lines(
    prepaint: &PrepaintState,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    for quad in &prepaint.selections {
        window.paint_quad(quad.clone());
    }
    let visible = bounds.size.height / line_height;
    let max_rows = visible.max(1.0).ceil() as usize + 1;
    for (row, index) in (prepaint.scroll_line..prepaint.lines.len()).enumerate() {
        if row >= max_rows {
            break;
        }
        let line = &prepaint.lines[index];
        let origin = point(bounds.left(), bounds.top() + line_height * row as f32);
        let _ = line.paint(origin, line_height, gpui::TextAlign::Left, None, window, cx);
    }
}
