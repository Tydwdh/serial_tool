//! 发送历史弹层的内容：标题、过滤框、定高手绘行与两步「清空全部」。
//!
//! 行是**手绘**的（`allocate_exact_size` + 截断 galley），不用 `ui.button`：按钮宽度按内容
//! 撑开、行高随字体浮动，长中文条目会把弹层拉成一格一格的空白，删除按钮还会越往下越靠右。

use egui::Ui;
use egui_material_icons::icons::{ICON_DELETE, ICON_DELETE_SWEEP};

use super::{CLEAR_SEND_HISTORY_CONFIRM_ID, SendView};
use crate::{design, search, theme};

const DELETE_WIDTH: f32 = 28.0;
const ROW_MIN_HEIGHT: f32 = 28.0;
const LIST_MAX_HEIGHT: f32 = 320.0;

pub(super) fn header(ui: &mut Ui, count: usize) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("发送历史")
                .strong()
                .color(theme::text_white()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("{count} 条"))
                    .small()
                    .color(theme::text_dimmed()),
            );
        });
    });
}

pub(super) fn search_field(ui: &mut Ui, query: &mut String) {
    let hint = search::SearchQuery::hover_hint(
        search::SearchQuery::new(query, false).used_invalid_regex_fallback(),
    );
    let response = ui
        .add(
            egui::TextEdit::singleline(query)
                .hint_text("过滤历史")
                .desired_width(f32::INFINITY),
        )
        .on_hover_text(hint);
    if !response.has_focus() {
        response.request_focus();
    }
}

/// 过滤走共用 SearchQuery：与其它搜索入口一样认 `re:`。
pub(super) fn filtered_entries(view: &SendView<'_>) -> Vec<String> {
    let query = search::SearchQuery::new(view.history_search, false);
    view.history
        .iter()
        .filter(|item| query.is_empty() || query.matches(item))
        .take(view.max_history)
        .cloned()
        .collect()
}

pub(super) fn empty_state(ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(12.0);
        ui.label(egui::RichText::new("无匹配项").color(theme::text_dimmed()));
        ui.add_space(12.0);
    });
}

/// 列宽在循环外取一次 —— 循环内 available_width 会随 min_rect 增长而变大，
/// 删除按钮就会越往下越靠右。
struct RowMetrics {
    column_width: f32,
    text_width: f32,
    galley_width: f32,
    font_id: egui::FontId,
}

impl RowMetrics {
    fn new(ui: &Ui) -> Self {
        let column_width = ui.available_width();
        let text_width = (column_width - DELETE_WIDTH).max(60.0);
        let galley_width = (text_width - 16.0).max(20.0);
        // 条目用不小于 15px 的正文，历史里多为命令原文，太小难读。
        let body_size = ui
            .style()
            .text_styles
            .get(&egui::TextStyle::Body)
            .map_or(15.0, |body| body.size.max(15.0));
        Self {
            column_width,
            text_width,
            galley_width,
            font_id: egui::FontId::proportional(body_size),
        }
    }
}

pub(super) fn entry_list(ui: &mut Ui, view: &mut SendView<'_>, entries: &[String]) {
    egui::ScrollArea::vertical()
        .max_height(LIST_MAX_HEIGHT)
        .show(ui, |ui| {
            // item_spacing.y = 0：分隔线要贴在下一行顶边，否则它会悬在两行的
            // 缝隙里，视觉上错位。
            ui.spacing_mut().item_spacing.y = 0.0;
            let metrics = RowMetrics::new(ui);
            let count = entries.len();
            for (index, item) in entries.iter().enumerate() {
                entry_row(ui, view, item, index, count, &metrics);
            }
        });
}

fn entry_row(
    ui: &mut Ui,
    view: &mut SendView<'_>,
    item: &str,
    index: usize,
    count: usize,
    metrics: &RowMetrics,
) {
    // 按 \n 拆段，每段独立按列宽排版（Truncate 只丢弃溢出的字形，egui 不补
    // 省略号），再垂直拼接。
    let segments: Vec<std::sync::Arc<egui::Galley>> = item
        .split('\n')
        .map(|segment| {
            egui::WidgetText::from(segment)
                .color(theme::text_primary())
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    metrics.galley_width,
                    metrics.font_id.clone(),
                )
        })
        .collect();
    let text_height: f32 = segments.iter().map(|galley| galley.size().y).sum();
    let row_height = ROW_MIN_HEIGHT.max(text_height + 8.0);

    let row = ui.allocate_ui_with_layout(
        egui::vec2(metrics.column_width, row_height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            paint_row_body(ui, view, item, row_height, &segments, metrics, text_height);
        },
    );

    if index + 1 < count {
        let rect = row.response.rect;
        ui.painter().line_segment(
            [
                egui::pos2(rect.left() + 4.0, rect.bottom()),
                egui::pos2(rect.right() - 4.0, rect.bottom()),
            ],
            egui::Stroke::new(1.0, theme::border()),
        );
    }
}

fn paint_row_body(
    ui: &mut Ui,
    view: &mut SendView<'_>,
    item: &str,
    row_height: f32,
    segments: &[std::sync::Arc<egui::Galley>],
    metrics: &RowMetrics,
    text_height: f32,
) {
    let (_, text_response) = ui.allocate_exact_size(
        egui::vec2(metrics.text_width, row_height),
        egui::Sense::click(),
    );
    let text_rect = text_response.rect;
    if text_response.hovered() {
        ui.painter().rect_filled(text_rect, 3.0, theme::bg_hover());
    }
    let mut y = text_rect.center().y - text_height / 2.0;
    for galley in segments {
        ui.painter().galley(
            egui::pos2(text_rect.left() + 8.0, y),
            galley.clone(),
            theme::text_primary(),
        );
        y += galley.size().y;
    }
    if text_response.clicked() {
        *view.input = item.to_owned();
        *view.history_index = None;
        ui.close();
    }
    text_response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("点击填入发送框");

    paint_delete_button(ui, view, item, row_height);
}

fn paint_delete_button(ui: &mut Ui, view: &mut SendView<'_>, item: &str, row_height: f32) {
    let (_, delete_response) =
        ui.allocate_exact_size(egui::vec2(DELETE_WIDTH, row_height), egui::Sense::click());
    let delete_rect = delete_response.rect;
    if delete_response.hovered() {
        ui.painter()
            .rect_filled(delete_rect, 3.0, theme::bg_hover());
    }
    ui.painter().text(
        delete_rect.center(),
        egui::Align2::CENTER_CENTER,
        ICON_DELETE.codepoint,
        egui::FontId::new(17.0, ICON_DELETE.font_family()),
        if delete_response.hovered() {
            theme::text_primary()
        } else {
            theme::text_secondary()
        },
    );
    if delete_response.clicked() {
        let removed = item.to_owned();
        // `view.history` 是 `&mut Vec<String>`；retain 只按文本比较，删掉全部同文条目
        // 与旧行为一致（历史本身按 `record_history` 去重，不会有重复）。
        view.history.retain(|history_item| *history_item != removed);
    }
    delete_response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("删除该条");
}

pub(super) fn clear_footer(ui: &mut Ui, view: &mut SendView<'_>) {
    // 两步确认：清空全部历史不可撤销，与终端/日志的「清空」同一份规则。
    let armed = design::confirm_armed(ui, CLEAR_SEND_HISTORY_CONFIRM_ID);
    let label = if armed {
        "确认清空"
    } else {
        "清空全部"
    };
    let response = design::button(ui, ICON_DELETE_SWEEP, label, design::ButtonKind::Danger);
    let clicked = response.clicked();
    if armed {
        response.on_hover_text("再次点击清空全部历史，3 秒内有效（Esc 或点击别处取消）");
    } else {
        response.on_hover_text("删除所有历史记录");
    }
    if design::confirm_click(ui, CLEAR_SEND_HISTORY_CONFIRM_ID, clicked) {
        view.history.clear();
        view.history_search.clear();
        ui.close();
    }
}
