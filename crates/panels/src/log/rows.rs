//! 日志消息流的行视图：虚拟列表布局、行绘制与滚动几何。
//!
//! 只负责一帧内的排版与绘制；交互解析与右键菜单在同级的 `actions.rs`。

use super::*;

/// 渲染日志消息流的行视图，返回滚动几何与双击跳转目标。
pub(super) fn render_log_rows(
    ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    inputs: &LogRowsInputs,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
    virtual_rows: &mut VirtualRowIndex,
) -> LogRenderOutcome {
    let font_id = egui::FontId::new(inputs.font_size, egui::FontFamily::Monospace);
    let base_row_height = ui.fonts_mut(|f| f.row_height(&font_id));
    selection.sync_rows_with_generation(
        rows.iter().map(|entry| entry.id),
        inputs.visible_rows_generation,
    );

    if rows.is_empty() {
        return render_empty_log_rows(ui, inputs.has_any_entries);
    }

    let mut pending_navigate: Option<u64> = None;
    let scroll_output = ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .auto_shrink([false, false])
        .stick_to_bottom(inputs.stick_to_bottom)
        .id_salt(LOG_SCROLL_ID)
        .show(ui, |ui| {
            pending_navigate = render_scroll_contents(
                ui,
                rows,
                inputs,
                selection,
                text_selection_rows,
                virtual_rows,
                (&font_id, base_row_height),
            );
        });

    LogRenderOutcome {
        inner_rect: scroll_output.inner_rect,
        content_height: scroll_output.content_size.y,
        offset_y: scroll_output.state.offset.y,
        pending_navigate_to_id: pending_navigate,
    }
}

/// ScrollArea 的内容：先排版整帧的行区域，再逐行绘制并解析交互。
fn render_scroll_contents(
    ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    inputs: &LogRowsInputs,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
    virtual_rows: &mut VirtualRowIndex,
    font: (&egui::FontId, f32),
) -> Option<u64> {
    let (font_id, base_row_height) = font;
    let frame = layout_log_row_frame(ui, rows, virtual_rows, font_id, base_row_height, inputs);
    // 逐行绘制标签 + 可选择的文本
    let mut interaction = begin_log_rows_interaction(
        ui,
        rows,
        &frame,
        virtual_rows,
        selection,
        text_selection_rows,
    );

    let (render_range, text_selection_layout_range) =
        log_rows_render_range(rows, &frame, virtual_rows, text_selection_rows);
    let mut row_heights_changed = false;
    for row_idx in render_range.start..render_range.end.min(rows.len()) {
        let Some(entry) = rows.get(row_idx) else {
            continue;
        };
        let rendered = layout_log_row(
            ui,
            entry,
            row_idx,
            &frame,
            virtual_rows,
            &text_selection_layout_range,
        );
        row_heights_changed |= rendered.heights_changed;
        paint_log_row(
            ui,
            entry,
            &frame,
            &mut interaction,
            &rendered,
            selection,
            text_selection_rows,
        );
    }

    apply_log_row_heights_and_scroll(
        ui,
        virtual_rows,
        &frame,
        row_heights_changed,
        &interaction,
        selection,
        inputs.wheel_scroll_delta_y,
    );
    resolve_log_row_interactions(
        ui,
        &mut interaction,
        &frame,
        rows,
        selection,
        inputs,
        virtual_rows,
    )
}

/// 一帧内所有日志行共用的排版输入与各列矩形。
pub(super) struct LogRowFrame {
    pub(super) font_id: egui::FontId,
    /// 面板字号（即 `font_id.size`）：列宽与 layout 哈希都由它推导。
    pub(super) font_size: f32,
    pub(super) base_row_height: f32,
    pub(super) text_color: egui::Color32,
    pub(super) galley_width: f32,
    pub(super) text_padding: f32,
    pub(super) message_width: f32,
    pub(super) total_height: f32,
    pub(super) full_rect: egui::Rect,
    pub(super) label_rect: egui::Rect,
    pub(super) message_rect: egui::Rect,
    pub(super) viewport_rect: egui::Rect,
    pub(super) blank_rect: Option<egui::Rect>,
    pub(super) blank_response: Option<egui::Response>,
    /// 跳转目标行高亮：(目标行 id, 起始时间秒)，每行都要比对。
    pub(super) navigate_highlight: Option<(u64, f64)>,
}

/// 列宽的基准字号：面板字号除以它得到缩放系数，两处列宽计算共用（不要再写字面的 13.0，
/// 否则改一处漏一处会让标签列宽度与行内列宽对不上）。
const LOG_FONT_BASE: f32 = 13.0;

fn log_col_scale(font_size: f32) -> f32 {
    font_size / LOG_FONT_BASE
}

/// 标签列总宽度：左内边距 + 时间/级别/来源三列（各带一个列间距）+ 标签到消息列的间距。
/// 逐项按同一 `scale` 累加，浮点求值顺序决定最终宽度，不能重排。
fn log_desired_label_width(font_size: f32) -> f32 {
    let scale = log_col_scale(font_size);
    ROW_LEFT_PADDING * scale
        + TIME_COL_WIDTH * scale
        + COL_GAP * scale
        + LEVEL_COL_WIDTH * scale
        + COL_GAP * scale
        + SOURCE_COL_WIDTH * scale
        + LABEL_TO_MSG_GAP * scale
}

/// 度量本帧的行区域：列宽、虚拟列表总高、各列矩形，以及下方空白区的 response。
fn layout_log_row_frame(
    ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    virtual_rows: &mut VirtualRowIndex,
    font_id: &egui::FontId,
    base_row_height: f32,
    inputs: &LogRowsInputs,
) -> LogRowFrame {
    let (visible_rows_generation, navigate_highlight) =
        (inputs.visible_rows_generation, inputs.navigate_highlight);
    let font_size = font_id.size;
    let full_width = ui.available_width().max(0.0);
    let text_color = ui.style().visuals.text_color();
    let glyph_width = ui.fonts_mut(|fonts| fonts.glyph_width(font_id, '0'));

    let widths = log_table_widths(full_width, log_desired_label_width(font_size));
    let label_width = widths.label;
    let message_width = widths.message;
    let text_padding = 4.0;
    let galley_width = (message_width - text_padding).max(0.0).floor();

    let total_height = sync_log_virtual_rows(
        rows,
        virtual_rows,
        log_layout_key(galley_width, font_size, visible_rows_generation),
        base_row_height,
        galley_width,
        glyph_width,
    );

    // 分配总区域
    let (full_rect, _alloc_response) =
        ui.allocate_exact_size(egui::vec2(full_width, total_height), Sense::hover());

    // 标签区域
    let label_rect =
        egui::Rect::from_min_size(full_rect.left_top(), egui::vec2(label_width, total_height));

    // 消息区域
    let message_rect = egui::Rect::from_min_size(
        egui::pos2(full_rect.left() + label_width, full_rect.top()),
        egui::vec2(message_width, total_height),
    );
    let viewport_rect = ui.clip_rect();
    let blank_rect = (full_rect.bottom() < viewport_rect.bottom()).then(|| {
        egui::Rect::from_min_max(
            egui::pos2(full_rect.left(), full_rect.bottom()),
            egui::pos2(full_rect.right(), viewport_rect.bottom()),
        )
    });
    let blank_response = blank_rect.map(|rect| {
        ui.interact(
            rect,
            ui.make_persistent_id(("log-blank", LOG_SCROLL_ID)),
            Sense::click(),
        )
    });

    LogRowFrame {
        font_id: font_id.clone(),
        font_size,
        base_row_height,
        text_color,
        galley_width,
        text_padding,
        message_width,
        total_height,
        full_rect,
        label_rect,
        message_rect,
        viewport_rect,
        blank_rect,
        blank_response,
        navigate_highlight,
    }
}

/// 本帧的交互状态：标签列与空白区合并出的 response、字符拖选期间累加的 response、
/// 主键是否按下、是否已有字符选区、框选产生的滚动量，以及逐行的几何记录。
pub(super) struct LogRowsInteraction {
    pub(super) hl: RowHighlight,
    pub(super) ctx_response: egui::Response,
    pub(super) text_drag_response: Option<egui::Response>,
    pub(super) primary_down: bool,
    pub(super) has_text_selection: bool,
    pub(super) scroll_delta: f32,
}

/// 收集本帧的鼠标交互：悬停行、按下清选、字符级拖选端点、标签列的整行框选。
fn begin_log_rows_interaction(
    ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    frame: &LogRowFrame,
    virtual_rows: &VirtualRowIndex,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) -> LogRowsInteraction {
    let label_rect = frame.label_rect;
    let hl = RowHighlight::new(ui, LOG_SCROLL_ID);
    let mut ctx_response = ui.interact(
        label_rect,
        ui.make_persistent_id(("log-metadata", LOG_SCROLL_ID)),
        Sense::click_and_drag(),
    );
    if let Some(response) = frame.blank_response.clone() {
        ctx_response |= response;
    }
    let hovered_idx = ui
        .input(|input| input.pointer.hover_pos())
        .filter(|position| label_rect.contains(*position))
        .and_then(|position| virtual_rows.index_at_offset(position.y - label_rect.top()));
    let message_pressed = log_primary_pressed_in_rect(ui, Some(frame.message_rect));
    let blank_pressed = log_primary_pressed_in_rect(ui, frame.blank_rect);
    if message_pressed || blank_pressed {
        selection.clear();
    }
    let primary_down = ui.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
    let has_text_selection = refresh_log_text_selection(
        ui,
        rows,
        hovered_idx,
        message_pressed,
        primary_down,
        text_selection_rows,
    );
    let scroll_delta = handle_log_row_selection_input(
        ui,
        label_rect,
        hovered_idx,
        blank_pressed,
        selection,
        text_selection_rows,
    );

    LogRowsInteraction {
        hl,
        ctx_response,
        text_drag_response: None,
        primary_down,
        has_text_selection,
        scroll_delta,
    }
}

/// 本帧需要布局的行范围，以及字符选区端点所在行范围（后者要在布局期间保活）。
fn log_rows_render_range(
    rows: &VecDeque<LogEntry>,
    frame: &LogRowFrame,
    virtual_rows: &VirtualRowIndex,
    text_selection_rows: &mut TextSelectionRows,
) -> (
    std::ops::Range<usize>,
    Option<std::ops::RangeInclusive<usize>>,
) {
    let (viewport_rect, label_rect) = (frame.viewport_rect, frame.label_rect);
    let scroll_offset = (viewport_rect.top() - label_rect.top()).max(0.0);
    let visible_range = virtual_rows.visible_range(
        scroll_offset,
        viewport_rect.height(),
        frame.base_row_height * 2.0,
    );
    let text_selection_layout_range =
        text_selection_rows.layout_range(rows.iter().map(|entry| entry.id));
    let render_start = text_selection_layout_range
        .as_ref()
        .map_or(visible_range.start, |range| {
            visible_range.start.min(*range.start())
        });
    let render_end = text_selection_layout_range
        .as_ref()
        .map_or(visible_range.end, |range| {
            visible_range.end.max(range.end() + 1)
        });

    (render_start..render_end, text_selection_layout_range)
}

/// 单行的排版产物：行索引、纵向几何、消息列矩形与视口内排版的 galley。
struct LogRenderedRow {
    row_idx: usize,
    current_y: f32,
    entry_height: f32,
    label_y: f32,
    msg_row_rect: egui::Rect,
    /// `None` 表示该行落在视口外且不是选区端点行：只保留估算占位高度，本帧不绘制。
    message_galley: Option<std::sync::Arc<egui::Galley>>,
    /// 实测行高与估算值不同，需要请求下一帧重排。
    heights_changed: bool,
}

/// 排版一行：视口内实测 galley 并写回行高，视口外沿用虚拟索引里的估算高度。
fn layout_log_row(
    ui: &mut egui::Ui,
    entry: &LogEntry,
    row_idx: usize,
    frame: &LogRowFrame,
    virtual_rows: &mut VirtualRowIndex,
    text_selection_layout_range: &Option<std::ops::RangeInclusive<usize>>,
) -> LogRenderedRow {
    let current_y = frame.label_rect.top() + virtual_rows.row_top(row_idx);
    let estimated_height = virtual_rows.height(row_idx).max(frame.base_row_height);
    let in_text_selection = text_selection_layout_range
        .as_ref()
        .is_some_and(|range| range.contains(&row_idx));
    let viewport_rect = frame.viewport_rect;
    let in_viewport = in_text_selection
        || (current_y + estimated_height >= viewport_rect.top() - estimated_height
            && current_y <= viewport_rect.bottom() + estimated_height);
    // 标签对齐第一行中心（和终端面板一致）
    let label_y = current_y + frame.base_row_height * 0.5;

    let (message_galley, entry_height, heights_changed) = if in_viewport {
        let (galley, height) = layout_log_message_galley(
            ui,
            entry,
            &frame.font_id,
            frame.text_color,
            frame.galley_width,
            frame.base_row_height,
        );
        let changed = virtual_rows.set_height(row_idx, height);
        (Some(galley), height, changed)
    } else {
        (None, estimated_height, false)
    };
    let msg_row_rect = egui::Rect::from_min_size(
        egui::pos2(frame.message_rect.left(), current_y),
        egui::vec2(frame.message_width, entry_height),
    );

    LogRenderedRow {
        row_idx,
        current_y,
        entry_height,
        label_y,
        msg_row_rect,
        message_galley,
        heights_changed,
    }
}

/// 绘制一行：悬停/框选/跳转高亮、标签列与可选择的消息文本。
fn paint_log_row(
    ui: &mut egui::Ui,
    entry: &LogEntry,
    frame: &LogRowFrame,
    interaction: &mut LogRowsInteraction,
    rendered: &LogRenderedRow,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) {
    let Some(message_galley) = &rendered.message_galley else {
        return;
    };
    let (current_y, entry_height) = (rendered.current_y, rendered.entry_height);
    interaction
        .hl
        .record_row_at(rendered.row_idx, current_y, entry_height);

    // 高亮悬停行（框选模式下跳过）
    if !selection.has_selection() {
        interaction
            .hl
            .paint_background(ui, frame.full_rect, current_y, entry_height);
    }

    // 框选高亮
    if selection.is_selected(rendered.row_idx) {
        selection.paint(ui, frame.full_rect, current_y, entry_height);
    }

    // 跳转目标行高亮（叠在 selection/hover 之上，按剩余时间淡出）
    paint_log_navigate_highlight(
        ui,
        frame.full_rect,
        entry,
        frame.navigate_highlight,
        current_y,
        entry_height,
    );

    paint_log_row_labels(ui, entry, frame, rendered);

    // --- 可选择的消息文本 ---
    if frame.message_width > 0.0 {
        let (response, galley_pos, row_text_rect) = interact_log_message_row(
            ui,
            entry,
            message_galley,
            rendered.msg_row_rect,
            frame.text_padding,
            interaction.has_text_selection,
            interaction.primary_down,
        );
        handle_log_message_row_click(
            ui,
            &response,
            row_text_rect,
            rendered.msg_row_rect,
            rendered.row_idx,
            selection,
            text_selection_rows,
        );
        interaction.text_drag_response = Some(match interaction.text_drag_response.take() {
            Some(accumulated) => accumulated | response.clone(),
            None => response.clone(),
        });
        interaction.ctx_response |= response.clone();
        paint_log_message_text(
            ui,
            &response,
            galley_pos,
            message_galley,
            frame.text_color,
            selection.is_dragging(),
        );
    }
}

/// --- 标签列 ---：时间戳 / 级别 / 来源（来源按列宽与标签列右边界裁剪）。
fn paint_log_row_labels(
    ui: &egui::Ui,
    entry: &LogEntry,
    frame: &LogRowFrame,
    rendered: &LogRenderedRow,
) {
    let scale = log_col_scale(frame.font_size);
    let time_col_width = TIME_COL_WIDTH * scale;
    let level_col_width = LEVEL_COL_WIDTH * scale;
    let source_col_width = SOURCE_COL_WIDTH * scale;
    let col_gap = COL_GAP * scale;
    let row_left_padding = ROW_LEFT_PADDING * scale;

    let label_rect = frame.label_rect;
    let label_painter = ui.painter_at(label_rect);
    let font_id = &frame.font_id;
    let (current_y, entry_height, label_y) =
        (rendered.current_y, rendered.entry_height, rendered.label_y);

    let mut x = label_rect.left() + row_left_padding;

    // 时间戳
    label_painter.text(
        egui::pos2(x, label_y),
        egui::Align2::LEFT_CENTER,
        &entry.timestamp_label,
        font_id.clone(),
        theme::text_secondary(),
    );
    x += time_col_width + col_gap;

    // 级别
    label_painter.text(
        egui::pos2(x, label_y),
        egui::Align2::LEFT_CENTER,
        entry.level.as_str(),
        font_id.clone(),
        crate::level_color(entry.level),
    );
    x += level_col_width + col_gap;

    // 来源（裁剪）
    if x < label_rect.right() {
        let source_clip = egui::Rect::from_min_max(
            egui::pos2(x, current_y),
            egui::pos2(
                (x + source_col_width).min(label_rect.right()),
                current_y + entry_height,
            ),
        );
        let source_painter = label_painter.with_clip_rect(source_clip);
        let source_text = crate::compact_middle(&entry.source, SOURCE_TEXT_MAX_CHARS);
        source_painter.text(
            egui::pos2(x, label_y),
            egui::Align2::LEFT_CENTER,
            source_text,
            font_id.clone(),
            theme::cyan(),
        );
    }
}

/// 循环结束后：补齐实测行高，并应用拖选边缘滚动与滚轮滚动。
fn apply_log_row_heights_and_scroll(
    ui: &mut egui::Ui,
    virtual_rows: &mut VirtualRowIndex,
    frame: &LogRowFrame,
    row_heights_changed: bool,
    interaction: &LogRowsInteraction,
    selection: &RowSelection,
    wheel_scroll_delta_y: f32,
) {
    finish_log_row_heights(ui, virtual_rows, frame.total_height, row_heights_changed);

    apply_log_selection_scroll(
        ui,
        &interaction.text_drag_response,
        selection,
        frame.message_rect,
        frame.viewport_rect,
        wheel_scroll_delta_y,
        interaction.scroll_delta,
    );
}

/// 循环结束后统一解析本帧的行交互：冻结高亮行、右键单选、双击跳转、复制快捷键、
/// 右键菜单与滚到底。返回双击跳转的目标条目 id。
fn resolve_log_row_interactions(
    ui: &mut egui::Ui,
    interaction: &mut LogRowsInteraction,
    frame: &LogRowFrame,
    rows: &VecDeque<LogEntry>,
    selection: &mut RowSelection,
    inputs: &LogRowsInputs,
    virtual_rows: &VirtualRowIndex,
) -> Option<u64> {
    let (scroll_to_row, force_scroll_to_bottom) =
        (inputs.scroll_to_row, inputs.force_scroll_to_bottom);
    let (navigate_target, hovered_row) = resolve_log_row_clicks(
        ui,
        interaction,
        rows,
        selection,
        frame,
        scroll_to_row,
        virtual_rows,
    );

    // 框选范围文本（移入 context_menu 闭包内按需构造，避免菜单未打开时每帧构造）
    let selected_indices = log_selected_row_indices(selection);

    handle_log_copy_shortcuts(ui, rows, selection, &selected_indices);

    interaction.ctx_response.context_menu(move |ctx_ui| {
        show_log_context_menu(ctx_ui, rows, &selected_indices, &hovered_row);
    });

    design::scroll_to_bottom_if_requested(ui, force_scroll_to_bottom);

    navigate_target
}

/// 框选中的行索引；无框选时为空，避免每帧为菜单构造选区文本。
fn log_selected_row_indices(selection: &RowSelection) -> Vec<usize> {
    if selection.has_selection() {
        selection.selected_indices().collect()
    } else {
        Vec::new()
    }
}

/// 空列表视图：无日志与无匹配共用同一条滚动路径，返回的几何与其它分支一致。
fn render_empty_log_rows(ui: &mut egui::Ui, has_any_entries: bool) -> LogRenderOutcome {
    let height = ui.available_height().max(40.0);
    let scroll_output = ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .auto_shrink([false, false])
        .id_salt(LOG_SCROLL_ID)
        .show(ui, |ui| {
            let (title, hint) = if has_any_entries {
                ("无匹配日志", "试着清除搜索或来源过滤")
            } else {
                ("暂无日志", "应用日志会显示在这里")
            };
            // 与终端接收区一致：内容铺满视口并居中，避免自动跟随持续重绘。
            ui.set_min_height(height);
            ui.add_space(((height - 96.0) * 0.5).clamp(8.0, 96.0));
            design::empty_state_compact_with_hint(ui, ICON_ARTICLE, title, hint);
        });

    LogRenderOutcome {
        inner_rect: scroll_output.inner_rect,
        content_height: scroll_output.content_size.y,
        offset_y: scroll_output.state.offset.y,
        pending_navigate_to_id: None,
    }
}

/// 虚拟列表的布局键：换行宽度、字号、可见行代次任一变化都要重建估算高度。
fn log_layout_key(galley_width: f32, font_size: f32, visible_rows_generation: u64) -> u64 {
    let width_key = galley_width.max(0.0).round() as u64;
    width_key
        ^ ((font_size * 1000.0).round() as u64).rotate_left(17)
        ^ visible_rows_generation.rotate_left(31)
}

/// 估算高度只在布局键或行数变化时重建，返回本帧占位用的总高度。
fn sync_log_virtual_rows(
    rows: &VecDeque<LogEntry>,
    virtual_rows: &mut VirtualRowIndex,
    layout_key: u64,
    base_row_height: f32,
    galley_width: f32,
    glyph_width: f32,
) -> f32 {
    if !virtual_rows.matches_layout(layout_key, rows.len()) {
        let row_ids: Vec<u64> = rows.iter().map(|entry| entry.id).collect();
        let estimated_heights: Vec<f32> = rows
            .iter()
            .map(|entry| {
                estimated_log_row_height(entry, base_row_height, galley_width, glyph_width)
            })
            .collect();
        virtual_rows.sync_rows(&row_ids, &estimated_heights, layout_key);
    }
    virtual_rows.total_height().max(base_row_height)
}

/// 主键落在 `rect` 内按下（`None` 表示下方没有空白区，直接判定为未按下）。
fn log_primary_pressed_in_rect(ui: &mut egui::Ui, rect: Option<egui::Rect>) -> bool {
    rect.is_some_and(|rect| {
        ui.input(|input| {
            input.pointer.button_pressed(egui::PointerButton::Primary)
                && input
                    .pointer
                    .hover_pos()
                    .is_some_and(|pos| rect.contains(pos))
        }) && ui.rect_contains_pointer(rect)
    })
}

/// 维护字符级拖选的行端点，返回本帧是否已有字符选区（决定消息行命中区是否扩到整行）。
fn refresh_log_text_selection(
    ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    hovered_idx: Option<usize>,
    message_pressed: bool,
    primary_down: bool,
    text_selection_rows: &mut TextSelectionRows,
) -> bool {
    let owns_text_selection = owns_copy_focus(ui, COPY_OWNER);
    let has_text_selection = owns_text_selection
        && ui
            .ctx()
            .plugin::<LabelSelectionState>()
            .lock()
            .has_selection();
    if !owns_text_selection || (!primary_down && !has_text_selection) {
        text_selection_rows.clear();
    }
    if message_pressed
        && let Some(index) = hovered_idx
        && let Some(entry) = rows.get(index)
    {
        text_selection_rows.begin(entry.id);
    }
    if primary_down
        && text_selection_rows.is_active()
        && let Some(index) = hovered_idx
        && let Some(entry) = rows.get(index)
    {
        text_selection_rows.update(entry.id);
    }
    has_text_selection
}
