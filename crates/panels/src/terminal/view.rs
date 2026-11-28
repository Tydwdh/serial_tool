//! 接收区行视图的布局与绘制：虚拟行度量、行交互起点与内容列绘制。

use super::*;

/// 列宽随字体大小缩放（基准 13px）后的结果，以及由它们累加出的标签列期望宽度。
#[derive(Clone, Copy)]
pub(super) struct RowColumns {
    pub(super) time_col_width: f32,
    pub(super) port_col_width: f32,
    pub(super) col_gap: f32,
    pub(super) row_left_padding: f32,
    pub(super) label_width: f32,
}

pub(super) fn scaled_row_columns(font_size: f32) -> RowColumns {
    let scale = font_size / 13.0;
    let time_col_width = TIME_COL_WIDTH * scale;
    let port_col_width = PORT_COL_WIDTH * scale;
    let dir_col_width = DIR_COL_WIDTH * scale;
    let col_gap = COL_GAP * scale;
    let row_left_padding = ROW_LEFT_PADDING * scale;

    // 标签列 = 左内边距 + 时间 / 端口 / 方向三列（各带一个列间距）
    // 保持逐项累加的顺序：列宽参与 layout 哈希，浮点结合顺序不能变。
    let label_width = row_left_padding
        + (time_col_width + col_gap)
        + (port_col_width + col_gap)
        + (dir_col_width + col_gap);

    RowColumns {
        time_col_width,
        port_col_width,
        col_gap,
        row_left_padding,
        label_width,
    }
}

/// 一帧内行视图的只读输入：几何、显示开关、滚动意图与外部数据。
/// 这些值原先是 `render_rows_view` 的位置参数，相邻的两个 bool
/// （`stick_to_bottom` / `force_scroll_to_bottom`）互换编译不报错、渲染却变；
/// 收进结构体后调用点按字段名书写，参数数量超限的 lint 豁免也随之删除。
/// 可变借用（`selection` / `text_selection_rows` / `virtual_rows`）不是这帧的输入，
/// 仍作为独立参数传入（模式与 log.rs 的 `LogRowFrame` 一致）。
pub(super) struct RowsViewInputs<'a> {
    pub(super) scroll_key: &'a str,
    pub(super) height: f32,
    pub(super) visible_ids_update: VisibleIdsUpdate,
    pub(super) scroll_to_row: Option<usize>,
    pub(super) show_hex: bool,
    pub(super) show_raw: bool,
    pub(super) stick_to_bottom: bool,
    pub(super) force_scroll_to_bottom: bool,
    pub(super) wheel_scroll_delta_y: f32,
    pub(super) font_size: f32,
    pub(super) port_aliases: &'a HashMap<String, String>,
    pub(super) empty_title: &'a str,
    pub(super) empty_hint: &'a str,
    pub(super) navigate_highlight: Option<(u64, f64)>,
}

/// 无数据时的接收区：只画引导文案，并保留滚动条占位。
pub(super) fn render_empty_rows_view(
    ui: &mut egui::Ui,
    inputs: &RowsViewInputs<'_>,
) -> RenderOutcome {
    let (scroll_key, empty_hint) = (inputs.scroll_key, inputs.empty_hint);
    let height = inputs.height.max(40.0);
    let scroll_output = ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .max_height(height)
        .auto_shrink([false, false])
        .id_salt((scroll_key, "v2"))
        .show(ui, |ui| {
            // 内容高度铺满视口，空状态才不会触发「内容高于视口」的自动跟随修复；
            // 引导块在剩余空间里垂直居中。
            ui.set_min_height(height);
            ui.add_space(((height - 96.0) * 0.5).clamp(8.0, 96.0));
            design::empty_state_compact_with_hint(
                ui,
                ICON_TERMINAL,
                inputs.empty_title,
                empty_hint,
            );
        });

    RenderOutcome {
        inner_rect: scroll_output.inner_rect,
        content_height: scroll_output.content_size.y,
        offset_y: scroll_output.state.offset.y,
        pending_navigate_to_id: None,
    }
}

/// 一帧内所有行共用的度量：列宽、galley 可用宽度、字体度量与 layout 哈希。
pub(super) struct RowMeasure {
    pub(super) show_hex: bool,
    pub(super) show_raw: bool,
    pub(super) hex_width: f32,
    pub(super) preview_width: f32,
    pub(super) galley_width: f32,
    pub(super) preview_galley_width: f32,
    pub(super) text_padding: f32,
    pub(super) text_color: Color32,
    pub(super) row_height: f32,
    pub(super) font_id: egui::FontId,
    pub(super) layout_key: u64,
}

pub(super) fn measure_rows(
    ui: &mut egui::Ui,
    widths: &TerminalTableWidths,
    font_id: &egui::FontId,
    row_height: f32,
    inputs: &RowsViewInputs<'_>,
) -> RowMeasure {
    let (font_size, show_hex, show_raw) = (inputs.font_size, inputs.show_hex, inputs.show_raw);
    let hex_width = widths.hex;
    let preview_width = widths.preview;
    let text_padding = 4.0;
    let text_color = ui.style().visuals.text_color();

    let galley_width = (hex_width - text_padding).max(0.0).floor();
    let preview_galley_width = if show_hex {
        (preview_width - text_padding).max(0.0).floor()
    } else {
        0.0
    };
    let content_width_px = galley_width.max(0.0).round() as i32;
    let preview_width_px = preview_galley_width.max(0.0).round() as i32;

    let layout_key = terminal_layout_key(
        show_hex,
        show_raw,
        font_size,
        content_width_px,
        preview_width_px,
    );
    RowMeasure {
        show_hex,
        show_raw,
        hex_width,
        preview_width,
        galley_width,
        preview_galley_width,
        text_padding,
        text_color,
        row_height,
        font_id: font_id.clone(),
        layout_key,
    }
}

/// 维护虚拟行索引：能确认只是尾部追加时走 append，否则整体同步；返回本帧总高度。
pub(super) fn sync_rows_virtual_index(
    ui: &egui::Ui,
    virtual_rows: &mut VirtualRowIndex,
    row_ids: &[u64],
    visible_ids_update: VisibleIdsUpdate,
    layout_key: u64,
    row_height: f32,
) -> f32 {
    let virtual_rows_changed =
        if visible_ids_update.append_only && !virtual_rows.needs_sync(layout_key, row_height) {
            virtual_rows.append_ids(row_ids, layout_key, row_height)
        } else if visible_ids_update.changed || virtual_rows.needs_sync(layout_key, row_height) {
            virtual_rows.sync_ids(row_ids, layout_key, row_height)
        } else {
            false
        };
    if virtual_rows_changed {
        ui.ctx().request_repaint();
    }
    virtual_rows.total_height().max(row_height)
}

/// 区域划分：元数据列 | 正文（hex/raw/display） | 预览列（仅 HEX 模式）。
pub(super) struct RowsRects {
    pub(super) full_rect: egui::Rect,
    pub(super) label_rect: egui::Rect,
    pub(super) hex_rect: egui::Rect,
    pub(super) preview_rect: Option<egui::Rect>,
    pub(super) data_rect: egui::Rect,
    pub(super) viewport_rect: egui::Rect,
    pub(super) blank_rect: Option<egui::Rect>,
    pub(super) blank_response: Option<egui::Response>,
}

/// 为整块行内容分配布局空间，并算出各列的区域矩形。
pub(super) fn allocate_rows_rects(
    ui: &mut egui::Ui,
    widths: &TerminalTableWidths,
    full_width: f32,
    total_height: f32,
    inputs: &RowsViewInputs<'_>,
) -> RowsRects {
    let (scroll_key, show_hex) = (inputs.scroll_key, inputs.show_hex);
    let (label_width, hex_width, preview_width) = (widths.label, widths.hex, widths.preview);
    let (full_rect, _alloc_response) =
        ui.allocate_exact_size(egui::vec2(full_width, total_height), Sense::hover());

    // 区域划分：元数据列 | 正文（hex/raw/display） | 预览列（仅 HEX 模式）
    let label_rect =
        egui::Rect::from_min_size(full_rect.left_top(), egui::vec2(label_width, total_height));
    let hex_rect = egui::Rect::from_min_size(
        egui::pos2(full_rect.left() + label_width, full_rect.top()),
        egui::vec2(hex_width, total_height),
    );
    let preview_rect = if show_hex {
        Some(egui::Rect::from_min_size(
            egui::pos2(full_rect.left() + label_width + hex_width, full_rect.top()),
            egui::vec2(preview_width, total_height),
        ))
    } else {
        None
    };
    let data_rect = egui::Rect::from_min_max(hex_rect.left_top(), full_rect.right_bottom());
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
            ui.make_persistent_id(("terminal-blank", scroll_key)),
            Sense::click(),
        )
    });
    RowsRects {
        full_rect,
        label_rect,
        hex_rect,
        preview_rect,
        data_rect,
        viewport_rect,
        blank_rect,
        blank_response,
    }
}

/// 本帧需要布局的行范围：虚拟列表的视口范围，并在字符拖选期间并入选区端点所在行。
pub(super) fn rows_render_range(
    virtual_rows: &VirtualRowIndex,
    row_ids: &[u64],
    rects: &RowsRects,
    row_height: f32,
    text_selection_rows: &mut TextSelectionRows,
) -> std::ops::Range<usize> {
    let (viewport_rect, full_rect) = (rects.viewport_rect, rects.full_rect);
    let scroll_offset = (viewport_rect.top() - full_rect.top()).max(0.0);
    let base_range =
        virtual_rows.visible_range(scroll_offset, viewport_rect.height(), row_height * 2.0);
    let text_selection_layout_range = if text_selection_rows.is_active() {
        text_selection_rows.layout_range(row_ids.iter().copied())
    } else {
        None
    };
    let render_start = text_selection_layout_range
        .as_ref()
        .map_or(base_range.start, |range| {
            base_range.start.min(*range.start())
        });
    let render_end = text_selection_layout_range
        .as_ref()
        .map_or(base_range.end, |range| {
            base_range.end.max(range.end().saturating_add(1))
        });
    render_start..render_end.min(row_ids.len())
}

/// 本帧的交互状态：元数据区 / 正文列合并出的点击 response、字符拖选的指针状态、
/// 框选产生的滚动量。
pub(super) struct RowsInteraction {
    pub(super) ctx_response: egui::Response,
    pub(super) text_drag_response: Option<egui::Response>,
    pub(super) primary_down: bool,
    pub(super) has_text_selection: bool,
    pub(super) scroll_delta: f32,
}

impl RowsInteraction {
    /// 正文列的 response 既用于边缘滚动的拖选判定，也要并入元数据区的点击判定。
    pub(super) fn merge_text_response(&mut self, response: &egui::Response) {
        self.text_drag_response = Some(match self.text_drag_response.take() {
            Some(accumulated) => accumulated | response.clone(),
            None => response.clone(),
        });
        self.ctx_response |= response.clone();
    }
}

/// 收集本帧的鼠标交互：悬停行、按下清选、字符级拖选端点、元数据列的整行框选。
pub(super) fn begin_rows_interaction(
    ui: &mut egui::Ui,
    scroll_key: &str,
    hl: &RowHighlight,
    row_ids: &[u64],
    rects: &RowsRects,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) -> RowsInteraction {
    let (label_rect, data_rect, blank_rect) = (rects.label_rect, rects.data_rect, rects.blank_rect);
    let blank_response = rects.blank_response.clone();
    let mut ctx_response = ui.interact(
        label_rect,
        ui.make_persistent_id(("terminal-metadata", scroll_key)),
        Sense::click_and_drag(),
    );
    if let Some(response) = blank_response {
        ctx_response |= response;
    }
    let hovered_idx = ui
        .input(|input| input.pointer.hover_pos().map(|pos| pos.y))
        .and_then(|y| hl.row_index_at_y_clamped(y));
    let data_pressed = ui.input(|input| {
        input.pointer.button_pressed(egui::PointerButton::Primary)
            && input
                .pointer
                .hover_pos()
                .is_some_and(|pos| data_rect.contains(pos))
    }) && ui.rect_contains_pointer(data_rect);
    let blank_pressed = blank_rect.is_some_and(|rect| {
        ui.input(|input| {
            input.pointer.button_pressed(egui::PointerButton::Primary)
                && input
                    .pointer
                    .hover_pos()
                    .is_some_and(|pos| rect.contains(pos))
        }) && ui.rect_contains_pointer(rect)
    });
    if data_pressed || blank_pressed {
        selection.clear();
    }
    let primary_down = ui.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
    let has_text_selection = begin_rows_text_selection(
        ui,
        hovered_idx,
        data_pressed,
        primary_down,
        row_ids,
        text_selection_rows,
    );
    let scroll_delta = handle_rows_selection(
        ui,
        label_rect,
        hovered_idx,
        blank_pressed,
        selection,
        text_selection_rows,
    );
    RowsInteraction {
        ctx_response,
        text_drag_response: None,
        primary_down,
        has_text_selection,
        scroll_delta,
    }
}

fn begin_rows_text_selection(
    ui: &mut egui::Ui,
    hovered_idx: Option<usize>,
    data_pressed: bool,
    primary_down: bool,
    row_ids: &[u64],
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
    if data_pressed
        && let Some(index) = hovered_idx
        && let Some(row_id) = row_ids.get(index)
    {
        text_selection_rows.begin(*row_id);
    }
    if primary_down
        && text_selection_rows.is_active()
        && let Some(index) = hovered_idx
        && let Some(row_id) = row_ids.get(index)
    {
        text_selection_rows.update(*row_id);
    }
    has_text_selection
}

fn handle_rows_selection(
    ui: &mut egui::Ui,
    label_rect: egui::Rect,
    hovered_idx: Option<usize>,
    blank_pressed: bool,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) -> f32 {
    let mut scroll_delta: f32 = 0.0;
    let row_selection_started = selection.handle_input(
        ui,
        label_rect,
        ui.clip_rect().intersect(label_rect),
        hovered_idx,
        &mut scroll_delta,
    );
    if row_selection_started || blank_pressed || selection.is_dragging() {
        text_selection_rows.clear();
        ui.ctx()
            .plugin::<LabelSelectionState>()
            .lock()
            .clear_selection();
    }
    scroll_delta
}

/// 单行的渲染产物：正文 / 预览 galley 与本行的纵向几何（行顶、行高、元数据基线）。
pub(super) struct RenderedRow {
    pub(super) current_y: f32,
    pub(super) entry_height: f32,
    pub(super) label_y: f32,
    pub(super) galley: std::sync::Arc<egui::Galley>,
    pub(super) preview_galley: Option<std::sync::Arc<egui::Galley>>,
}

/// 布局单行的正文与预览 galley，并算出该行的真实高度。
pub(super) fn build_row_galleys(
    ui: &mut egui::Ui,
    row: &VisibleRow<'_>,
    current_y: f32,
    measure: &RowMeasure,
) -> RenderedRow {
    let (show_hex, show_raw) = (measure.show_hex, measure.show_raw);
    let (galley_width, preview_galley_width, text_color, row_height) = (
        measure.galley_width,
        measure.preview_galley_width,
        measure.text_color,
        measure.row_height,
    );
    let font_id = measure.font_id.clone();
    // 未封存的行与已封存的行**同样渲染**：接收区该按原样显示收到的多行数据。
    // 从前这里对 LiveTail 做单行压缩（只留最后一行、超宽前缀 "…"），于是"数据超过
    // 一行"时用户只看到最后一行，且在没有后续数据把它封存之前一直保持那样。
    let content = visible_row_content(row, show_hex, show_raw);
    let content = if content.is_empty() {
        " ".to_owned()
    } else {
        content
    };

    let mut layout_job =
        egui::text::LayoutJob::simple(content, font_id.clone(), text_color, galley_width);
    layout_job.halign = egui::Align::LEFT;
    let galley = ui.fonts_mut(|f| f.layout_job(layout_job));

    let preview_galley = if show_hex {
        let preview_text = if row.preview_text.is_empty() {
            " ".to_owned()
        } else {
            row.preview_text.to_string()
        };
        let mut layout_job = egui::text::LayoutJob::simple(
            preview_text,
            font_id.clone(),
            theme::text_dimmed(),
            preview_galley_width,
        );
        layout_job.halign = egui::Align::LEFT;
        Some(ui.fonts_mut(|f| f.layout_job(layout_job)))
    } else {
        None
    };

    let mut entry_height = galley.size().y.max(row_height);
    if let Some(preview) = &preview_galley {
        entry_height = entry_height.max(preview.size().y);
    }
    let entry_height = entry_height.round().max(row_height);
    RenderedRow {
        current_y,
        entry_height,
        label_y: current_y + row_height * 0.5,
        galley,
        preview_galley,
    }
}

/// 行背景：悬停高亮（框选模式下跳过）与框选高亮。
pub(super) fn paint_row_hover_and_selection(
    ui: &egui::Ui,
    hl: &RowHighlight,
    selection: &RowSelection,
    rects: &RowsRects,
    rendered: &RenderedRow,
    row_idx: usize,
) {
    let (full_rect, current_y, entry_height) =
        (rects.full_rect, rendered.current_y, rendered.entry_height);
    // 高亮悬停行（框选模式下跳过）
    let has_selection = selection.has_selection();
    if !has_selection {
        hl.paint_background(ui, full_rect, current_y, entry_height);
    }

    // 框选高亮（使用 WIDGET_HOVER 颜色，与 hover 一致）
    if selection.is_selected(row_idx) {
        selection.paint(ui, full_rect, current_y, entry_height);
    }
}

/// 跳转目标行高亮：叠在 selection / hover 之上，按剩余时间淡出。
pub(super) fn paint_navigate_highlight(
    ui: &egui::Ui,
    rects: &RowsRects,
    rendered: &RenderedRow,
    row: &VisibleRow<'_>,
    navigate_highlight: Option<(u64, f64)>,
) {
    let (full_rect, current_y, entry_height) =
        (rects.full_rect, rendered.current_y, rendered.entry_height);
    // 跳转目标行高亮（叠在 selection/hover 之上，按剩余时间淡出）
    if let Some((target_id, start)) = navigate_highlight
        && row.id == target_id
    {
        let now = ui.ctx().input(|i| i.time);
        let elapsed = now - start;
        if elapsed < NAV_HIGHLIGHT_DURATION {
            let alpha = if elapsed > NAV_HIGHLIGHT_DURATION - NAV_FADE {
                ((NAV_HIGHLIGHT_DURATION - elapsed) / NAV_FADE).clamp(0.0, 1.0)
            } else {
                1.0
            };
            ui.painter_at(full_rect).rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(full_rect.left(), current_y),
                    egui::vec2(full_rect.width(), entry_height),
                ),
                0.0,
                theme::nav_highlight().gamma_multiply(alpha as f32),
            );
            ui.ctx().request_repaint();
        }
    }
}

/// 左侧元数据列：时间 / 端口 / 方向。
pub(super) fn paint_row_labels(
    ui: &mut egui::Ui,
    row: &VisibleRow<'_>,
    rects: &RowsRects,
    columns: &RowColumns,
    measure: &RowMeasure,
    rendered: &RenderedRow,
    port_aliases: &HashMap<String, String>,
) {
    let (time_col_width, port_col_width, col_gap, row_left_padding) = (
        columns.time_col_width,
        columns.port_col_width,
        columns.col_gap,
        columns.row_left_padding,
    );
    let (label_rect, current_y, entry_height, label_y) = (
        rects.label_rect,
        rendered.current_y,
        rendered.entry_height,
        rendered.label_y,
    );
    let font_id = measure.font_id.clone();
    let label_painter = ui.painter_at(label_rect);
    // --- 左侧元数据列 ---
    let mut x = label_rect.left() + row_left_padding;

    label_painter.text(
        egui::pos2(x, label_y),
        egui::Align2::LEFT_CENTER,
        row.timestamp_label.as_ref(),
        font_id.clone(),
        theme::text_secondary(),
    );
    x += time_col_width + col_gap;

    if let Some(port) = row.port.as_deref() {
        let port_text = port_display_name(port, port_aliases);
        let port_galley = egui::WidgetText::from(port_text.as_ref())
            .color(theme::yellow())
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                port_col_width.max(0.0),
                font_id.clone(),
            );
        label_painter.galley(
            egui::pos2(x, label_y - port_galley.size().y / 2.0),
            port_galley,
            theme::yellow(),
        );
        ui.interact(
            egui::Rect::from_min_size(
                egui::pos2(x, current_y),
                egui::vec2(port_col_width.max(0.0), entry_height),
            ),
            ui.make_persistent_id(("terminal-port", row.id)),
            Sense::hover(),
        )
        .on_hover_text(port);
    }
    x += port_col_width + col_gap;

    let (dir_label, dir_color) = direction_label(row.direction);
    label_painter.text(
        egui::pos2(x, label_y),
        egui::Align2::LEFT_CENTER,
        dir_label,
        font_id.clone(),
        dir_color,
    );
}

/// 正文列一行的命中区与交互 response。
pub(super) struct RowTextHit {
    pub(super) galley_pos: egui::Pos2,
    pub(super) row_text_rect: egui::Rect,
    pub(super) hex_row_rect: egui::Rect,
    pub(super) response: egui::Response,
}

/// 构造正文列的命中区 response。
pub(super) fn row_text_hit(
    ui: &mut egui::Ui,
    row: &VisibleRow<'_>,
    rendered: &RenderedRow,
    rects: &RowsRects,
    measure: &RowMeasure,
    interaction: &RowsInteraction,
) -> RowTextHit {
    let (hex_rect, hex_width, text_padding) =
        (rects.hex_rect, measure.hex_width, measure.text_padding);
    let (current_y, entry_height, galley) =
        (rendered.current_y, rendered.entry_height, &rendered.galley);
    let (has_text_selection, primary_down) =
        (interaction.has_text_selection, interaction.primary_down);
    let galley_pos = egui::pos2(hex_rect.left() + text_padding, current_y);
    // row_text_rect 只覆盖 galley 实际文本区域。点击文本 → egui 字符级拖选；
    // 点击文本外的空白（文本前 padding、行尾、文本上下）→ 整行选中。
    let galley_size = galley.size();
    let row_text_rect = egui::Rect::from_min_size(galley_pos, galley_size);
    let hex_row_rect = egui::Rect::from_min_size(
        egui::pos2(hex_rect.left(), current_y),
        egui::vec2(hex_width, entry_height),
    );
    // 先构造 response：文本外空白分支（按下即选）与文本内 clicked 分支
    // （松开判定）都要用到它。
    // 正文列用独立的 id salt，避免与预览列的交互 id 冲突
    let row_id = ui.make_persistent_id(("hex", row.id));
    // 字符拖选已经开始后，将命中区扩展到整条内容行。这样从面板外
    // 移回来时，即使当前行比起点短、指针落在文字右侧，egui 也能
    // 把内部 cursor 从旧端点迁移到当前行。
    let text_interact_rect = if has_text_selection && primary_down {
        hex_row_rect
    } else {
        row_text_rect
    };
    let response = ui.interact(text_interact_rect, row_id, Sense::click_and_drag());
    RowTextHit {
        galley_pos,
        row_text_rect,
        hex_row_rect,
        response,
    }
}

/// 正文列的整行选中：文本外空白按下即选中，文本内松开且未拖动才选中。
pub(super) fn handle_row_text_press(
    ui: &egui::Ui,
    hit: &RowTextHit,
    row_idx: usize,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) {
    let (hex_row_rect, row_text_rect, response) =
        (hit.hex_row_rect, hit.row_text_rect, &hit.response);
    let (primary_pressed, ctrl, shift) = ui.input(|i| {
        (
            i.pointer.button_pressed(egui::PointerButton::Primary),
            i.modifiers.ctrl || i.modifiers.command,
            i.modifiers.shift,
        )
    });
    // 文本外空白处按下 → 整行选中（即时反馈，与点元数据区等效）。
    // drag/release 由 handle_input 接管（label_rect 入口），这里只触发 begin。
    if primary_pressed
        && ui.rect_contains_pointer(hex_row_rect)
        && !ui.rect_contains_pointer(row_text_rect)
    {
        text_selection_rows.clear();
        selection.begin_pointer(row_idx, ctrl, shift);
        // 整行选中与字符级文本选区互斥：清掉 egui 的 label 文本选区。
        ui.ctx()
            .plugin::<LabelSelectionState>()
            .lock()
            .clear_selection();
    }
    // 文本内：松开且未拖动 → 整行选中。
    // response.clicked() 在 egui 中只有"按下→原地松开、未拖动"才为 true
    // （拖动超过阈值后松开走 drag，clicked 为 false，字符选区正常进行）。
    // Ctrl/Shift/Ctrl+Shift 修饰键在松开时读取，复用 begin_pointer 语义。
    if response.clicked() && ui.rect_contains_pointer(row_text_rect) {
        text_selection_rows.clear();
        selection.begin_pointer(row_idx, ctrl, shift);
        ui.ctx()
            .plugin::<LabelSelectionState>()
            .lock()
            .clear_selection();
    }
}

/// 正文列文本：框选拖动期间只画 galley，否则交给 egui 做字符级选区。
pub(super) fn paint_row_text(
    ui: &mut egui::Ui,
    hit: &RowTextHit,
    rendered: &RenderedRow,
    measure: &RowMeasure,
    selection: &RowSelection,
) {
    let (galley_pos, response, galley, text_color) = (
        hit.galley_pos,
        &hit.response,
        &rendered.galley,
        measure.text_color,
    );
    if selection.is_dragging() {
        ui.painter().add(egui::epaint::TextShape::new(
            galley_pos,
            galley.clone(),
            text_color,
        ));
    } else {
        LabelSelectionState::label_text_selection(
            ui,
            response,
            galley_pos,
            galley.clone(),
            text_color,
            Stroke::NONE,
        );
    }
}

/// 预览列文本（仅 HEX 模式）。
pub(super) fn paint_row_preview(
    ui: &egui::Ui,
    rects: &RowsRects,
    measure: &RowMeasure,
    rendered: &RenderedRow,
) {
    let (preview_width, text_padding, current_y) = (
        measure.preview_width,
        measure.text_padding,
        rendered.current_y,
    );
    if let (Some(pr), Some(pg)) = (rects.preview_rect, rendered.preview_galley.as_ref())
        && preview_width > 0.0
    {
        let preview_pos = egui::pos2(pr.left() + text_padding, current_y);
        let preview_painter = ui.painter_at(pr);
        preview_painter.add(egui::epaint::TextShape::new(
            preview_pos,
            pg.clone(),
            theme::text_dimmed(),
        ));
    }
}
