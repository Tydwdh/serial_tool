use std::time::{Duration, Instant};

use gpui::{Context, Div, FontWeight, ParentElement, Styled, div, prelude::*, px};
use tool_application::AppCommand;
use tool_platform::{NetworkSerialConfig, PortId};
use tool_ui::components::mini_button;
use tool_ui::theme::TEXT_SECONDARY;

use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(crate) fn devices_network_port_row(
        &self,
        index: usize,
        config: &NetworkSerialConfig,
        cx: &mut Context<Self>,
    ) -> Div {
        let display = config.display_name();
        let label = self
            .settings
            .port_aliases
            .get(&display)
            .map(|alias| alias.trim())
            .filter(|alias| !alias.is_empty())
            .map(|alias| format!("{alias} ({display})"))
            .unwrap_or_else(|| display.clone());
        let remove_name = display.clone();
        let armed = self
            .device_forms
            .net_remove_armed
            .as_ref()
            .is_some_and(|(name, at)| {
                name == &remove_name && at.elapsed() < Duration::from_secs(3)
            });
        let id = format!("net-remove-{index}");
        let remove_label = label.clone();
        let remove_aria = if armed {
            format!("确认移除网络串口 {remove_label}")
        } else {
            format!("移除网络串口 {remove_label}")
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(label),
            )
            .child(
                mini_button(
                    id,
                    if armed { "确认移除" } else { "移除" },
                    true,
                    cx.listener(move |this, _, _, cx| {
                        let armed = this.device_forms.net_remove_armed.as_ref().is_some_and(
                            |(name, at)| {
                                name == &remove_name && at.elapsed() < Duration::from_secs(3)
                            },
                        );
                        if armed {
                            this.device_forms.net_remove_armed = None;
                            this.remove_network_port(&remove_name, cx);
                        } else {
                            this.device_forms.net_remove_armed =
                                Some((remove_name.clone(), Instant::now()));
                            this.status_message = format!("再次点击确认移除 {remove_name}");
                            cx.notify();
                        }
                    }),
                )
                .aria_label(remove_aria),
            )
    }

    fn remove_network_port(&mut self, remove_name: &str, cx: &mut Context<Self>) {
        self.device_forms.net_remove_armed = None;
        self.settings
            .network_ports
            .retain(|item| item.display_name() != remove_name);
        if self.selected_port.as_deref() == Some(remove_name) {
            self.selected_port = None;
        }
        if self
            .reconnect
            .as_ref()
            .is_some_and(|state| state.port == remove_name)
        {
            self.cancel_auto_reconnect(cx);
        }
        self.persist();
        let _ = self.workbench.dispatch(AppCommand::RemoveNetworkPort {
            port: PortId::new(remove_name.to_owned()),
        });
        let _ = self.workbench.dispatch(AppCommand::Disconnect {
            port: PortId::new(remove_name.to_owned()),
        });
        let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
        self.status_message = format!("已移除 {remove_name}");
        cx.notify();
    }
}
