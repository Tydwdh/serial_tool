//! Full-history terminal search: polling input state, match navigation, and overlay UI.

use std::time::Instant;

use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Stateful, Styled, Window, div, prelude::*, px, relative,
};
use tool_ui::TextInput;
use tool_ui::components::{chip, mini_button};

use crate::app::helpers::tooltip_view;
use crate::ssh::terminal::SshSearchMatch;

use super::SshTerminalPanel;

pub(super) struct SshSearchState {
    open: bool,
    input: Entity<TextInput>,
    query: String,
    current: usize,
    matches: Vec<SshSearchMatch>,
    last_revision: u64,
    last_submit: u64,
    last_escape: u64,
    last_offset: usize,
    last_max: usize,
    last_up: u64,
    last_down: u64,
    search_history: crate::terminal::search_history::SearchHistory,
    refocus_terminal: bool,
    case_sensitive: bool,
    last_case_sensitive: bool,
    invalid_regex: bool,
}

impl SshTerminalPanel {
    pub(crate) fn search_visible(&self) -> bool {
        self.search.is_open()
    }

    pub(super) fn search_match_lines(&self) -> Vec<usize> {
        self.search.matches.iter().map(|hit| hit.line).collect()
    }

    pub(super) fn input_focus(&self, cx: &App) -> FocusHandle {
        self.search.input.focus_handle(cx)
    }

    pub(crate) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.open {
            self.close_search(cx);
        } else {
            self.search.open = true;
            self.search.refocus_terminal = false;
            let handle = self.search.input.focus_handle(cx);
            window.focus(&handle, cx);
            self.sync_search(cx);
        }
        cx.notify();
    }

    fn close_search(&mut self, cx: &mut Context<Self>) {
        if !self.search.open {
            return;
        }
        self.search.open = false;
        self.search.query.clear();
        self.search.matches.clear();
        self.search.current = 0;
        self.search.invalid_regex = false;
        self.search.last_revision = u64::MAX;
        self.search.refocus_terminal = true;
        let (escape, submit) = {
            let input = self.search.input.read(cx);
            (input.escape_count(), input.submit_count())
        };
        self.search.last_escape = escape;
        self.search.last_submit = submit;
        self.search.input.update(cx, |input, cx| {
            input.dismiss_context_menu(cx);
            input.set_text_silent("", cx);
        });
        self.terminal
            .set_search_highlights(Vec::new(), None, self.connected);
        self.rows = self.terminal.grid();
        cx.notify();
    }

    pub(super) fn take_search_refocus(&mut self) -> bool {
        let refocus = self.search.refocus_terminal;
        self.search.refocus_terminal = false;
        refocus
    }

    fn search_input_snapshot(&self, cx: &Context<Self>) -> (String, u64, u64, u64, u64) {
        let input = self.search.input.read(cx);
        (
            input.value().to_owned(),
            input.submit_count(),
            input.escape_count(),
            input.history_up_count(),
            input.history_down_count(),
        )
    }

    fn apply_search_nav_keys(&mut self, up: u64, down: u64, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        if up != self.search.last_up {
            self.search.last_up = up;
            changed |= self.recall_search_history(-1, cx);
        }
        if down != self.search.last_down {
            self.search.last_down = down;
            changed |= self.recall_search_history(1, cx);
        }
        changed
    }

    fn recall_search_history(&mut self, direction: i32, cx: &mut Context<Self>) -> bool {
        let current = self.search.input.read(cx).value().to_owned();
        let Some(value) = self.search.search_history.step(&current, direction) else {
            return false;
        };
        self.search
            .input
            .update(cx, |input, cx| input.set_text_silent(value, cx));
        true
    }

    pub(super) fn sync_search(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.search.open {
            return false;
        }
        let (query, submit, escape, up, down) = self.search_input_snapshot(cx);
        if escape != self.search.last_escape {
            self.search.last_escape = escape;
            self.close_search(cx);
            return true;
        }
        let mut changed = false;
        let mut jump = false;
        let mut query_changed = false;
        if query != self.search.query {
            self.search.query = query;
            self.search.current = 0;
            self.search.last_revision = u64::MAX;
            jump = !self.search.query.trim().is_empty();
            query_changed = true;
            changed = true;
        }
        if submit != self.search.last_submit {
            self.search.last_submit = submit;
            if !self.search.matches.is_empty() {
                let len = self.search.matches.len();
                self.search.current = (self.search.current + 1) % len;
                jump = true;
                changed = true;
            }
        }
        self.search
            .search_history
            .observe(&self.search.query, submit, Instant::now());
        if self.search.case_sensitive != self.search.last_case_sensitive {
            self.search.last_case_sensitive = self.search.case_sensitive;
            self.search.last_revision = u64::MAX;
            self.search.current = 0;
            jump = !self.search.query.trim().is_empty();
            query_changed = true;
            changed = true;
        }
        if query_changed {
            self.search.invalid_regex = !self.search.query.trim().is_empty()
                && crate::terminal::search::SearchQuery::new(
                    &self.search.query,
                    self.search.case_sensitive,
                )
                .used_invalid_regex_fallback();
        }
        let revision = self.terminal.content_revision();
        if revision != self.search.last_revision {
            self.search.last_revision = revision;
            let query = self.search.query.clone();
            self.search.matches = if query.trim().is_empty() {
                Vec::new()
            } else {
                self.terminal
                    .find_matches(&query, self.search.case_sensitive)
            };
            if self.search.current >= self.search.matches.len() {
                self.search.current = 0;
            }
            changed = true;
        }
        if self.apply_search_nav_keys(up, down, cx) {
            changed = true;
        }
        if jump && self.jump_to_search_match(cx) {
            changed = true;
        }
        let offset = self.terminal.scrollback();
        let max = self.terminal.max_scrollback();
        if changed || offset != self.search.last_offset || max != self.search.last_max {
            self.search.last_offset = offset;
            self.search.last_max = max;
            self.apply_search_highlights(offset, max);
            changed = true;
        }
        changed
    }

    fn jump_to_search_match(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(hit) = self.search.matches.get(self.search.current).cloned() else {
            return false;
        };
        let max = self.terminal.max_scrollback();
        let target = max.saturating_sub(hit.line);
        if self.terminal.scrollback() == target {
            return false;
        }
        self.selection = None;
        self.terminal.clear_selection();
        let actual = self.terminal.set_scrollback(target, self.connected);
        self.follow_tail = actual == 0;
        self.rows = self.terminal.grid();
        let _ = self.main.update(cx, |_, cx| cx.notify());
        true
    }

    fn search_step(&mut self, delta: i32, cx: &mut Context<Self>) {
        let len = self.search.matches.len();
        if len == 0 {
            return;
        }
        let next = (self.search.current as i32 + delta).rem_euclid(len as i32) as usize;
        self.search.current = next;
        let _ = self.jump_to_search_match(cx);
        let offset = self.terminal.scrollback();
        let max = self.terminal.max_scrollback();
        self.search.last_offset = offset;
        self.search.last_max = max;
        self.apply_search_highlights(offset, max);
        cx.notify();
    }

    fn apply_search_highlights(&mut self, offset: usize, max: usize) {
        let start = max.saturating_sub(offset);
        let rows = self.terminal.rows() as usize;
        let end = start.saturating_add(rows);
        let max_col = self.terminal.cols().saturating_sub(1);
        let mut ranges = Vec::new();
        let mut active = None;
        for (index, hit) in self.search.matches.iter().enumerate() {
            if hit.line < start || hit.line >= end {
                continue;
            }
            let row = (hit.line - start) as u16;
            let span = ((row, hit.start.min(max_col)), (row, hit.end.min(max_col)));
            ranges.push(span);
            if index == self.search.current {
                active = Some(span);
            }
        }
        self.terminal
            .set_search_highlights(ranges, active, self.connected);
        self.rows = self.terminal.grid();
    }

    fn toggle_search_case(&mut self, cx: &mut Context<Self>) {
        self.search.case_sensitive = !self.search.case_sensitive;
        let _ = self.sync_search(cx);
        cx.notify();
    }

    fn search_count_text(&self) -> (String, u32) {
        let total = self.search.matches.len();
        let query_empty = self.search.query.trim().is_empty();
        if query_empty {
            ("输入关键字".to_owned(), tool_ui::theme::TEXT_MUTED)
        } else if total == 0 {
            ("无匹配".to_owned(), tool_ui::theme::RED)
        } else {
            (
                format!("{}/{}", self.search.current.min(total - 1) + 1, total),
                tool_ui::theme::TEXT_MUTED,
            )
        }
    }

    fn render_search_input(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .min_w(px(70.))
            .h(px(24.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let handle = this.search.input.focus_handle(cx);
                    window.focus(&handle, cx);
                    window.prevent_default();
                    cx.notify();
                }),
            )
            .child(self.search.input.clone())
    }

    fn search_control_button(
        &self,
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        mini_button(
            id,
            label,
            false,
            cx.listener(move |this, _, _, cx| action(this, cx)),
        )
        .aria_label(tip.to_owned())
        .tooltip(tooltip_view(tip.to_owned()))
    }

    fn search_case_chip(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        chip(
            "ssh-search-case",
            "Aa",
            self.search.case_sensitive,
            cx.listener(|this, _, _, cx| this.toggle_search_case(cx)),
        )
        .aria_label(if self.search.case_sensitive {
            "区分大小写，当前开启"
        } else {
            "区分大小写，当前关闭"
        })
        .tooltip(tooltip_view("区分大小写（Aa）".to_owned()))
    }

    pub(super) fn render_search_bar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (count, count_color) = self.search_count_text();
        div()
            .id("ssh-search-bar")
            .tooltip(tooltip_view(
                crate::terminal::search::SearchQuery::hover_hint(self.search.invalid_regex)
                    .to_owned(),
            ))
            .absolute()
            .top(px(8.))
            .right(px(12.))
            .w(px(430.))
            .max_w(relative(0.96))
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(32.))
            .px(px(6.))
            .rounded(px(8.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
            .border_1()
            .border_color(tool_ui::theme::accent_with_alpha(0.28))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    cx.stop_propagation();
                    this.close_search(cx);
                    let _ = this.main.update(cx, |_, cx| cx.notify());
                }
            }))
            .child(self.render_search_input(cx))
            .child(self.search_case_chip(cx))
            .child(
                div()
                    .min_w(px(54.))
                    .text_center()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(count_color))
                    .child(count),
            )
            .when(self.search.invalid_regex, |el| {
                el.child(
                    div()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                        .child("正则无效，已按字面量"),
                )
            })
            .child(self.search_control_button(
                "ssh-search-prev",
                "↑",
                "上一匹配",
                |this, cx| this.search_step(-1, cx),
                cx,
            ))
            .child(self.search_control_button(
                "ssh-search-next",
                "↓",
                "下一匹配（Enter）",
                |this, cx| this.search_step(1, cx),
                cx,
            ))
            .child(self.search_control_button(
                "ssh-search-close",
                "×",
                "关闭搜索（Esc）",
                |this, cx| {
                    this.close_search(cx);
                    let _ = this.main.update(cx, |_, cx| cx.notify());
                },
                cx,
            ))
    }
}

impl SshSearchState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn input_entity(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub(super) fn new(cx: &mut Context<SshTerminalPanel>) -> Self {
        let input = cx.new(|cx| {
            TextInput::new("搜索终端历史 / re: 正则", "", cx)
                .mono()
                .font_size(px(11.5))
                .submit_on_enter()
                .history_navigation()
        });
        Self {
            open: false,
            input,
            query: String::new(),
            current: 0,
            matches: Vec::new(),
            last_revision: u64::MAX,
            last_submit: 0,
            last_escape: 0,
            last_offset: 0,
            last_max: 0,
            last_up: 0,
            last_down: 0,
            search_history: Default::default(),
            refocus_terminal: false,
            case_sensitive: false,
            last_case_sensitive: false,
            invalid_regex: false,
        }
    }
}
