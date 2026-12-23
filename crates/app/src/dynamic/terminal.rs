//! 插件动态终端面板：写入缓冲、输入历史与 `ui.terminal.input` 事件发布。

use std::collections::VecDeque;

use gpui::{Context, Entity, ScrollHandle};
use serde_json::json;
use tool_core::{Direction, Event, Payload, topics};
use tool_ui::TextInput;

use super::{DynamicKind, DynamicPanels};
use crate::WorkbenchApp;

pub(super) const MAX_TERMINAL_LINES: usize = 5_000;
pub(super) const MAX_TERMINAL_HISTORY: usize = 200;

pub struct TerminalState {
    pub prompt: String,
    pub lines: VecDeque<String>,
    pub input: Entity<TextInput>,
    pub scroll: ScrollHandle,
    history: Vec<String>,
    history_index: Option<usize>,
    saved_input: String,
    seen_submits: u64,
    seen_history_up: u64,
    seen_history_down: u64,
    _subscriptions: Vec<gpui::Subscription>,
}

impl TerminalState {
    pub fn new(
        prompt: String,
        input: Entity<TextInput>,
        subscriptions: Vec<gpui::Subscription>,
    ) -> Self {
        Self {
            prompt: if prompt.is_empty() {
                "#".to_owned()
            } else {
                prompt
            },
            lines: VecDeque::new(),
            input,
            scroll: ScrollHandle::new(),
            history: Vec::new(),
            history_index: None,
            saved_input: String::new(),
            seen_submits: 0,
            seen_history_up: 0,
            seen_history_down: 0,
            _subscriptions: subscriptions,
        }
    }

    pub fn write(&mut self, text: &str) {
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
        while self.lines.len() > MAX_TERMINAL_LINES {
            self.lines.pop_front();
        }
        self.scroll.scroll_to_bottom();
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    fn record_history(&mut self, command: String) {
        self.history.push(command);
        if self.history.len() > MAX_TERMINAL_HISTORY {
            let excess = self.history.len() - MAX_TERMINAL_HISTORY;
            self.history.drain(0..excess);
        }
        self.history_index = None;
        self.saved_input.clear();
    }

    fn history_previous(&mut self, current: &str) -> String {
        if self.history.is_empty() {
            return current.to_owned();
        }
        let index = match self.history_index {
            Some(0) => 0,
            Some(index) => index - 1,
            None => {
                self.saved_input = current.to_owned();
                self.history.len() - 1
            }
        };
        self.history_index = Some(index);
        self.history[index].clone()
    }

    fn history_next(&mut self) -> String {
        let Some(index) = self.history_index else {
            return String::new();
        };
        if index + 1 >= self.history.len() {
            self.history_index = None;
            return std::mem::take(&mut self.saved_input);
        }
        self.history_index = Some(index + 1);
        self.history[index + 1].clone()
    }
}

impl DynamicPanels {
    pub fn submit_terminal_from_ui(&mut self, id: u64, cx: &mut Context<WorkbenchApp>) {
        let Some(panel) = self.panels.get(&id) else {
            return;
        };
        let DynamicKind::Terminal(terminal) = &panel.kind else {
            return;
        };
        let key = panel.key.clone();
        let input = terminal.input.clone();
        self.submit_terminal(&key, &input, cx);
    }

    pub fn clear_terminal(&mut self, id: u64) -> bool {
        let Some(panel) = self.panels.get_mut(&id) else {
            return false;
        };
        let DynamicKind::Terminal(terminal) = &mut panel.kind else {
            return false;
        };
        terminal.clear();
        true
    }

    pub(super) fn sync_terminal_inputs(&mut self, cx: &mut Context<WorkbenchApp>) -> bool {
        let mut changed = false;
        let mut submits: Vec<(String, Entity<TextInput>)> = Vec::new();
        for panel in self.panels.values_mut() {
            let DynamicKind::Terminal(terminal) = &mut panel.kind else {
                continue;
            };
            let input = terminal.input.clone();
            let submits_now = input.read(cx).submit_count();
            if submits_now != terminal.seen_submits {
                terminal.seen_submits = submits_now;
                submits.push((panel.key.clone(), input.clone()));
            }
            let ups = input.read(cx).history_up_count();
            let downs = input.read(cx).history_down_count();
            let mut text = input.read(cx).value().to_owned();
            let mut moved = false;
            if ups != terminal.seen_history_up {
                let delta = ups.wrapping_sub(terminal.seen_history_up).min(64);
                terminal.seen_history_up = ups;
                for _ in 0..delta {
                    text = terminal.history_previous(&text);
                }
                moved = true;
            }
            if downs != terminal.seen_history_down {
                let delta = downs.wrapping_sub(terminal.seen_history_down).min(64);
                terminal.seen_history_down = downs;
                for _ in 0..delta {
                    text = terminal.history_next();
                }
                moved = true;
            }
            if moved {
                input.update(cx, |input, cx| input.set_text_silent(text, cx));
                changed = true;
            }
        }
        for (key, input) in submits {
            changed |= self.submit_terminal(&key, &input, cx);
        }
        changed
    }

    fn submit_terminal(
        &mut self,
        key: &str,
        input: &Entity<TextInput>,
        cx: &mut Context<WorkbenchApp>,
    ) -> bool {
        let command = input.read(cx).value().trim().to_owned();
        if command.is_empty() {
            return false;
        }
        let Some(panel) = self.panels.values_mut().find(|panel| panel.key == key) else {
            return false;
        };
        let DynamicKind::Terminal(terminal) = &mut panel.kind else {
            return false;
        };
        terminal.record_history(command.clone());
        input.update(cx, |input, cx| input.set_text_silent("", cx));
        terminal.scroll.scroll_to_bottom();
        self.bus.publish(Event::new(
            topics::UI_TERMINAL_INPUT,
            "ui",
            Direction::Internal,
            Payload::Json(json!({
                "panel_id": key,
                "command": command,
            })),
        ));
        true
    }
}
