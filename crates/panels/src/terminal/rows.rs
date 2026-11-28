//! 接收区行视图的交互收尾：行高补测、选择滚动、点击解析、复制菜单与顶层渲染入口。

use super::*;

/// 行高变化后重新测出的内容总高度（真实 galley 高度在本帧布局后才可得）。
fn finish_rows_measurement(
    ui: &mut egui::Ui,
    virtual_rows: &VirtualRowIndex,
    total_height: f32,
    row_heights_changed: bool,
) -> f32 {
    if row_heights_changed {
        // 真实 galley 高度会在本帧布局后才可得；下一帧需要重新分配
        // ScrollArea 内容高度并重新计算视口范围。
        ui.ctx().request_repaint();
    }
    let actual_total = virtual_rows.total_height().round();
    if actual_total > total_height + 0.5 {
        ui.allocate_space(egui::vec2(0.0, actual_total - total_height));
    }
    actual_total
}

/// 拖选期间的滚动补偿：指针贴边自动滚动 + 被 ScrollArea 吞掉的滚轮量。
fn apply_selection_scroll(
    ui: &mut egui::Ui,
    rects: &RowsRects,
    interaction: &RowsInteraction,
    selection: &RowSelection,
    wheel_scroll_delta_y: f32,
) {
    let (viewport_rect, data_rect) = (rects.viewport_rect, rects.data_rect);
    let text_drag_response = &interaction.text_drag_response;
    let mut scroll_delta = interaction.scroll_delta;
    let text_selection_dragging = text_drag_response
        .as_ref()
        .is_some_and(|response| response.dragged_by(egui::PointerButton::Primary));
    if text_selection_dragging
        && let Some(pointer_y) = ui.input(|input| input.pointer.hover_pos().map(|pos| pos.y))
    {
        scroll_delta += edge_scroll_delta(pointer_y, viewport_rect.intersect(data_rect));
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

/// 本帧落在行上的点击结果：冻结的右键行与双击要跳转到的行 id。
struct RowClickTargets {
    frozen_row_idx: Option<usize>,
    navigate_id: Option<u64>,
}

/// 解析悬停 / 点击行：右键落到未选中行时单选它，双击任意位置则进入上下文跳转。
fn resolve_row_click_targets(
    ui: &egui::Ui,
    hl: &mut RowHighlight,
    interaction: &RowsInteraction,
    rects: &RowsRects,
    scroll_key: &str,
    row_ids: &[u64],
    selection: &mut RowSelection,
) -> RowClickTargets {
    let ctx_response = &interaction.ctx_response;
    let full_rect = rects.full_rect;
    let mut navigate_id: Option<u64> = None;
    let frozen_row_idx = hl.resolve_click(
        ui,
        ctx_response,
        ui.make_persistent_id(("term-frozen-row", scroll_key)),
    );
    if ctx_response.clicked_by(egui::PointerButton::Secondary)
        && let Some(index) = frozen_row_idx
        && !selection.is_selected(index)
    {
        selection.select_only(index);
    }
    // 双击任意位置（文字或空白）→ 离开搜索进入上下文：设置导航目标让下帧跳转。
    // 用全局 button_double_clicked + 整行 rect 命中，不再依赖只覆盖文本列的 ctx_response。
    let double_clicked = ui.input(|i| {
        i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
    }) && ui.rect_contains_pointer(full_rect);
    if double_clicked
        && let Some(idx) = frozen_row_idx.or_else(|| hl.hover_index(ui))
        && let Some(row_id) = row_ids.get(idx)
    {
        navigate_id = Some(*row_id);
    }
    RowClickTargets {
        frozen_row_idx,
        navigate_id,
    }
}

/// 菜单与悬停作用到的行：返回（整行文本，正文列文本）。
fn hovered_row_texts(
    store: &TerminalStore,
    row_ids: &[u64],
    row_idx: Option<usize>,
    measure: &RowMeasure,
) -> Option<(String, String)> {
    let (show_hex, show_raw) = (measure.show_hex, measure.show_raw);
    row_idx.and_then(|idx| {
        row_ids
            .get(idx)
            .and_then(|id| store.get(*id))
            .map(VisibleRow::from_item)
            .map(|row| {
                (
                    visible_row_full_line(&row, show_hex, show_raw),
                    visible_row_content(&row, show_hex, show_raw),
                )
            })
    })
}

/// 键盘路径：Ctrl+A 整行全选、Ctrl+C 复制选中行或对已生效的字符选区补提示。
fn handle_row_copy_shortcuts(
    ui: &egui::Ui,
    store: &TerminalStore,
    row_ids: &[u64],
    selected_indices: &[usize],
    measure: &RowMeasure,
    selection: &mut RowSelection,
) {
    let (show_hex, show_raw) = (measure.show_hex, measure.show_raw);
    // Ctrl+A 全选：无 TextEdit 聚焦时选中所有可见行。
    // 用 consume_key 消费事件，阻止 egui 的 LabelSelectionState 再对当前 galley
    // 做字符级 Ctrl+A 全选（会与整行多选冲突）。
    if owns_copy_focus(ui, COPY_OWNER)
        && !ui.ctx().text_edit_focused()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::A))
    {
        selection.select_all();
    }

    // Ctrl+C 复制选中行：终端有选中、收到 Event::Copy、且无 TextEdit 聚焦时触发。
    // 复制 full（含时间戳/端口/方向前缀），与右键菜单"复制选中行"一致。
    // egui 0.35 把 Ctrl+C 转成 Event::Copy 事件（而非 Event::Key{C}），
    // 用 text_edit_focused 判断 TextEdit 聚焦（egui_wants_keyboard_input 过于宽泛，
    // 任何控件聚焦都返回 true）。
    let copy_requested = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
    if !selected_indices.is_empty()
        && copy_requested
        && owns_copy_focus(ui, COPY_OWNER)
        && !ui.ctx().text_edit_focused()
        && let Some(full) = build_selected_full_text(
            &visible_rows_for_indices(store, row_ids, selected_indices),
            show_hex,
            show_raw,
        )
    {
        copy_text_with_feedback(
            ui,
            full,
            format!("已复制 {} 行（含时间、端口和方向）", selected_indices.len()),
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

/// 右键菜单的「复制选中 / 悬停行」两项：含元数据与仅数据。
fn show_selected_rows_menu_items(
    ctx_ui: &mut egui::Ui,
    store: &TerminalStore,
    row_ids: &[u64],
    selected_indices: &[usize],
    hovered_row: &Option<(String, String)>,
    measure: &RowMeasure,
) {
    let (show_hex, show_raw) = (measure.show_hex, measure.show_raw);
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
    if bulk_copy_button(ctx_ui, "terminal-selected-full", full_label, target_count) {
        let text = if selected_count > 0 {
            build_selected_full_text(
                &visible_rows_for_indices(store, row_ids, selected_indices),
                show_hex,
                show_raw,
            )
        } else {
            hovered_row.as_ref().map(|(full, _)| full.clone())
        };
        if let Some(text) = text {
            copy_text_with_feedback(
                ctx_ui,
                text,
                format!("已复制 {target_count} 行（含时间、端口和方向）"),
            );
        }
        ctx_ui.close();
    }

    let data_label = if selected_count > 0 {
        format!("复制选中 {selected_count} 行数据")
    } else {
        "复制此行数据".to_owned()
    };
    if bulk_copy_button(ctx_ui, "terminal-selected-data", data_label, target_count) {
        let text = if selected_count > 0 {
            build_selected_data_text(
                &visible_rows_for_indices(store, row_ids, selected_indices),
                show_hex,
                show_raw,
            )
        } else {
            hovered_row.as_ref().map(|(_, data)| data.clone())
        };
        if let Some(text) = text {
            copy_text_with_feedback(ctx_ui, text, format!("已复制 {target_count} 行数据"));
        }
        ctx_ui.close();
    }
    if target_count > 0 {
        ctx_ui.separator();
    }
}

/// 右键菜单的「复制全部可见」三项：内容 / CSV / JSONL。
fn show_all_rows_menu_items(
    ctx_ui: &mut egui::Ui,
    store: &TerminalStore,
    row_ids: &[u64],
    measure: &RowMeasure,
) {
    let (show_hex, show_raw) = (measure.show_hex, measure.show_raw);
    if bulk_copy_button(
        ctx_ui,
        "terminal-all-content",
        format!("复制全部可见内容（{} 行）", row_ids.len()),
        row_ids.len(),
    ) {
        let rows = visible_rows_for_ids(store, row_ids);
        let combined_text: String = rows
            .iter()
            .map(|row| visible_row_content(row, show_hex, show_raw))
            .collect::<Vec<_>>()
            .join("\n");
        copy_text_with_feedback(
            ctx_ui,
            combined_text,
            format!("已复制全部可见内容（{} 行）", row_ids.len()),
        );
        ctx_ui.close();
    }

    if bulk_copy_button(
        ctx_ui,
        "terminal-all-csv",
        "复制全部可见为 CSV",
        row_ids.len(),
    ) {
        let csv = build_csv(&visible_rows_for_ids(store, row_ids), show_hex, show_raw);
        copy_text_with_feedback(ctx_ui, csv, format!("已复制 CSV（{} 行）", row_ids.len()));
        ctx_ui.close();
    }

    if bulk_copy_button(
        ctx_ui,
        "terminal-all-jsonl",
        "复制全部可见为 JSONL",
        row_ids.len(),
    ) {
        let jsonl = build_jsonl(&visible_rows_for_ids(store, row_ids), show_hex);
        copy_text_with_feedback(
            ctx_ui,
            jsonl,
            format!("已复制 JSONL（{} 行）", row_ids.len()),
        );
        ctx_ui.close();
    }
}

/// 一帧内渲染入口的可变状态；拆成结构体避免顶层函数参数超过 lint 阈值。
struct RowsState<'a> {
    selection: &'a mut RowSelection,
    text_selection_rows: &'a mut TextSelectionRows,
    virtual_rows: &'a mut VirtualRowIndex,
}

/// 字体与列宽在一次帧内算好后复用。
struct RowStyle {
    font_id: egui::FontId,
    row_height: f32,
    columns: RowColumns,
}

/// 本帧的只读几何：行来源、输入与已算好的列/度量。
struct RowsCtx<'a, 'b> {
    store: &'a TerminalStore,
    row_ids: &'a [u64],
    inputs: &'a RowsViewInputs<'b>,
    rects: RowsRects,
    measure: RowMeasure,
    columns: RowColumns,
}

/// 渲染接收区行视图。时间 / 端口 / 方向三列固定显示，只有内容列随 `show_hex` / `show_raw` 切换。
pub(super) fn render_rows_view(
    ui: &mut egui::Ui,
    store: &TerminalStore,
    row_ids: &[u64],
    inputs: &RowsViewInputs<'_>,
    selection: &mut RowSelection,
    text_selection_rows: &mut TextSelectionRows,
    virtual_rows: &mut VirtualRowIndex,
) -> RenderOutcome {
    let font_id = egui::FontId::new(inputs.font_size, egui::FontFamily::Monospace);
    let row_height = ui.fonts_mut(|f| f.row_height(&font_id));
    if inputs.visible_ids_update.changed {
        selection.sync_rows(row_ids.iter().copied());
    }

    // 列宽随字体大小缩放（基准 13px）
    let style = RowStyle {
        font_id,
        row_height,
        columns: scaled_row_columns(inputs.font_size),
    };

    if row_ids.is_empty() {
        virtual_rows.clear();
        return render_empty_rows_view(ui, inputs);
    }

    let mut navigate_id: Option<u64> = None;
    let mut measured_content_height: Option<f32> = None;
    let mut state = RowsState {
        selection,
        text_selection_rows,
        virtual_rows,
    };

    let scroll_output = ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .auto_shrink([false, false])
        .stick_to_bottom(inputs.stick_to_bottom)
        .id_salt((inputs.scroll_key, "v2"))
        .show(ui, |ui| {
            let (navigate, measured) =
                render_rows_contents(ui, store, row_ids, inputs, &mut state, &style);
            navigate_id = navigate;
            measured_content_height = measured;
        });

    RenderOutcome {
        inner_rect: scroll_output.inner_rect,
        content_height: measured_content_height.unwrap_or(scroll_output.content_size.y),
        offset_y: scroll_output.state.offset.y,
        pending_navigate_to_id: navigate_id,
    }
}

/// ScrollArea 的内容：算几何、逐行绘制，再统一收尾交互。
fn render_rows_contents(
    ui: &mut egui::Ui,
    store: &TerminalStore,
    row_ids: &[u64],
    inputs: &RowsViewInputs<'_>,
    state: &mut RowsState<'_>,
    style: &RowStyle,
) -> (Option<u64>, Option<f32>) {
    let full_width = ui.available_width().max(0.0);
    let widths = terminal_table_widths(full_width, style.columns.label_width, inputs.show_hex);
    let measure = measure_rows(ui, &widths, &style.font_id, style.row_height, inputs);
    let total_height = sync_rows_virtual_index(
        ui,
        state.virtual_rows,
        row_ids,
        inputs.visible_ids_update,
        measure.layout_key,
        style.row_height,
    );
    let rects = allocate_rows_rects(ui, &widths, full_width, total_height, inputs);
    let label_rect = rects.label_rect;
    let ctx = RowsCtx {
        store,
        row_ids,
        inputs,
        rects,
        measure,
        columns: style.columns,
    };

    // 逐行几何状态：记录每行的 y 与高度，供 hover / 框选命中判定
    let mut hl = RowHighlight::new(ui, inputs.scroll_key);
    let render_range = rows_render_range(
        state.virtual_rows,
        row_ids,
        &ctx.rects,
        style.row_height,
        state.text_selection_rows,
    );
    for row_idx in render_range.clone() {
        hl.record_row_at(
            row_idx,
            label_rect.top() + state.virtual_rows.row_top(row_idx),
            state.virtual_rows.height(row_idx),
        );
    }

    let mut interaction = begin_rows_interaction(
        ui,
        inputs.scroll_key,
        &hl,
        row_ids,
        &ctx.rects,
        state.selection,
        state.text_selection_rows,
    );
    let row_heights_changed = paint_rows(ui, &ctx, state, &hl, &mut interaction, render_range);
    finish_rows(
        ui,
        &ctx,
        state,
        &mut hl,
        &interaction,
        total_height,
        row_heights_changed,
    )
}

/// 绘制本帧的行范围；返回是否有行高变化。
fn paint_rows(
    ui: &mut egui::Ui,
    ctx: &RowsCtx<'_, '_>,
    state: &mut RowsState<'_>,
    hl: &RowHighlight,
    interaction: &mut RowsInteraction,
    render_range: std::ops::Range<usize>,
) -> bool {
    let mut row_heights_changed = false;
    for row_idx in render_range {
        let Some(row) = ctx
            .row_ids
            .get(row_idx)
            .and_then(|id| ctx.store.get(*id))
            .map(VisibleRow::from_item)
        else {
            continue;
        };
        let current_y = ctx.rects.label_rect.top() + state.virtual_rows.row_top(row_idx);
        let rendered = build_row_galleys(ui, &row, current_y, &ctx.measure);
        row_heights_changed |= state
            .virtual_rows
            .set_height(row_idx, rendered.entry_height);
        paint_row_hover_and_selection(ui, hl, state.selection, &ctx.rects, &rendered, row_idx);
        paint_navigate_highlight(
            ui,
            &ctx.rects,
            &rendered,
            &row,
            ctx.inputs.navigate_highlight,
        );
        paint_row_labels(
            ui,
            &row,
            &ctx.rects,
            &ctx.columns,
            &ctx.measure,
            &rendered,
            ctx.inputs.port_aliases,
        );
        // --- 可选择的正文内容（HEX / 原始 / 显示文本） ---
        if ctx.measure.hex_width > 0.0 {
            let hit = row_text_hit(ui, &row, &rendered, &ctx.rects, &ctx.measure, interaction);
            handle_row_text_press(
                ui,
                &hit,
                row_idx,
                state.selection,
                state.text_selection_rows,
            );
            interaction.merge_text_response(&hit.response);
            paint_row_text(ui, &hit, &rendered, &ctx.measure, state.selection);
        }
        paint_row_preview(ui, &ctx.rects, &ctx.measure, &rendered);
    }
    row_heights_changed
}

/// 循环结束后的收尾：补测高度、滚动补偿、点击解析、复制快捷键与右键菜单。
fn finish_rows(
    ui: &mut egui::Ui,
    ctx: &RowsCtx<'_, '_>,
    state: &mut RowsState<'_>,
    hl: &mut RowHighlight,
    interaction: &RowsInteraction,
    total_height: f32,
    row_heights_changed: bool,
) -> (Option<u64>, Option<f32>) {
    let measured =
        finish_rows_measurement(ui, state.virtual_rows, total_height, row_heights_changed);
    apply_selection_scroll(
        ui,
        &ctx.rects,
        interaction,
        state.selection,
        ctx.inputs.wheel_scroll_delta_y,
    );
    let click = resolve_row_click_targets(
        ui,
        hl,
        interaction,
        &ctx.rects,
        ctx.inputs.scroll_key,
        ctx.row_ids,
        state.selection,
    );

    // 跳转到目标行（搜索时双击 → 离开搜索进入上下文）
    if let Some(target_row) = ctx.inputs.scroll_to_row {
        let y_top = ctx.rects.label_rect.top() + state.virtual_rows.row_top(target_row);
        let target_rect = egui::Rect::from_min_size(egui::pos2(0.0, y_top), egui::vec2(1.0, 1.0));
        ui.scroll_to_rect(target_rect, Some(egui::Align::Center));
    }
    let ctx_response = &interaction.ctx_response;
    let menu_row_idx = if ctx_response.context_menu_opened()
        || ctx_response.clicked_by(egui::PointerButton::Secondary)
    {
        click.frozen_row_idx
    } else {
        hl.hover_index(ui)
    };
    let hovered_row = hovered_row_texts(ctx.store, ctx.row_ids, menu_row_idx, &ctx.measure);
    // 框选范围文本（移入 context_menu 闭包内按需构造，避免菜单未打开时每帧构造）
    let selected_indices: Vec<usize> = state.selection.selected_indices().collect();
    handle_row_copy_shortcuts(
        ui,
        ctx.store,
        ctx.row_ids,
        &selected_indices,
        &ctx.measure,
        state.selection,
    );

    ctx_response.context_menu(move |ctx_ui| {
        show_selected_rows_menu_items(
            ctx_ui,
            ctx.store,
            ctx.row_ids,
            &selected_indices,
            &hovered_row,
            &ctx.measure,
        );
        show_all_rows_menu_items(ctx_ui, ctx.store, ctx.row_ids, &ctx.measure);
    });

    design::scroll_to_bottom_if_requested(ui, ctx.inputs.force_scroll_to_bottom);
    (click.navigate_id, Some(measured))
}
