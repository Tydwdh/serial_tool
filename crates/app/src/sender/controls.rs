//! Sender toolbar mode controls.

use gpui::{Context, IntoElement};
use tool_ui::controls::{segmented_group, segmented_option};

use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(super) fn sender_mode_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hex_mode = self.sender.hex_mode;
        segmented_group(
            "send-mode-segments",
            [
                segmented_option(
                    "send-text",
                    "文本",
                    !hex_mode,
                    cx.listener(|this, _, window, cx| {
                        this.sender.hex_mode = false;
                        this.settings.sender_hex = false;
                        this.sender_error = None;
                        this.persist();
                        this.sync_sender_placeholder(cx);
                        this.focus_sender_compose(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if hex_mode {
                    "切换到文本发送模式"
                } else {
                    "文本发送模式，当前"
                }),
                segmented_option(
                    "send-hex",
                    "HEX",
                    hex_mode,
                    cx.listener(|this, _, window, cx| {
                        this.sender.hex_mode = true;
                        this.settings.sender_hex = true;
                        this.sender_error = None;
                        this.persist();
                        this.sync_sender_placeholder(cx);
                        this.focus_sender_compose(window, cx);
                        cx.notify();
                    }),
                )
                .aria_label(if hex_mode {
                    "HEX 发送模式，当前"
                } else {
                    "切换到 HEX 发送模式"
                }),
            ],
        )
    }
}
