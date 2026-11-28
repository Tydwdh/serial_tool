//! 日志行交互：选择输入、字符选区维护、复制快捷键、右键菜单与导出文本构造。

use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LogTableWidths {
    pub(super) label: f32,
    pub(super) message: f32,
}

pub(super) fn log_table_widths(full_width: f32, desired_label_width: f32) -> LogTableWidths {
    let full_width = full_width.max(0.0);
    let label = desired_label_width.min(full_width);
    let message = (full_width - label).max(0.0);

    LogTableWidths { label, message }
}

pub(super) fn estimated_log_row_height(
    entry: &LogEntry,
    base_row_height: f32,
    message_width: f32,
    glyph_width: f32,
) -> f32 {
    (estimated_wrapped_line_count(&entry.message, message_width, glyph_width) as f32
        * base_row_height)
        .round()
        .max(base_row_height)
}

/// 一帧内日志行视图的只读输入：滚动意图、显示代次与跳转目标。
/// 这些值原先是 `render_log_rows` 的位置参数，相邻 bool
/// （`stick_to_bottom` / `force_scroll_to_bottom`）互换编译不报错、渲染却变；
/// 收进结构体后调用点按字段名书写，参数数量超限的 lint 豁免也随之删除。
/// 可变借用（`selection` / `text_selection_rows` / `virtual_rows`）不是这帧的输入，
/// 仍作为独立参数传入（模式与 terminal.rs 的 `RowsViewInputs` 一致）。
pub(super) struct LogRowsInputs {
    pub(super) has_any_entries: bool,
    pub(super) scroll_to_row: Option<usize>,
    pub(super) stick_to_bottom: bool,
    pub(super) force_scroll_to_bottom: bool,
    pub(super) wheel_scroll_delta_y: f32,
    pub(super) font_size: f32,
    pub(super) visible_rows_generation: u64,
    pub(super) navigate_highlight: Option<(u64, f64)>,
}

/// 标签列的整行框选输入：返回本帧累加到的滚动量，框选开始时清掉字符选区。
pub(super) fn handle_log_row_selection_input(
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

/// 排版一条消息的 galley，返回 galley 与实测行高（不小于基准行高）。
pub(super) fn layout_log_message_galley(
    ui: &mut egui::Ui,
    entry: &LogEntry,
    font_id: &egui::FontId,
    text_color: egui::Color32,
    galley_width: f32,
    base_row_height: f32,
) -> (std::sync::Arc<egui::Galley>, f32) {
    let mut layout_job = egui::text::LayoutJob::simple(
        entry.message.clone(),
        font_id.clone(),
        text_color,
        galley_width,
    );
    layout_job.halign = egui::Align::LEFT;
    let galley = ui.fonts_mut(|f| f.layout_job(layout_job));
    let height = galley.size().y.max(base_row_height).round();
    (galley, height)
}

/// 跳转目标行高亮：剩余时长末段淡出，计时未结束时请求下一帧继续画。
pub(super) fn paint_log_navigate_highlight(
    ui: &mut egui::Ui,
    full_rect: egui::Rect,
    entry: &LogEntry,
    navigate_highlight: Option<(u64, f64)>,
    current_y: f32,
    entry_height: f32,
) {
    if let Some((target_id, start)) = navigate_highlight
        && entry.id == target_id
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

/// 构造消息行的命中区与 `Response`，同时返回 galley 绘制位置与实际文本区域。
pub(super) fn interact_log_message_row(
    ui: &mut egui::Ui,
    entry: &LogEntry,
    galley: &std::sync::Arc<egui::Galley>,
    msg_row_rect: egui::Rect,
    text_padding: f32,
    has_text_selection: bool,
    primary_down: bool,
) -> (egui::Response, egui::Pos2, egui::Rect) {
    // galley 从行顶开始绘制（和终端面板一致）
    let galley_pos = egui::pos2(msg_row_rect.left() + text_padding, msg_row_rect.top());
    // row_text_rect 只覆盖 galley 实际文本区域。点击文本 → egui 字符级拖选；
    // 点击文本外的空白 → 整行选中。
    let galley_size = galley.size();
    let row_text_rect = egui::Rect::from_min_size(galley_pos, galley_size);
    // 先构造 response：文本外空白分支（按下即选）与文本内 clicked 分支
    // （松开判定）都要用到它。
    let row_id = ui.make_persistent_id(("log-msg", entry.id));
    // 字符拖选已经开始后，将命中区扩展到整条消息行。这样从面板外
    // 移回来时，即使当前行较短、指针落在文字右侧，egui 也能把
    // 内部 cursor 从旧端点迁移到当前行。
    let text_interact_rect = if has_text_selection && primary_down {
        msg_row_rect
    } else {
        row_text_rect
    };
    let response = ui.interact(text_interact_rect, row_id, Sense::click_and_drag());
    (response, galley_pos, row_text_rect)
}

/// 整行选中（含 ctrl/shift 扩选），并清掉字符级选区，避免两套选区叠加。
fn select_log_whole_row(
    ui: &mut egui::Ui,
    row_idx: usize,
    ctrl: bool,
    shift: bool,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) {
    text_selection_rows.clear();
    selection.begin_pointer(row_idx, ctrl, shift);
    ui.ctx()
        .plugin::<LabelSelectionState>()
        .lock()
        .clear_selection();
}

/// 消息列上的按下/单击判定：文本外空白即时整行选中，文本内单击（未拖动）同样整行选中。
pub(super) fn handle_log_message_row_click(
    ui: &mut egui::Ui,
    response: &egui::Response,
    row_text_rect: egui::Rect,
    msg_row_rect: egui::Rect,
    row_idx: usize,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
) {
    let (primary_pressed, ctrl, shift) = ui.input(|i| {
        (
            i.pointer.button_pressed(egui::PointerButton::Primary),
            i.modifiers.ctrl || i.modifiers.command,
            i.modifiers.shift,
        )
    });
    // 文本外空白处按下 → 整行选中（即时反馈）。
    if primary_pressed
        && ui.rect_contains_pointer(msg_row_rect)
        && !ui.rect_contains_pointer(row_text_rect)
    {
        select_log_whole_row(ui, row_idx, ctrl, shift, selection, text_selection_rows);
    }
    // 文本内：松开且未拖动 → 整行选中。
    // response.clicked() 只有"按下→原地松开、未拖动"才为 true
    // （拖动超过阈值后松开走 drag，clicked 为 false，字符选区正常）。
    if response.clicked() && ui.rect_contains_pointer(row_text_rect) {
        select_log_whole_row(ui, row_idx, ctrl, shift, selection, text_selection_rows);
    }
}

/// 绘制消息文本：整行框选拖拽中直接画 galley，否则交给 egui 做字符级选区绘制。
pub(super) fn paint_log_message_text(
    ui: &mut egui::Ui,
    response: &egui::Response,
    galley_pos: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    text_color: egui::Color32,
    row_dragging: bool,
) {
    if row_dragging {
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

/// 实测行高超过估算值时补齐占位高度，并在行高变化时请求下一帧。
pub(super) fn finish_log_row_heights(
    ui: &mut egui::Ui,
    virtual_rows: &mut VirtualRowIndex,
    total_height: f32,
    row_heights_changed: bool,
) {
    let actual_total = virtual_rows.total_height().round();
    if row_heights_changed {
        ui.ctx().request_repaint();
    }
    if actual_total > total_height + 0.5 {
        ui.allocate_space(egui::vec2(0.0, actual_total - total_height));
    }
}

/// 拖选期间的边缘滚动与滚轮滚动，与普通滚动互不重复。
pub(super) fn apply_log_selection_scroll(
    ui: &mut egui::Ui,
    text_drag_response: &Option<egui::Response>,
    selection: &RowSelection,
    message_rect: egui::Rect,
    viewport_rect: egui::Rect,
    wheel_scroll_delta_y: f32,
    mut scroll_delta: f32,
) {
    let text_selection_dragging = text_drag_response
        .as_ref()
        .is_some_and(|response| response.dragged_by(egui::PointerButton::Primary));
    if text_selection_dragging
        && let Some(pointer_y) = ui.input(|input| input.pointer.hover_pos().map(|pos| pos.y))
    {
        scroll_delta += edge_scroll_delta(pointer_y, viewport_rect.intersect(message_rect));
    }

    // egui 在左键拖选期间会阻止 ScrollArea 读取滚轮；这里仅在选择拖拽
    // 确实生效时补回滚轮量，普通滚动仍由 ScrollArea 自己处理，避免重复。
    scroll_delta += wheel_scroll_during_selection(
        text_selection_dragging || selection.is_dragging(),
        wheel_scroll_delta_y,
    );

    // 边缘滚动 / 拖选时滚轮滚动
    if scroll_delta != 0.0 {
        ui.scroll_with_delta(egui::vec2(0.0, scroll_delta));
        ui.ctx().request_repaint();
    }
}

/// 循环结束后统一解析本帧的行交互：冻结高亮行、右键单选、双击跳转与悬停行文本。
/// 返回 `(双击跳转目标, 悬停行的整行文本与纯消息文本)`。
pub(super) fn resolve_log_row_clicks(
    ui: &mut egui::Ui,
    interaction: &mut LogRowsInteraction,
    rows: &VecDeque<LogEntry>,
    selection: &mut RowSelection,
    frame: &LogRowFrame,
    scroll_to_row: Option<usize>,
    virtual_rows: &VirtualRowIndex,
) -> (Option<u64>, Option<(String, String)>) {
    let full_rect = frame.full_rect;
    let hl = &mut interaction.hl;
    let ctx_response = &interaction.ctx_response;
    let mut navigate_target: Option<u64> = None;
    let frozen_row_idx = hl.resolve_click(
        ui,
        ctx_response,
        ui.make_persistent_id(("log-frozen-row", LOG_SCROLL_ID)),
    );
    if ctx_response.clicked_by(egui::PointerButton::Secondary)
        && let Some(index) = frozen_row_idx
        && !selection.is_selected(index)
    {
        selection.select_only(index);
    }
    // 双击任意位置（文字或空白）→ 离开搜索进入上下文。
    // 用全局 button_double_clicked + 整行 rect 命中，不再依赖只覆盖文本列的 ctx_response。
    let double_clicked = ui.input(|i| {
        i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
    }) && ui.rect_contains_pointer(full_rect);
    if double_clicked
        && let Some(idx) = frozen_row_idx.or_else(|| hl.hover_index(ui))
        && let Some(entry) = rows.get(idx)
    {
        navigate_target = Some(entry.id);
    }
    // 跳转到目标行。目标常在视口外，此时 RowHighlight 没有它的 Y 范围；
    // 用虚拟行索引算出内容坐标，否则一次性 scroll_to_row 会被白白消费。
    if let Some(target_row) = scroll_to_row {
        let y_top = hl
            .row_y_range(target_row)
            .map(|(top, _)| top)
            .unwrap_or_else(|| frame.label_rect.top() + virtual_rows.row_top(target_row));
        let target_rect = egui::Rect::from_min_size(egui::pos2(0.0, y_top), egui::vec2(1.0, 1.0));
        ui.scroll_to_rect(target_rect, Some(egui::Align::Center));
    }
    let hovered_row = if ctx_response.context_menu_opened()
        || ctx_response.clicked_by(egui::PointerButton::Secondary)
    {
        frozen_row_idx
    } else {
        hl.hover_index(ui)
    }
    .and_then(|idx| {
        rows.get(idx)
            .map(|entry| (log_display_line(entry), entry.message.clone()))
    });
    (navigate_target, hovered_row)
}

/// Ctrl+A 整行全选与 Ctrl+C 复制：两者都只在面板持有复制焦点且无 TextEdit 聚焦时生效。
pub(super) fn handle_log_copy_shortcuts(
    ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    selection: &mut RowSelection,
    selected_indices: &[usize],
) {
    // Ctrl+A 全选：无 TextEdit 聚焦时选中所有可见行。
    // 用 consume_key 消费事件，阻止 egui 的 LabelSelectionState 再对当前 galley
    // 做字符级 Ctrl+A 全选（会与整行多选冲突）。
    if owns_copy_focus(ui, COPY_OWNER)
        && !ui.ctx().text_edit_focused()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::A))
    {
        selection.select_all();
    }

    // Ctrl+C 复制选中行：有选中、收到 Event::Copy、且无 TextEdit 聚焦时触发。
    // 复制 full（含时间戳/级别/来源前缀），与右键菜单"复制选中行"一致。
    // egui 0.35 把 Ctrl+C 转成 Event::Copy 事件，用 text_edit_focused 判断 TextEdit 聚焦。
    let copy_requested = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
    if !selected_indices.is_empty()
        && copy_requested
        && owns_copy_focus(ui, COPY_OWNER)
        && !ui.ctx().text_edit_focused()
        && let Some(full) = build_selected_log_full_text(rows, selected_indices)
    {
        copy_text_with_feedback(
            ui,
            full,
            format!(
                "已复制 {} 行日志（含时间、级别和来源）",
                selected_indices.len()
            ),
        );
    }
    if selected_indices.is_empty()
        && copy_requested
        && owns_copy_focus(ui, COPY_OWNER)
        && !ui.ctx().text_edit_focused()
        && ui
            .ctx()
            .plugin::<LabelSelectionState>()
            .lock()
            .has_selection()
    {
        report_copy_feedback(ui, "已复制所选文本");
    }
}

/// 右键菜单：选中行/悬停行/全部可见内容的复制项，文本按需构造。
pub(super) fn show_log_context_menu(
    ctx_ui: &mut egui::Ui,
    rows: &VecDeque<LogEntry>,
    selected_indices: &[usize],
    hovered_row: &Option<(String, String)>,
) {
    let selected_count = selected_indices.len();
    let target_count = if selected_count > 0 {
        selected_count
    } else {
        usize::from(hovered_row.is_some())
    };
    let full_label = if selected_count > 0 {
        format!("复制选中 {selected_count} 行（含元数据）")
    } else {
        "复制此行（含元数据）".to_owned()
    };
    if bulk_copy_button(ctx_ui, "log-selected-full", full_label, target_count) {
        let text = if selected_count > 0 {
            build_selected_log_full_text(rows, selected_indices)
        } else {
            hovered_row.as_ref().map(|(full, _)| full.clone())
        };
        if let Some(text) = text {
            copy_text_with_feedback(
                ctx_ui,
                text,
                format!("已复制 {target_count} 行日志（含时间、级别和来源）"),
            );
        }
        ctx_ui.close();
    }

    let message_label = if selected_count > 0 {
        format!("复制选中 {selected_count} 行消息")
    } else {
        "复制此行消息".to_owned()
    };
    if bulk_copy_button(ctx_ui, "log-selected-message", message_label, target_count) {
        let text = if selected_count > 0 {
            build_selected_log_message_text(rows, selected_indices)
        } else {
            hovered_row.as_ref().map(|(_, message)| message.clone())
        };
        if let Some(text) = text {
            copy_text_with_feedback(ctx_ui, text, format!("已复制 {target_count} 行日志消息"));
        }
        ctx_ui.close();
    }
    if target_count > 0 {
        ctx_ui.separator();
    }

    show_all_log_rows_menu_items(ctx_ui, rows);
}

/// 「全部可见」的复制项：整行文本、CSV 与 JSONL。
fn show_all_log_rows_menu_items(ctx_ui: &mut egui::Ui, rows: &VecDeque<LogEntry>) {
    if bulk_copy_button(
        ctx_ui,
        "log-all-content",
        format!("复制全部可见内容（{} 行）", rows.len()),
        rows.len(),
    ) {
        let combined_text = build_log_all_visible_text(rows);
        copy_text_with_feedback(
            ctx_ui,
            combined_text,
            format!("已复制全部可见日志（{} 行）", rows.len()),
        );
        ctx_ui.close();
    }

    if bulk_copy_button(ctx_ui, "log-all-csv", "复制全部可见为 CSV", rows.len()) {
        let csv = build_log_all_visible_csv(rows);
        copy_text_with_feedback(ctx_ui, csv, format!("已复制日志 CSV（{} 行）", rows.len()));
        ctx_ui.close();
    }

    if bulk_copy_button(ctx_ui, "log-all-jsonl", "复制全部可见为 JSONL", rows.len()) {
        let jsonl = build_log_all_visible_jsonl(rows);
        copy_text_with_feedback(
            ctx_ui,
            jsonl,
            format!("已复制日志 JSONL（{} 行）", rows.len()),
        );
        ctx_ui.close();
    }
}

/// 全部可见行的整行文本（含时间、级别和来源），用于「复制全部可见内容」。
fn build_log_all_visible_text(rows: &VecDeque<LogEntry>) -> String {
    rows.iter()
        .map(log_display_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// 全部可见行的剪贴板 CSV，用于「复制全部可见为 CSV」。
fn build_log_all_visible_csv(rows: &VecDeque<LogEntry>) -> String {
    let mut csv = String::from("time,level,source,message\n");
    for entry in rows {
        // 与导出文件的 CSV 唯一差别：把消息里的换行压成空格，保证一行一条记录。
        csv.push_str(
            &[
                csv_cell(&entry.timestamp_label),
                csv_cell(entry.level.as_str()),
                csv_cell(&entry.source),
                csv_cell(&entry.message.replace('\n', " ")),
            ]
            .join(","),
        );
        csv.push('\n');
    }
    csv
}

/// 全部可见行的剪贴板 JSONL（每行一条紧凑记录），用于「复制全部可见为 JSONL」。
fn build_log_all_visible_jsonl(rows: &VecDeque<LogEntry>) -> String {
    let mut jsonl = String::new();
    for entry in rows {
        if let Ok(line) = serde_json::to_string(&log_json_value(entry)) {
            jsonl.push_str(&line);
            jsonl.push('\n');
        }
    }
    jsonl
}

/// 构造选中日志行的完整文本（含时间、级别和来源）。
fn build_selected_log_full_text(
    rows: &VecDeque<LogEntry>,
    selected_indices: &[usize],
) -> Option<String> {
    if selected_indices.is_empty() {
        return None;
    }
    let full: String = selected_indices
        .iter()
        .map(|&index| &rows[index])
        .map(log_display_line)
        .collect::<Vec<_>>()
        .join("\n");
    Some(full)
}

/// 构造选中日志行的纯消息文本。
fn build_selected_log_message_text(
    rows: &VecDeque<LogEntry>,
    selected_indices: &[usize],
) -> Option<String> {
    if selected_indices.is_empty() {
        return None;
    }
    Some(
        selected_indices
            .iter()
            .map(|&index| &rows[index])
            .map(|entry| entry.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
