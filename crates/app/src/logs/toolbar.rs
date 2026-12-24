//! System log panel toolbar: level segments, search box, source filters, and export actions.

use std::time::Duration;

use gpui::{
    Context, Focusable, FollowMode, IntoElement, MouseButton, ParentElement, Styled, div,
    prelude::*, px,
};
use tool_ui::components::{chip, link_button};
use tool_ui::controls::{segmented_group, segmented_option};
use tool_ui::theme::{AMBER, BORDER_SUBTLE};

use crate::WorkbenchApp;
use crate::app::export::ExportFormat;
use crate::app::helpers::tooltip_view;
use crate::app::types::LogFilter;
use crate::terminal::search::SearchQuery;

impl WorkbenchApp {
    pub(crate) fn logs_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.logs_level_filter(cx))
            .child(self.logs_search_controls(cx))
            .child(div().flex_1())
            .child(self.logs_toolbar_actions(cx))
    }

    fn logs_level_filter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.logs.filter;
        segmented_group(
            "logs-level-segments",
            [
                (LogFilter::Trace, "log-trace", "TRACE"),
                (LogFilter::Debug, "log-debug", "DEBUG"),
                (LogFilter::Info, "log-info", "INFO"),
                (LogFilter::Warn, "log-warn", "WARN"),
                (LogFilter::Error, "log-error", "ERROR"),
            ]
            .into_iter()
            .map(|(option, id, label)| {
                segmented_option(
                    id,
                    label,
                    filter == option,
                    cx.listener(move |this, _, window, cx| {
                        this.logs.filter = option;
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if filter == option {
                    format!("{label}，当前最低日志级别")
                } else {
                    format!("切换到最低日志级别 {label}")
                })
            }),
        )
    }

    fn logs_search_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.logs_search_box(cx))
            .child(
                chip(
                    "log-case",
                    "Aa",
                    self.logs.case_sensitive,
                    cx.listener(|this, _, window, cx| {
                        this.logs.case_sensitive = !this.logs.case_sensitive;
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if self.logs.case_sensitive {
                    "区分大小写，当前开启"
                } else {
                    "区分大小写，当前关闭"
                })
                .tooltip(tooltip_view("区分大小写（Aa）".to_owned())),
            )
            .child(self.logs_source_toggle_chip(cx))
            .when(self.logs.invalid_regex, |el| {
                el.child(
                    div()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(AMBER))
                        .child("正则无效，已按字面量"),
                )
            })
            .when(
                !self.logs.query.is_empty() || self.logs.source_filter.is_some(),
                |el| {
                    el.child(link_button(
                        "log-clear-filters",
                        "清除筛选",
                        cx.listener(|this, _, window, cx| {
                            this.logs_clear_filters(cx);
                            this.restore_focus_before_pointer_down(window, cx);
                        }),
                    ))
                },
            )
    }

    fn logs_search_box(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("log-search-box")
            .tooltip(tooltip_view(
                SearchQuery::hover_hint(self.logs.invalid_regex).to_owned(),
            ))
            .flex()
            .items_center()
            .w(px(196.))
            .h(px(24.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    let handle = this.log_search.focus_handle(cx);
                    window.focus(&handle, cx);
                    window.prevent_default();
                    this.log_export_menu = false;
                    this.logs.source_menu = false;
                    cx.notify();
                }),
            )
            .child(self.log_search.clone())
    }

    fn logs_source_toggle_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let source = self.logs.source_filter.as_deref().unwrap_or("全部");
        let label = format!("来源: {source}");
        let aria_label = if self.logs.source_menu {
            format!("日志来源筛选，已展开，当前 {source}")
        } else {
            format!("打开日志来源筛选，当前 {source}")
        };
        chip(
            "log-source-toggle",
            label,
            self.logs.source_menu,
            cx.listener(|this, _, window, cx| {
                this.logs.source_menu = !this.logs.source_menu;
                if this.logs.source_menu {
                    this.log_export_menu = false;
                    this.logs.source_menu_names = this.logs.source_names();
                }
                this.restore_focus_before_pointer_down(window, cx);
                cx.notify();
            }),
        )
        .aria_label(aria_label)
    }

    fn logs_source_menu_chips(
        sources: Vec<String>,
        active: Option<String>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .child(
                chip(
                    "log-source-all",
                    "全部",
                    active.is_none(),
                    cx.listener(|this, _, window, cx| {
                        this.logs.source_filter = None;
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.logs.source_menu = false;
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if active.is_none() {
                    "日志来源 全部，当前"
                } else {
                    "筛选日志来源 全部"
                }),
            )
            .children(sources.into_iter().enumerate().map(|(index, source)| {
                let selected = active.as_deref() == Some(source.as_str());
                let value = source.clone();
                let aria_label = if selected {
                    format!("日志来源 {source}，当前")
                } else {
                    format!("筛选日志来源 {source}")
                };
                chip(
                    ("log-source-option", index as u64),
                    source,
                    selected,
                    cx.listener(move |this, _, window, cx| {
                        this.logs.source_filter = Some(value.clone());
                        this.logs.clear_armed_at = None;
                        this.logs.dirty_visible = true;
                        this.logs.rebuild_visible();
                        this.logs.source_menu = false;
                        this.logs.ctx_menu = None;
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(aria_label)
            }))
    }

    fn logs_toolbar_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected_count = self.logs.selection.selected_count();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.logs_follow_chip(cx))
            .child(self.logs_export_chip(cx))
            .when(self.log_export_menu, |el| {
                el.child(Self::logs_export_menu_chips(cx))
            })
            .when(self.logs.source_menu, |el| {
                el.child(Self::logs_source_menu_chips(
                    self.logs.source_menu_names.clone(),
                    self.logs.source_filter.clone(),
                    cx,
                ))
            })
            .when(selected_count > 0, |el| {
                el.child(link_button(
                    "log-copy-selection",
                    format!("复制 {selected_count} 行"),
                    cx.listener(|this, _, window, cx| {
                        this.logs_copy_selection(cx);
                        this.restore_focus_before_pointer_down(window, cx);
                    }),
                ))
            })
            .child(self.logs_clear_button(cx))
    }

    fn logs_follow_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "log-follow",
            "跟随尾部",
            self.logs.auto_follow,
            cx.listener(|this, _, window, cx| {
                this.logs.auto_follow = !this.logs.auto_follow;
                this.logs.follow_paused_by_scroll = false;
                if this.logs.auto_follow {
                    this.logs.scroll.set_follow_mode(FollowMode::Tail);
                    this.logs.scroll.scroll_to_end();
                } else {
                    this.logs.scroll.set_follow_mode(FollowMode::Normal);
                }
                this.restore_focus_before_pointer_down(window, cx);
                cx.notify();
            }),
        )
    }

    fn logs_export_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        chip(
            "log-export",
            "导出",
            self.log_export_menu,
            cx.listener(|this, _, window, cx| {
                this.log_export_menu = !this.log_export_menu;
                if this.log_export_menu {
                    this.logs.source_menu = false;
                }
                this.restore_focus_before_pointer_down(window, cx);
                cx.notify();
            }),
        )
    }

    fn logs_export_menu_chips(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .children(ExportFormat::ALL.into_iter().map(|format| {
                let id = match format {
                    ExportFormat::Txt => "log-export-txt",
                    ExportFormat::Csv => "log-export-csv",
                    ExportFormat::Json => "log-export-json",
                };
                chip(
                    id,
                    format.label(),
                    false,
                    cx.listener(move |this, _, window, cx| {
                        this.export_logs(format);
                        this.log_export_menu = false;
                        this.restore_focus_before_pointer_down(window, cx);
                        cx.notify();
                    }),
                )
            }))
    }

    fn logs_clear_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self
            .logs
            .clear_armed_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3));
        link_button(
            "log-clear",
            if armed { "确认清空" } else { "清空" },
            cx.listener(|this, _, window, cx| {
                this.logs_request_clear(cx);
                this.restore_focus_before_pointer_down(window, cx);
            }),
        )
    }
}
