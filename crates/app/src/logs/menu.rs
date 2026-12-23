//! 日志区右键菜单：复制选中/悬停行与全部可见内容（TXT/CSV/JSONL）。

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, IntoElement, MouseButton, ParentElement, Pixels, Point, Role, Styled,
    anchored, deferred, div, point, prelude::*, px,
};
use tool_ui::theme::{BG_ELEVATED, BORDER, BORDER_SUBTLE, TEXT_FAINT, TEXT_PRIMARY};

use crate::WorkbenchApp;
use crate::app::helpers::level_label;
use crate::logs::state::LogRow;

#[derive(Clone, Copy, Debug)]
pub(crate) struct LogContextMenu {
    pub(crate) origin: Point<Pixels>,
    pub(crate) row_id: Option<u64>,
    pub(crate) opened_at: Instant,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum LogMenuAction {
    SelectedText,
    SelectedFull,
    SelectedData,
    AllContent,
    AllCsv,
    AllJsonl,
}

fn log_full_line(row: &LogRow) -> String {
    format!(
        "{} {} {} {}",
        row.timestamp,
        level_label(row.level),
        row.source,
        row.message
    )
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn logs_csv(rows: &[&LogRow]) -> String {
    let mut out = String::from("time,level,source,message\n");
    for row in rows {
        out.push_str(
            &[
                csv_cell(&row.timestamp),
                csv_cell(level_label(row.level)),
                csv_cell(&row.source),
                csv_cell(&row.message.replace('\n', " ")),
            ]
            .join(","),
        );
        out.push('\n');
    }
    out
}

fn logs_jsonl(rows: &[&LogRow]) -> String {
    let mut out = String::new();
    for row in rows {
        let value = serde_json::json!({
            "time": row.timestamp,
            "level": level_label(row.level),
            "source": row.source,
            "message": row.message,
        });
        if let Ok(line) = serde_json::to_string(&value) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

impl WorkbenchApp {
    pub(crate) fn logs_right_click_row(
        &mut self,
        row_id: u64,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let has_text_selection = self.logs.message_selection.points().is_some();
        if !has_text_selection && !self.logs.selection.is_selected(row_id) {
            self.logs.selection.select_only(row_id);
        }
        self.logs.ctx_menu = Some(LogContextMenu {
            origin: position,
            row_id: Some(row_id),
            opened_at: Instant::now(),
        });
        self.logs.source_menu = false;
        self.log_export_menu = false;
        cx.notify();
    }

    pub(crate) fn logs_right_click_blank(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.logs.ctx_menu = Some(LogContextMenu {
            origin: position,
            row_id: None,
            opened_at: Instant::now(),
        });
        self.logs.source_menu = false;
        self.log_export_menu = false;
        cx.notify();
    }

    fn logs_visible_rows(&self) -> Vec<&LogRow> {
        self.logs
            .visible
            .iter()
            .filter_map(|index| self.logs.rows.get(*index))
            .collect()
    }

    fn logs_target_rows(&self, menu: LogContextMenu) -> Vec<&LogRow> {
        if self.logs.selection.selected_count() > 0 {
            return self.logs_selected_rows();
        }
        menu.row_id
            .and_then(|row_id| self.logs.rows.iter().find(|row| row.id == row_id))
            .into_iter()
            .collect()
    }

    pub(crate) fn logs_menu_action(&mut self, action: LogMenuAction, cx: &mut Context<Self>) {
        if matches!(action, LogMenuAction::SelectedText) {
            if let Some(text) = self.logs_selected_message_text() {
                self.logs.message_selection.clear();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.logs.ctx_menu = None;
                self.status_message = "已复制所选文本".to_owned();
                cx.notify();
            }
            return;
        }
        let visible = self.logs_visible_rows();
        let target = self.logs_target_rows(self.logs.ctx_menu.unwrap_or(LogContextMenu {
            origin: point(px(0.), px(0.)),
            row_id: None,
            opened_at: Instant::now(),
        }));
        let visible_count = visible.len();
        let target_count = target.len();
        let (text, feedback) = match action {
            LogMenuAction::SelectedText => return,
            LogMenuAction::SelectedFull if target_count > 0 => (
                target
                    .iter()
                    .map(|row| log_full_line(row))
                    .collect::<Vec<_>>()
                    .join("\n"),
                format!("已复制 {target_count} 行日志（含时间、级别和来源）"),
            ),
            LogMenuAction::SelectedFull => return,
            LogMenuAction::SelectedData if target_count > 0 => (
                target
                    .iter()
                    .map(|row| row.message.clone())
                    .collect::<Vec<_>>()
                    .join("\n"),
                format!("已复制 {target_count} 行日志消息"),
            ),
            LogMenuAction::SelectedData => return,
            LogMenuAction::AllContent => (
                visible
                    .iter()
                    .map(|row| log_full_line(row))
                    .collect::<Vec<_>>()
                    .join("\n"),
                format!("已复制全部可见日志（{visible_count} 行）"),
            ),
            LogMenuAction::AllCsv => (
                logs_csv(&visible),
                format!("已复制日志 CSV（{visible_count} 行）"),
            ),
            LogMenuAction::AllJsonl => (
                logs_jsonl(&visible),
                format!("已复制日志 JSONL（{visible_count} 行）"),
            ),
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.logs.ctx_menu = None;
        self.status_message = feedback;
        cx.notify();
    }

    pub(crate) fn logs_context_menu_popover(
        &self,
        menu: LogContextMenu,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let position = point(menu.origin.x, menu.origin.y + px(2.));
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(6.))
                .child(self.logs_context_menu_card(menu, cx)),
        )
    }

    fn logs_context_menu_card(
        &self,
        menu: LogContextMenu,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let items = self.logs_context_menu_items(menu, cx);
        div()
            .id("log-context-menu")
            .occlude()
            .flex()
            .flex_col()
            .w(px(252.))
            .p(px(4.))
            .rounded(px(8.))
            .bg(tool_ui::theme::c(BG_ELEVATED))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(focus) = this.logs.focus.clone() {
                        window.focus(&focus, cx);
                    }
                    window.prevent_default();
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                let close = this
                    .logs
                    .ctx_menu
                    .as_ref()
                    .is_some_and(|menu| menu.opened_at.elapsed() >= Duration::from_millis(50));
                if close {
                    this.logs.ctx_menu = None;
                    cx.notify();
                }
            }))
            .children(items)
    }

    fn logs_selected_text_menu_items(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.logs.message_selection.points().is_none() {
            return Vec::new();
        }
        vec![
            self.logs_menu_item(
                "log-menu-copy-text",
                "复制所选文本",
                true,
                LogMenuAction::SelectedText,
                cx,
            ),
            div()
                .h(px(1.))
                .my(px(4.))
                .bg(tool_ui::theme::c(BORDER_SUBTLE))
                .into_any_element(),
        ]
    }

    fn logs_context_menu_items(
        &self,
        menu: LogContextMenu,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let selected_count = self.logs.selection.selected_count();
        let target_present = selected_count > 0 || menu.row_id.is_some();
        let visible_count = self.logs.visible.len();
        let (full_label, message_label) = if selected_count > 0 {
            (
                format!("复制选中 {selected_count} 行（含元数据）"),
                format!("复制选中 {selected_count} 行消息"),
            )
        } else {
            ("复制此行（含元数据）".to_owned(), "复制此行消息".to_owned())
        };
        let mut items = self.logs_selected_text_menu_items(cx);
        items.extend(
            [
                (
                    "log-menu-copy-full",
                    full_label,
                    LogMenuAction::SelectedFull,
                ),
                (
                    "log-menu-copy-message",
                    message_label,
                    LogMenuAction::SelectedData,
                ),
            ]
            .into_iter()
            .map(|(id, label, action)| self.logs_menu_item(id, &label, target_present, action, cx)),
        );
        let enabled = visible_count > 0;
        if target_present && enabled {
            items.push(
                div()
                    .h(px(1.))
                    .my(px(4.))
                    .bg(tool_ui::theme::c(BORDER_SUBTLE))
                    .into_any_element(),
            );
        }
        let all_labels = [
            (
                "log-menu-copy-all",
                format!("复制全部可见内容（{visible_count} 行）"),
                LogMenuAction::AllContent,
            ),
            (
                "log-menu-copy-csv",
                "复制全部可见为 CSV".to_owned(),
                LogMenuAction::AllCsv,
            ),
            (
                "log-menu-copy-jsonl",
                "复制全部可见为 JSONL".to_owned(),
                LogMenuAction::AllJsonl,
            ),
        ];
        items.extend(
            all_labels
                .into_iter()
                .map(|(id, label, action)| self.logs_menu_item(id, &label, enabled, action, cx)),
        );
        items
    }

    fn logs_menu_item(
        &self,
        id: &'static str,
        label: &str,
        enabled: bool,
        action: LogMenuAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut item = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.to_owned())
            .w_full()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(4.))
            .text_size(px(11.))
            .text_color(tool_ui::theme::c(if enabled {
                TEXT_PRIMARY
            } else {
                TEXT_FAINT
            }))
            .child(label.to_owned());
        if enabled {
            item = item
                .cursor_pointer()
                .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0D)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.logs_menu_action(action, cx);
                    this.restore_focus_before_pointer_down(window, cx);
                }));
        }
        item.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tool_core::LogLevel;

    fn row(id: u64, source: &str, message: &str) -> LogRow {
        LogRow {
            id,
            timestamp: "10:00:00.001".to_owned(),
            level: LogLevel::Warn,
            source: source.to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn csv_and_jsonl_escape_messages() {
        let rows = [row(1, "app", "a,b\nnext")];
        let refs: Vec<&LogRow> = rows.iter().collect();
        let csv = logs_csv(&refs);
        assert!(csv.starts_with("time,level,source,message\n"));
        assert!(csv.contains("\"WARN\""));
        assert!(csv.contains("\"app\""));
        assert!(csv.contains("\"a,b next\""));
        let jsonl = logs_jsonl(&refs);
        let value: serde_json::Value = serde_json::from_str(jsonl.trim()).expect("valid jsonl");
        assert_eq!(value["message"], "a,b\nnext");
        assert_eq!(value["level"], "WARN");
    }
}
