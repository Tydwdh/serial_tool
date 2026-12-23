//! 设置页数据配额分区与缓冲调整动作。

use gpui::{Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use tool_application::AppCommand;
use tool_ui::components::{mini_button, section_title};
use tool_ui::theme::{TEXT_FAINT, TEXT_SECONDARY};

use crate::WorkbenchApp;
use crate::app::helpers::value_label;
use crate::config;

impl WorkbenchApp {
    pub(crate) fn settings_data(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let merge = self.settings.terminal_merge_window_ms;
        let terminal_max = self.settings.terminal_max_entries;
        let log_max = self.settings.log_max_entries;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("终端与日志数据"))
            .child(self.settings_merge_window_row(merge, cx))
            .child(self.settings_terminal_limit_row(terminal_max, cx))
            .child(self.settings_log_limit_row(log_max, cx))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child("超出保留条数后丢弃最旧条目；这些设置即时生效并保存。"),
            )
    }

    fn settings_merge_window_row(&self, merge: u64, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("终端空闲结束阈值"),
            )
            .child(
                mini_button(
                    "merge-minus",
                    "-5ms",
                    false,
                    cx.listener(|this, _, _, cx| {
                        let value = this.settings.terminal_merge_window_ms.saturating_sub(5);
                        this.set_merge_window(value);
                        cx.notify();
                    }),
                )
                .aria_label("减少终端空闲结束阈值 5ms"),
            )
            .child(value_label(format!("{merge} ms")))
            .child(
                mini_button(
                    "merge-plus",
                    "+5ms",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_merge_window(this.settings.terminal_merge_window_ms + 5);
                        cx.notify();
                    }),
                )
                .aria_label("增加终端空闲结束阈值 5ms"),
            )
    }

    fn settings_terminal_limit_row(
        &self,
        terminal_max: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("终端保留条数"),
            )
            .child(
                mini_button(
                    "term-limit-minus",
                    "-500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        let value = this.settings.terminal_max_entries.saturating_sub(500);
                        this.set_terminal_limit(value);
                        cx.notify();
                    }),
                )
                .aria_label("减少终端保留条数 500"),
            )
            .child(value_label(format!("{terminal_max}")))
            .child(
                mini_button(
                    "term-limit-plus",
                    "+500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_terminal_limit(this.settings.terminal_max_entries + 500);
                        cx.notify();
                    }),
                )
                .aria_label("增加终端保留条数 500"),
            )
    }

    fn settings_log_limit_row(&self, log_max: usize, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("日志保留条数"),
            )
            .child(
                mini_button(
                    "log-limit-minus",
                    "-500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        let value = this.settings.log_max_entries.saturating_sub(500);
                        this.set_log_limit(value);
                        cx.notify();
                    }),
                )
                .aria_label("减少日志保留条数 500"),
            )
            .child(value_label(format!("{log_max}")))
            .child(
                mini_button(
                    "log-limit-plus",
                    "+500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_log_limit(this.settings.log_max_entries + 500);
                        cx.notify();
                    }),
                )
                .aria_label("增加日志保留条数 500"),
            )
    }

    pub(crate) fn set_merge_window(&mut self, value: u64) {
        self.settings.terminal_merge_window_ms =
            value.clamp(config::MIN_MERGE_WINDOW_MS, config::MAX_MERGE_WINDOW_MS);
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMergeWindow {
            ms: self.settings.terminal_merge_window_ms,
        });
        self.persist();
    }

    pub(crate) fn set_terminal_limit(&mut self, value: usize) {
        self.settings.terminal_max_entries = value.clamp(config::MIN_ENTRIES, config::MAX_ENTRIES);
        self.terminal.set_limits(self.settings.terminal_max_entries);
        self.terminal.dirty_visible = true;
        self.terminal.rebuild_visible();
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMaxEntries {
            max: self.settings.terminal_max_entries,
        });
        self.persist();
    }

    pub(crate) fn set_log_limit(&mut self, value: usize) {
        self.settings.log_max_entries = value.clamp(config::MIN_ENTRIES, config::MAX_ENTRIES);
        self.logs.set_limits(self.settings.log_max_entries);
        self.logs.dirty_visible = true;
        self.logs.rebuild_visible();
        self.persist();
    }
}
