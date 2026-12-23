//! Device-panel form inputs for network serial endpoints.

use std::time::Instant;

use gpui::{AppContext, Entity, px};
use tool_ui::TextInput;

use crate::config::AppSettings;

pub(crate) struct DeviceFormInputs {
    pub(crate) net_host: Entity<TextInput>,
    pub(crate) net_port: Entity<TextInput>,
    pub(crate) net_key: Entity<TextInput>,
    pub(crate) net_remove_armed: Option<(String, Instant)>,
}

impl DeviceFormInputs {
    pub(crate) fn new(cx: &mut gpui::App, _settings: &AppSettings) -> Self {
        let net_host =
            cx.new(|cx| TextInput::new("主机，如 192.168.1.20", "", cx).font_size(px(11.5)));
        let net_port = cx.new(|cx| {
            TextInput::new("端口", "7125", cx)
                .mono()
                .font_size(px(11.5))
        });
        let net_key = cx.new(|cx| {
            TextInput::new("API Key（可选）", "", cx)
                .font_size(px(11.5))
                .masked()
        });
        Self {
            net_host,
            net_port,
            net_key,
            net_remove_armed: None,
        }
    }
}
