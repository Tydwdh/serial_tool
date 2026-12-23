//! Sender toolbar mode controls.

use gpui::{Context, FontWeight, IntoElement, ParentElement, Role, Styled, div, prelude::*, px};
use tool_ui::theme::{BG_SELECTED, TEXT_PRIMARY, TEXT_SECONDARY};

use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(super) fn sender_mode_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sender = &self.sender;
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(tool_ui::theme::a(0xFFFFFF0A))
            .child(
                div()
                    .id("send-text")
                    .role(Role::Button)
                    .aria_label(if sender.hex_mode {
                        "切换到文本发送模式"
                    } else {
                        "文本发送模式，当前"
                    })
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(!sender.hex_mode, |el| {
                        el.bg(tool_ui::theme::c(BG_SELECTED))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .when(sender.hex_mode, |el| {
                        el.text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
                    })
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_size(px(11.5))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.sender.hex_mode = false;
                        this.settings.sender_hex = false;
                        this.sender_error = None;
                        this.persist();
                        this.sync_sender_placeholder(cx);
                        this.focus_sender_compose(window, cx);
                        cx.notify();
                    }))
                    .child("文本"),
            )
            .child(
                div()
                    .id("send-hex")
                    .role(Role::Button)
                    .aria_label(if sender.hex_mode {
                        "HEX 发送模式，当前"
                    } else {
                        "切换到 HEX 发送模式"
                    })
                    .px(px(9.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(sender.hex_mode, |el| {
                        el.bg(tool_ui::theme::c(BG_SELECTED))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .when(!sender.hex_mode, |el| {
                        el.text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
                    })
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_size(px(11.5))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.sender.hex_mode = true;
                        this.settings.sender_hex = true;
                        this.sender_error = None;
                        this.persist();
                        this.sync_sender_placeholder(cx);
                        this.focus_sender_compose(window, cx);
                        cx.notify();
                    }))
                    .child("HEX"),
            )
    }
}
