use super::*;

use std::collections::BTreeSet;

use gpui::{anchored, deferred, point};

const CLEAR_CONFIRM_WINDOW: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug)]
pub(crate) enum TerminalMenuAction {
    SelectedText,
    SelectedFull,
    SelectedData,
    AllContent,
    AllCsv,
    AllJsonl,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TerminalContextMenu {
    pub(crate) origin: Point<Pixels>,
    pub(crate) row_id: Option<u64>,
    pub(crate) opened_at: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct TerminalSelection {
    selected: BTreeSet<u64>,
    pub(crate) row_keys: Vec<u64>,
    anchor: Option<u64>,
    pointer_origin: Option<u64>,
    pub(crate) pointer_active: bool,
    dragging: bool,
    ctrl_shift_drag: bool,
}

impl TerminalSelection {
    pub(crate) fn sync_rows(&mut self, keys: Vec<u64>) {
        self.row_keys = keys;
        let visible: BTreeSet<u64> = self.row_keys.iter().copied().collect();
        self.selected.retain(|key| visible.contains(key));
        if self.anchor.is_some_and(|key| !visible.contains(&key)) {
            self.anchor = None;
        }
        if self
            .pointer_origin
            .is_some_and(|key| !visible.contains(&key))
        {
            self.pointer_origin = None;
            self.pointer_active = false;
            self.dragging = false;
        }
    }

    pub(crate) fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.pointer_origin = None;
        self.pointer_active = false;
        self.dragging = false;
    }

    pub(crate) fn select_all(&mut self) {
        self.selected = self.row_keys.iter().copied().collect();
        self.anchor = self.row_keys.last().copied();
    }

    pub(crate) fn select_only(&mut self, row_id: u64) {
        self.selected.clear();
        self.selected.insert(row_id);
        self.anchor = Some(row_id);
    }

    pub(crate) fn is_selected(&self, row_id: u64) -> bool {
        self.selected.contains(&row_id)
    }

    pub(crate) fn selected_count(&self) -> usize {
        self.row_keys
            .iter()
            .filter(|key| self.selected.contains(key))
            .count()
    }

    #[cfg(test)]
    pub(crate) fn selected_ids(&self) -> Vec<u64> {
        self.row_keys
            .iter()
            .copied()
            .filter(|key| self.selected.contains(key))
            .collect()
    }

    pub(crate) fn begin_pointer(&mut self, index: usize, ctrl: bool, shift: bool) {
        let Some(&key) = self.row_keys.get(index) else {
            return;
        };
        self.pointer_active = true;
        self.pointer_origin = Some(key);
        self.dragging = false;
        self.ctrl_shift_drag = ctrl && shift;
        if shift {
            let anchor_index = self
                .anchor
                .and_then(|anchor| self.index_of(anchor))
                .unwrap_or(index);
            if self.anchor.is_none() {
                self.anchor = Some(key);
            }
            if ctrl {
                self.add_range(anchor_index, index);
            } else {
                self.select_range(anchor_index, index);
            }
        } else if ctrl {
            if !self.selected.insert(key) {
                self.selected.remove(&key);
            }
            self.anchor = Some(key);
        } else {
            self.selected.clear();
            self.selected.insert(key);
            self.anchor = Some(key);
        }
    }

    pub(crate) fn drag_to(&mut self, index: usize) -> bool {
        let Some(origin) = self.pointer_origin else {
            return false;
        };
        let Some(origin_index) = self.index_of(origin) else {
            return false;
        };
        if index >= self.row_keys.len() || (!self.dragging && index == origin_index) {
            return false;
        }
        self.dragging = true;
        if self.ctrl_shift_drag {
            self.add_range(origin_index, index);
        } else {
            self.anchor = Some(origin);
            self.select_range(origin_index, index);
        }
        true
    }

    pub(crate) fn end_pointer(&mut self) {
        self.pointer_active = false;
        self.pointer_origin = None;
        self.dragging = false;
    }

    fn index_of(&self, key: u64) -> Option<usize> {
        self.row_keys.iter().position(|candidate| *candidate == key)
    }

    fn select_range(&mut self, first: usize, second: usize) {
        let (lo, hi) = (first.min(second), first.max(second));
        self.selected = self.row_keys[lo..=hi].iter().copied().collect();
    }

    fn add_range(&mut self, first: usize, second: usize) {
        let (lo, hi) = (first.min(second), first.max(second));
        for key in &self.row_keys[lo..=hi] {
            self.selected.insert(*key);
        }
    }
}

fn direction_ui_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Rx => "RX",
        Direction::Tx => "TX",
        Direction::Internal => "IN",
    }
}

fn direction_export_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Rx => "RX",
        Direction::Tx => "TX",
        Direction::Internal => "INTERNAL",
    }
}

pub(crate) fn terminal_content(row: &TermRow, mode: TerminalMode) -> String {
    mode.content(row).into_owned()
}

fn terminal_full_line(row: &TermRow, mode: TerminalMode) -> String {
    format!(
        "{} {} {} {}",
        row.timestamp,
        row.port,
        direction_ui_label(row.direction),
        terminal_content(row, mode)
    )
}

pub(crate) fn terminal_full_text(rows: &[&TermRow], mode: TerminalMode) -> String {
    rows.iter()
        .map(|row| terminal_full_line(row, mode))
        .collect::<Vec<_>>()
        .join("\n")
}

fn terminal_data_text(rows: &[&TermRow], mode: TerminalMode) -> String {
    rows.iter()
        .map(|row| terminal_content(row, mode))
        .collect::<Vec<_>>()
        .join("\n")
}

fn terminal_csv_text(rows: &[&TermRow], mode: TerminalMode) -> String {
    let mut out = String::from("time,port,direction,content\n");
    for row in rows {
        let content = terminal_content(row, mode).replace('\n', " ");
        let cells = [
            row.timestamp.clone(),
            row.port.clone(),
            direction_ui_label(row.direction).to_owned(),
            content,
        ];
        let line = cells
            .iter()
            .map(|cell| format!("\"{}\"", cell.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn terminal_jsonl_text(rows: &[&TermRow], mode: TerminalMode) -> String {
    let key = mode.column_name();
    let mut out = String::new();
    for row in rows {
        let mut object = serde_json::Map::new();
        object.insert(
            "time".into(),
            serde_json::Value::String(row.timestamp.clone()),
        );
        object.insert("port".into(), serde_json::Value::String(row.port.clone()));
        object.insert(
            "direction".into(),
            serde_json::Value::String(direction_export_label(row.direction).to_owned()),
        );
        object.insert(
            key.into(),
            serde_json::Value::String(terminal_content(row, mode)),
        );
        if let Ok(line) = serde_json::to_string(&serde_json::Value::Object(object)) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

impl Showcase {
    pub(crate) fn terminal_left_press(
        &mut self,
        index: usize,
        ctrl: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        self.terminal.ctx_menu = None;
        self.terminal.text_selection.clear();
        self.terminal.selection.begin_pointer(index, ctrl, shift);
        cx.notify();
    }

    pub(crate) fn terminal_drag_to(&mut self, index: usize) -> bool {
        self.terminal.selection.drag_to(index)
    }

    pub(crate) fn terminal_end_drag(&mut self) {
        self.terminal.selection.end_pointer();
    }

    pub(crate) fn terminal_right_click(
        &mut self,
        row_id: u64,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.term_export_menu = false;
        let has_text_selection = self.terminal.text_selection.points().is_some();
        if !has_text_selection && !self.terminal.selection.is_selected(row_id) {
            self.terminal.selection.select_only(row_id);
        }
        self.terminal.ctx_menu = Some(TerminalContextMenu {
            origin: position,
            row_id: Some(row_id),
            opened_at: Instant::now(),
        });
        cx.notify();
    }

    pub(crate) fn terminal_right_click_blank(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.term_export_menu = false;
        self.terminal.ctx_menu = Some(TerminalContextMenu {
            origin: position,
            row_id: None,
            opened_at: Instant::now(),
        });
        cx.notify();
    }

    pub(crate) fn terminal_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let control = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        if self.terminal.interactive {
            if control && event.keystroke.modifiers.shift && event.keystroke.key == "x" {
                self.terminal.interactive = false;
                self.status_message = "已退出交互模式".to_owned();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            let Some(port) = self.connected_port() else {
                self.terminal.interactive = false;
                self.status_message = "端口已断开，已退出交互模式".to_owned();
                cx.stop_propagation();
                cx.notify();
                return;
            };
            if let Some(bytes) = terminal_interactive::interactive_key_bytes(event) {
                if let Err(error) = self.workbench.send_interactive_bytes(&port, bytes) {
                    self.terminal.interactive = false;
                    self.status_message = format!("交互发送失败：{error}");
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
        }
        match (event.keystroke.key.as_str(), control) {
            ("a", true) => {
                self.terminal.text_selection.clear();
                self.terminal.selection.select_all();
                self.status_message =
                    format!("已选择 {} 行", self.terminal.selection.selected_count());
                self.terminal.ctx_menu = None;
                cx.notify();
            }
            ("c", true) => {
                self.terminal_copy_shortcut(cx);
            }
            ("escape", _) => {
                self.terminal.selection.clear();
                self.terminal.text_selection.clear();
                self.terminal.ctx_menu = None;
                self.terminal.clear_armed_at = None;
                cx.notify();
            }
            _ => {}
        }
    }

    pub(crate) fn terminal_request_clear(&mut self, cx: &mut Context<Self>) {
        let armed = self
            .terminal
            .clear_armed_at
            .is_some_and(|at| at.elapsed() < CLEAR_CONFIRM_WINDOW);
        if armed {
            self.terminal.clear_armed_at = None;
            self.term_export_menu = false;
            self.terminal.ctx_menu = None;
            self.serial_lines.clear();
            self.terminal.clear();
            self.status_message = "已清空接收区".to_owned();
        } else {
            self.terminal.clear_armed_at = Some(Instant::now());
            self.status_message = "再次点击“确认清空”以清空接收区".to_owned();
        }
        cx.notify();
    }

    pub(crate) fn tick_terminal_clear_confirm(&mut self) -> bool {
        let expired = self
            .terminal
            .clear_armed_at
            .is_some_and(|at| at.elapsed() >= CLEAR_CONFIRM_WINDOW);
        if expired {
            self.terminal.clear_armed_at = None;
        }
        expired
    }

    pub(crate) fn terminal_selected_rows(&self) -> Vec<&TermRow> {
        let mut rows = Vec::new();
        for (position, key) in self.terminal.selection.row_keys.iter().enumerate() {
            if !self.terminal.selection.is_selected(*key) {
                continue;
            }
            if let Some(index) = self.terminal.visible.get(position)
                && let Some(row) = self.terminal.rows.get(*index)
            {
                rows.push(row);
            }
        }
        rows
    }

    fn terminal_visible_rows(&self) -> Vec<&TermRow> {
        self.terminal
            .visible
            .iter()
            .filter_map(|index| self.terminal.rows.get(*index))
            .collect()
    }

    pub(crate) fn terminal_target_rows(&self, menu: Option<TerminalContextMenu>) -> Vec<&TermRow> {
        let selected = self.terminal_selected_rows();
        if !selected.is_empty() {
            return selected;
        }
        let Some(row_id) = menu.and_then(|menu| menu.row_id) else {
            return Vec::new();
        };
        self.terminal
            .rows
            .iter()
            .find(|row| row.id == row_id)
            .into_iter()
            .collect()
    }

    pub(crate) fn copy_terminal_clipboard(
        &mut self,
        text: String,
        feedback: String,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status_message = feedback;
        self.terminal.ctx_menu = None;
        cx.notify();
    }

    pub(crate) fn terminal_menu_action(
        &mut self,
        action: TerminalMenuAction,
        cx: &mut Context<Self>,
    ) {
        if matches!(action, TerminalMenuAction::SelectedText) {
            if let Some(text) = self.terminal_selected_text() {
                self.terminal.text_selection.clear();
                self.copy_terminal_clipboard(text, "已复制所选文本".to_owned(), cx);
            }
            return;
        }
        let rows = self.terminal_visible_rows();
        let target = self.terminal_target_rows(self.terminal.ctx_menu);
        let visible_count = rows.len();
        let target_count = target.len();
        let mode = self.terminal.view_mode;
        let (text, feedback) = match action {
            TerminalMenuAction::SelectedText => return,
            TerminalMenuAction::SelectedFull if target_count > 0 => (
                terminal_full_text(&target, mode),
                format!("已复制 {target_count} 行（含时间、端口和方向）"),
            ),
            TerminalMenuAction::SelectedFull => return,
            TerminalMenuAction::SelectedData if target_count > 0 => (
                terminal_data_text(&target, mode),
                format!("已复制 {target_count} 行数据"),
            ),
            TerminalMenuAction::SelectedData => return,
            TerminalMenuAction::AllContent => (
                terminal_data_text(&rows, mode),
                format!("已复制全部可见内容（{visible_count} 行）"),
            ),
            TerminalMenuAction::AllCsv => (
                terminal_csv_text(&rows, mode),
                format!("已复制 CSV（{visible_count} 行）"),
            ),
            TerminalMenuAction::AllJsonl => (
                terminal_jsonl_text(&rows, mode),
                format!("已复制 JSONL（{visible_count} 行）"),
            ),
        };
        self.copy_terminal_clipboard(text, feedback, cx);
    }

    pub(crate) fn terminal_context_menu_popover(
        &self,
        menu: TerminalContextMenu,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let position = point(menu.origin.x, menu.origin.y + px(2.));
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(6.))
                .child(self.terminal_context_menu_card(menu, cx)),
        )
    }

    fn terminal_context_menu_card(
        &self,
        menu: TerminalContextMenu,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let items = self.terminal_context_menu_items(menu, cx);
        div()
            .id("term-context-menu")
            .occlude()
            .flex()
            .flex_col()
            .w(px(248.))
            .p(px(4.))
            .rounded(px(8.))
            .bg(tool_ui::theme::c(BG_ELEVATED))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(focus) = this.terminal.focus.clone() {
                        window.focus(&focus, cx);
                    }
                    window.prevent_default();
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                let close = this
                    .terminal
                    .ctx_menu
                    .as_ref()
                    .is_some_and(|menu| menu.opened_at.elapsed() >= Duration::from_millis(50));
                if close {
                    this.terminal.ctx_menu = None;
                    cx.notify();
                }
            }))
            .children(items)
    }

    fn terminal_selected_text_menu_items(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.terminal.text_selection.points().is_none() {
            return Vec::new();
        }
        vec![
            self.terminal_menu_item(
                "term-menu-copy-text",
                "复制所选文本",
                true,
                TerminalMenuAction::SelectedText,
                cx,
            ),
            div()
                .h(px(1.))
                .my(px(4.))
                .bg(tool_ui::theme::c(BORDER_SUBTLE))
                .into_any_element(),
        ]
    }

    fn terminal_context_menu_items(
        &self,
        menu: TerminalContextMenu,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let selected_count = self.terminal.selection.selected_count();
        let target_present = selected_count > 0 || menu.row_id.is_some();
        let visible_count = self.terminal.visible.len();
        let (full_label, data_label) = if selected_count > 0 {
            (
                format!("复制选中 {selected_count} 行（含元数据）"),
                format!("复制选中 {selected_count} 行数据"),
            )
        } else {
            ("复制此行（含元数据）".to_owned(), "复制此行数据".to_owned())
        };
        let mut items = self.terminal_selected_text_menu_items(cx);
        items.extend(
            [
                (
                    "term-menu-copy-full",
                    full_label,
                    TerminalMenuAction::SelectedFull,
                ),
                (
                    "term-menu-copy-data",
                    data_label,
                    TerminalMenuAction::SelectedData,
                ),
            ]
            .into_iter()
            .map(|(id, label, action)| {
                self.terminal_menu_item(id, &label, target_present, action, cx)
            }),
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
                "term-menu-copy-all",
                format!("复制全部可见内容（{visible_count} 行）"),
                TerminalMenuAction::AllContent,
            ),
            (
                "term-menu-copy-csv",
                "复制全部可见为 CSV".to_owned(),
                TerminalMenuAction::AllCsv,
            ),
            (
                "term-menu-copy-jsonl",
                "复制全部可见为 JSONL".to_owned(),
                TerminalMenuAction::AllJsonl,
            ),
        ];
        items.extend(
            all_labels.into_iter().map(|(id, label, action)| {
                self.terminal_menu_item(id, &label, enabled, action, cx)
            }),
        );
        items
    }

    fn terminal_menu_item(
        &self,
        id: &'static str,
        label: &str,
        enabled: bool,
        action: TerminalMenuAction,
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
                    this.terminal_menu_action(action, cx);
                    this.restore_focus_before_pointer_down(window, cx);
                }));
        }
        item.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u64, direction: Direction, text: &str, hex: &str) -> TermRow {
        TermRow {
            id,
            timestamp: "10:00:00.001".to_owned(),
            port: "COM2".to_owned(),
            direction,
            text: text.to_owned(),
            hex: hex.to_owned(),
        }
    }

    #[test]
    fn selection_ranges_and_multi_select_follow_visible_order() {
        let mut selection = TerminalSelection::default();
        selection.sync_rows(vec![10, 11, 12, 13]);
        selection.begin_pointer(1, false, false);
        selection.drag_to(3);
        selection.end_pointer();
        assert_eq!(selection.selected_ids(), vec![11, 12, 13]);
        selection.begin_pointer(0, true, false);
        assert_eq!(selection.selected_ids(), vec![10, 11, 12, 13]);
        selection.begin_pointer(2, true, false);
        assert_eq!(selection.selected_ids(), vec![10, 11, 13]);
        selection.begin_pointer(2, false, true);
        assert_eq!(selection.selected_ids(), vec![12]);
        selection.begin_pointer(0, true, true);
        assert_eq!(selection.selected_ids(), vec![10, 11, 12]);
        selection.sync_rows(vec![10, 12, 13]);
        assert_eq!(selection.selected_ids(), vec![10, 12]);
    }

    #[test]
    fn copy_formats_match_full_and_data_modes() {
        let rows = [
            row(1, Direction::Rx, "hello", "68 65 6C 6C 6F"),
            row(2, Direction::Tx, "a,b", "61 2C 62"),
        ];
        let refs: Vec<&TermRow> = rows.iter().collect();
        assert_eq!(
            terminal_full_text(&refs, TerminalMode::Text),
            "10:00:00.001 COM2 RX hello\n10:00:00.001 COM2 TX a,b"
        );
        assert_eq!(terminal_data_text(&refs, TerminalMode::Text), "hello\na,b");
        assert_eq!(
            terminal_csv_text(&refs, TerminalMode::Text),
            "time,port,direction,content\n\"10:00:00.001\",\"COM2\",\"RX\",\"hello\"\n\"10:00:00.001\",\"COM2\",\"TX\",\"a,b\"\n"
        );
        let jsonl = terminal_jsonl_text(&refs, TerminalMode::Text);
        assert!(jsonl.ends_with('\n'));
        assert!(jsonl.contains("\"port\":\"COM2\""));
        assert_eq!(
            terminal_data_text(&refs, TerminalMode::Hex),
            "68 65 6C 6C 6F\n61 2C 62"
        );
        let raw_row = row(3, Direction::Rx, "a\tb\n", "");
        assert_eq!(terminal_content(&raw_row, TerminalMode::Raw), "a\\tb\\n");
    }
}
