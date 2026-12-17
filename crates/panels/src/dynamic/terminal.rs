//! 通用交互式终端面板：插件写入行、原生渲染滚动缓冲并回传用户输入。
//!
//! 只保存纯文本行；ANSI 由写入方剥离（`ctx.shell.exec` 的输出已过滤回显/哨兵）。
//! 渲染使用 `show_rows`，只 layout 视口内的行，长时间运行的输出不会拖慢 UI。

use std::collections::VecDeque;

use egui::{Key, Label, RichText, ScrollArea, TextEdit, TextStyle};
use serde_json::json;
use tool_core::{Direction, Event, Payload, topics};
use tool_databus::EventPublisher;

use crate::theme;

const MAX_LINES: usize = 5_000;
const MAX_HISTORY: usize = 200;

pub(super) struct TerminalPanel {
    lines: VecDeque<String>,
    prompt: String,
    input: String,
    history: Vec<String>,
    history_index: Option<usize>,
}

impl TerminalPanel {
    pub(super) fn new(prompt: String) -> Self {
        Self {
            lines: VecDeque::new(),
            prompt: if prompt.is_empty() {
                "#".to_owned()
            } else {
                prompt
            },
            input: String::new(),
            history: Vec::new(),
            history_index: None,
        }
    }

    pub(super) fn set_prompt(&mut self, prompt: String) {
        if !prompt.is_empty() {
            self.prompt = prompt;
        }
    }

    pub(super) fn write(&mut self, text: &str) {
        let normalized = text.replace("\r\n", "\n").replace('\r', "");
        if normalized.is_empty() {
            return;
        }
        let mut parts: Vec<&str> = normalized.split('\n').collect();
        if normalized.ends_with('\n') {
            parts.pop();
        }
        for line in parts {
            self.lines.push_back(line.to_owned());
        }
        while self.lines.len() > MAX_LINES {
            self.lines.pop_front();
        }
    }

    pub(super) fn clear(&mut self) {
        self.lines.clear();
    }

    #[cfg(test)]
    pub(super) fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub(super) fn ui(&mut self, ui: &mut egui::Ui, panel_id: &str, bus: &dyn EventPublisher) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("终端").small().color(theme::text_secondary()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("清空").clicked() {
                    self.clear();
                }
            });
        });

        let line_height = ui.text_style_height(&TextStyle::Monospace);
        let input_height = ui.spacing().interact_size.y + 8.0;
        let height = (ui.available_height() - input_height).max(line_height * 3.0);
        ScrollArea::vertical()
            .id_salt(("terminal_scroll", panel_id))
            .stick_to_bottom(true)
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, line_height, self.lines.len(), |ui, range| {
                for line in self.lines.range(range) {
                    ui.add(
                        Label::new(RichText::new(line).monospace())
                            .selectable(true)
                            .truncate(),
                    );
                }
            });

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&self.prompt)
                    .monospace()
                    .color(theme::green()),
            );
            let width = (ui.available_width() - 72.0).max(120.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.input)
                    .font(TextStyle::Monospace)
                    .desired_width(width)
                    .hint_text("输入命令，Enter 执行"),
            );
            if response.has_focus() {
                if ui.input(|input| input.key_pressed(Key::ArrowUp)) {
                    self.history_up();
                }
                if ui.input(|input| input.key_pressed(Key::ArrowDown)) {
                    self.history_down();
                }
            }
            let enter = response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if ui.small_button("执行").clicked() || enter {
                self.submit(panel_id, bus);
                response.request_focus();
            }
        });
    }

    fn submit(&mut self, panel_id: &str, bus: &dyn EventPublisher) {
        let command = self.input.trim().to_owned();
        if command.is_empty() {
            return;
        }
        self.input.clear();
        self.history.push(command.clone());
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
        self.history_index = None;
        bus.publish_event(Event::new(
            topics::UI_TERMINAL_INPUT,
            "ui",
            Direction::Internal,
            Payload::Json(json!({
                "panel_id": panel_id,
                "command": command,
            })),
        ));
    }

    fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let index = match self.history_index {
            Some(0) => 0,
            Some(index) => index - 1,
            None => self.history.len() - 1,
        };
        self.history_index = Some(index);
        self.input = self.history[index].clone();
    }

    fn history_down(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 >= self.history.len() {
            self.history_index = None;
            self.input.clear();
            return;
        }
        self.history_index = Some(index + 1);
        self.input = self.history[index + 1].clone();
    }
}
