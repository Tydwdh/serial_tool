//! 动态终端面板的 GPUI 渲染：滚动输出、提示符、单行输入与执行按钮。

use super::terminal::TerminalState;
use crate::WorkbenchApp;
use gpui::{
    AnyElement, Context, Focusable, InteractiveElement, IntoElement, MouseButton, SharedString,
    Styled, prelude::*, px,
};
use tool_ui::components::mini_button;
use tool_ui::theme;

pub(super) fn terminal_body(
    id: u64,
    terminal: &TerminalState,
    cx: &mut Context<WorkbenchApp>,
) -> AnyElement {
    gpui::div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .min_w(px(0.))
        .child(terminal_header(id, cx))
        .child(terminal_lines(id, terminal))
        .child(terminal_input_row(id, terminal, cx))
        .into_any_element()
}

fn terminal_header(id: u64, cx: &mut Context<WorkbenchApp>) -> AnyElement {
    gpui::div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(30.))
        .flex_shrink_0()
        .px(px(12.))
        .border_b_1()
        .border_color(theme::c(theme::BORDER_SUBTLE))
        .child(
            gpui::div()
                .text_size(px(10.5))
                .font(theme::ui_font(gpui::FontWeight::SEMIBOLD))
                .text_color(theme::c(theme::TEXT_FAINT))
                .child("终端"),
        )
        .child(mini_button(
            SharedString::from(format!("dyn-terminal-clear-{id}")),
            "清空",
            false,
            cx.listener(move |this, _, _, cx| {
                if this.dynamic.clear_terminal(id) {
                    cx.notify();
                }
            }),
        ))
        .into_any_element()
}

fn terminal_lines(id: u64, terminal: &TerminalState) -> AnyElement {
    let lines: Vec<AnyElement> = terminal
        .lines
        .iter()
        .map(|line| {
            let text = if line.is_empty() {
                " ".to_owned()
            } else {
                line.clone()
            };
            gpui::div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_size(px(11.5))
                .font(theme::mono_font(gpui::FontWeight::NORMAL))
                .text_color(theme::c(theme::TEXT_PRIMARY))
                .child(text)
                .into_any_element()
        })
        .collect();
    terminal.scroll.scroll_to_bottom();
    gpui::div()
        .id(SharedString::from(format!("dyn-terminal-lines-{id}")))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .gap(px(2.))
        .px(px(12.))
        .py(px(8.))
        .when(lines.is_empty(), |el| {
            el.child(
                gpui::div()
                    .text_size(px(11.))
                    .text_color(theme::c(theme::TEXT_FAINT))
                    .child("等待输出…"),
            )
        })
        .track_scroll(&terminal.scroll)
        .children(lines)
        .into_any_element()
}

fn terminal_input_row(
    id: u64,
    terminal: &TerminalState,
    cx: &mut Context<WorkbenchApp>,
) -> AnyElement {
    let input = terminal.input.clone();
    let focus_input = terminal.input.clone();
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .flex_shrink_0()
        .px(px(12.))
        .py(px(8.))
        .border_t_1()
        .border_color(theme::c(theme::BORDER_SUBTLE))
        .child(
            gpui::div()
                .flex_shrink_0()
                .font(theme::mono_font(gpui::FontWeight::NORMAL))
                .text_size(px(12.))
                .text_color(theme::c(theme::GREEN))
                .child(terminal.prompt.clone()),
        )
        .child(
            gpui::div()
                .flex()
                .items_center()
                .flex_1()
                .min_w(px(0.))
                .h(px(26.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(theme::c(theme::BG_INPUT))
                .border_1()
                .border_color(theme::c(theme::BORDER_SUBTLE))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _, window, cx| {
                        let handle = focus_input.focus_handle(cx);
                        window.focus(&handle, cx);
                        window.prevent_default();
                    }),
                )
                .child(input),
        )
        .child(mini_button(
            SharedString::from(format!("dyn-terminal-submit-{id}")),
            "执行",
            false,
            cx.listener(move |this, _, _, cx| {
                this.dynamic.submit_terminal_from_ui(id, cx);
                cx.notify();
            }),
        ))
        .into_any_element()
}
