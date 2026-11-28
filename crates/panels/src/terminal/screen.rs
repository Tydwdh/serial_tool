//! 接收区面板的帧编排：工具栏、搜索栏、行视图调用与跳转高亮生命周期。

use super::*;

/// 终端面板的每帧入口；父模块的 `TerminalPanel::ui` 只委托到这里。
pub(super) fn terminal_ui(panel: &mut TerminalPanel, ui: &mut egui::Ui) {
    let scroll_key = "terminal-all".to_owned();
    // 仅当指针位于本面板内时，滚轮向下才触发强制滚到底；
    // 否则全局 smooth_scroll_delta 会误捕获其它区域的滚轮事件。
    let panel_rect = ui.max_rect();
    let panel_clicked = ui.input(|input| {
        let pointer = &input.pointer;
        (pointer.button_pressed(egui::PointerButton::Primary)
            || pointer.button_pressed(egui::PointerButton::Secondary))
            && pointer
                .hover_pos()
                .is_some_and(|position| panel_rect.contains(position))
    });
    if panel_clicked {
        claim_copy_focus(ui, COPY_OWNER);
    }
    let pointer_inside = ui
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| panel_rect.contains(pos));
    // ScrollArea 会消费并清空 smooth_scroll_delta，必须在渲染前保存。
    let scroll_delta_y = if pointer_inside {
        ui.input(|input| input.smooth_scroll_delta.y)
    } else {
        0.0
    };
    let wheel_moves_towards_bottom =
        pointer_inside && crate::scroll_delta_moves_towards_bottom(scroll_delta_y);
    let mut force_scroll_to_bottom = panel.auto_scroll.take_pending(&scroll_key);

    render_toolbars(panel, ui, &mut force_scroll_to_bottom);
    force_scroll_to_bottom |= panel.auto_scroll.enabled && wheel_moves_towards_bottom;
    ui.separator();

    let render_outcome = render_panel_rows(
        panel,
        ui,
        &scroll_key,
        scroll_delta_y,
        force_scroll_to_bottom,
    );
    panel.apply_render_outcome(&scroll_key, render_outcome, scroll_delta_y, ui);

    // 高亮超时清理
    if let Some((_, start)) = panel.navigate_highlight {
        let now = ui.ctx().input(|i| i.time);
        if now - start >= NAV_HIGHLIGHT_DURATION {
            panel.navigate_highlight = None;
        }
    }
}

/// 两行工具栏：显示/HEX/原始、导出、清空，以及搜索与筛选状态。
fn render_toolbars(panel: &mut TerminalPanel, ui: &mut egui::Ui, force: &mut bool) {
    design::toolbar(ui, |ui| {
        design::segmented_toggle(ui, &mut panel.show_rx, "RX", "RX");
        design::segmented_toggle(ui, &mut panel.show_tx, "TX", "TX");
        design::segmented_toggle(ui, &mut panel.show_hex, "HEX", "HEX");
        design::segmented_toggle(ui, &mut panel.show_raw, "原始", "原始");

        *force |= panel.auto_scroll.button(ui);

        ui.menu_button(design::icon_text(ICON_DOWNLOAD, "导出"), |ui| {
            for (label, format) in [
                ("导出 TXT 纯文本…", TerminalExportFormat::Txt),
                ("导出 CSV…", TerminalExportFormat::Csv),
                ("导出 JSON…", TerminalExportFormat::Json),
            ] {
                if ui.button(label).clicked() {
                    panel.export_request = Some(format);
                    ui.close();
                }
            }
        });

        // 清空：两步确认，避免误触丢失刚出现的故障数据。
        // 确认态只把标签从「清空」换成等宽的「确认」，不再插入额外的「取消」
        // 按钮——否则工具栏会变宽，窄面板下整组确认控件会被折到下一行。
        // 取消交给 3 秒超时 / Esc / 点击别处（见 design::confirm_click）。
        let clear_armed = design::confirm_armed(ui, CLEAR_CONFIRM_ID);
        let clear_label = if clear_armed { "确认" } else { "清空" };
        let clear_kind = if clear_armed {
            ButtonKind::Danger
        } else {
            ButtonKind::Ghost
        };
        let clear_response = design::button(ui, ICON_DELETE_SWEEP, clear_label, clear_kind);
        let clear_clicked = clear_response.clicked();
        if clear_armed {
            clear_response.on_hover_text("再次点击清空，3 秒内有效（Esc 或点击别处取消）");
        }
        if design::confirm_click(ui, CLEAR_CONFIRM_ID, clear_clicked) {
            panel.clear();
        }
    });

    design::toolbar(ui, |ui| {
        ui.label(design::icon_only(
            ICON_SEARCH,
            theme::text_secondary(),
            17.0,
        ));
        panel.search.toolbar(
            ui,
            140.0,
            "文本 / HEX",
            "区分大小写（HEX 为大写，默认不区分）",
        );

        if design::button(ui, ICON_FILTER_ALT_OFF, "清除筛选", ButtonKind::Ghost).clicked() {
            panel.search.clear();
            panel.port_filter = None;
        }

        let selected_count = panel.selection.selected_count();
        if selected_count > 0 {
            ui.separator();
            ui.label(
                RichText::new(format!("已选 {selected_count} 行"))
                    .color(theme::cyan())
                    .strong(),
            );
        }
    });
}

/// 同步可见行并渲染行视图；返回本帧的滚动几何与双击跳转目标。
fn render_panel_rows(
    panel: &mut TerminalPanel,
    ui: &mut egui::Ui,
    scroll_key: &str,
    scroll_delta_y: f32,
    force_scroll_to_bottom: bool,
) -> RenderOutcome {
    // 跳转到目标 entry 的 row 索引（用于"搜索时双击 → 跳转上下文"）
    let mut scroll_to_row: Option<usize> = None;

    // 双击搜索结果 → 下一帧清除搜索、关闭自动追踪、显示全部、跳转到对应行
    if panel.pending_navigate_to_id.is_some() && panel.search.is_active() {
        panel.search.clear();
        panel.port_filter = None;
        panel.auto_scroll.enabled = false;
    }

    // Store 已经按全局稳定 ID 排序，这里只做当前视图的筛选。
    let filter = panel.current_view_filter();
    let visible_ids_update = panel.view_index.sync(&panel.store, filter);
    let visible_ids = &panel.view_index.visible_ids;

    // 获取下帧跳转目标的 row 索引；实际行内容由视口渲染阶段按需构造。
    if let Some(target_id) = panel.pending_navigate_to_id.take() {
        scroll_to_row = visible_ids.iter().position(|id| *id == target_id);
        // 跳转生效：设置目标行高亮（起始时间用 egui 时钟）。
        panel.navigate_highlight = Some((target_id, ui.ctx().input(|i| i.time)));
    }

    let scroll_height = ui.available_height().max(40.0);
    // 空状态引导：从未收到任何数据 vs 有数据但被筛选/搜索过滤光。
    let (empty_title, empty_hint) = if panel.store.is_empty() {
        ("暂无数据", "选择并打开串口后开始接收")
    } else {
        ("无匹配数据", "试着清除筛选或搜索条件")
    };
    let inputs = RowsViewInputs {
        scroll_key,
        height: scroll_height,
        visible_ids_update,
        scroll_to_row,
        show_hex: panel.show_hex,
        show_raw: panel.show_raw,
        stick_to_bottom: panel.auto_scroll.enabled,
        force_scroll_to_bottom,
        wheel_scroll_delta_y: scroll_delta_y,
        font_size: panel.font_size,
        port_aliases: &panel.port_aliases,
        empty_title,
        empty_hint,
        navigate_highlight: panel.navigate_highlight,
    };
    render_rows_view(
        ui,
        &panel.store,
        visible_ids,
        &inputs,
        &mut panel.selection,
        &mut panel.text_selection_rows,
        &mut panel.virtual_rows,
    )
}
