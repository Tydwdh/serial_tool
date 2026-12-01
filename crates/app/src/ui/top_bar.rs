//! 顶栏：串口选择/连接、设备与插件入口、更多菜单与浮动配置页。

use eframe::egui;
use egui_material_icons::icons::{ICON_CANCEL, ICON_REFRESH};
use std::collections::BTreeMap;
use tool_panels::design;
use tool_panels::{SerialPanel, SerialTopBarAction, SerialTopBarView, theme};

use crate::app::WorkbenchApp;
use crate::reconnect::RECONNECT_MAX_ATTEMPTS;
use crate::state::StatusLevel;
use crate::workbench_app::ConfigPage;

impl WorkbenchApp {
    /// 「更多」里的配置页是浮动窗口：再次点击同一项即关闭。
    fn toggle_config_overlay(&mut self, page: ConfigPage) {
        self.config_overlay = if self.config_overlay == Some(page) {
            None
        } else {
            Some(page)
        };
    }

    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui) {
        let selected_before = self.serial.selected_port.clone();
        let ports = self.native_port_items();
        let aliases: BTreeMap<String, String> = self
            .serial
            .port_aliases
            .iter()
            .map(|(port, alias)| (port.clone(), alias.clone()))
            .collect();
        let connected = selected_before.as_deref().and_then(|port| {
            self.workbench
                .transport_status(port)
                .open
                .then(|| port.to_owned())
        });
        let connecting = selected_before
            .as_deref()
            .is_some_and(|port| self.workbench.transport_status(port).connecting);
        let previous_settings = self.workbench.serial_settings();
        let mut settings = previous_settings;
        let mut selected_port = selected_before.clone();
        let mut serial_actions = Vec::new();
        design::toolbar(ui, |ui| {
            let mut view = SerialTopBarView {
                ports: &ports,
                aliases: &aliases,
                selected: &mut selected_port,
                connected: connected.as_deref(),
                connecting,
                settings: &mut settings,
                show_request_port: false,
            };
            serial_actions = SerialPanel::top_bar_contents_ui(ui, &mut view);
            self.top_bar_reconnect_status(ui);
            ui.separator();
            self.ui_contribution_slot(ui, "top_bar.left");

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("更多", |ui| {
                    if ui.button("设置").clicked() {
                        self.toggle_config_overlay(ConfigPage::Settings);
                        ui.close();
                    }
                    if ui.button("插件").clicked() {
                        self.toggle_config_overlay(ConfigPage::Plugins);
                        ui.close();
                    }
                });
                if ui.button("设备").clicked() {
                    let visible = self.panels.right_visible();
                    self.panels.set_right_visible(!visible);
                    if let Err(error) = self.save_config() {
                        log::warn!("save_config failed: {error}");
                    }
                }
                self.ui_contribution_slot(ui, "top_bar.right");
            });
        });
        if selected_port != selected_before
            && let Some(new_port) = selected_port.as_deref()
        {
            self.switch_port_selection(selected_before.as_deref(), new_port);
        }
        if settings != previous_settings {
            self.apply_serial_settings(settings);
        }
        if let Some(action) = serial_actions.into_iter().next() {
            self.handle_serial_top_bar_action(action);
        }
    }

    /// 顶栏参数改动：先同步 UI 状态，再派发到应用层。
    fn apply_serial_settings(&mut self, settings: tool_platform::SerialSettings) {
        self.serial.baud_rate = settings.baud_rate.to_string();
        self.serial.data_bits = settings.data_bits.to_string();
        self.serial.stop_bits = settings.stop_bits.to_string();
        self.serial.parity = match settings.parity {
            tool_platform::SerialParity::None => "none",
            tool_platform::SerialParity::Odd => "odd",
            tool_platform::SerialParity::Even => "even",
        }
        .to_owned();
        if let Err(error) = self
            .workbench
            .dispatch(tool_application::AppCommand::SetSerialSettings { settings })
        {
            self.set_status_force(StatusLevel::Error, error.to_string());
        }
    }
    fn top_bar_reconnect_status(&mut self, ui: &mut egui::Ui) {
        let pending = self
            .serial
            .reconnects
            .display(self.serial.selected_port.as_deref())
            .cloned();
        if let Some(pending) = pending {
            let now = tool_core::now_timestamp_ms() as f64 / 1000.0;
            let remaining = (pending.next_try_at - now).max(0.0);
            let extra = self.serial.reconnects.len().saturating_sub(1);
            let mut label = format!(
                "{} 重连中 {} {:.1}s ({}/{})",
                ICON_REFRESH.codepoint,
                pending.port,
                remaining,
                pending.attempts + 1,
                RECONNECT_MAX_ATTEMPTS
            );
            if extra > 0 {
                label.push_str(&format!(" +{extra}"));
            }
            ui.label(egui::RichText::new(label).color(theme::yellow()))
                .on_hover_text("点击 × 取消这个端口的自动重连");
            if design::icon_button(ui, ICON_CANCEL, "取消重连").clicked() {
                self.cancel_auto_reconnect(&pending.port, "已取消自动重连 ");
            }
        }
    }
    fn handle_serial_top_bar_action(&mut self, action: SerialTopBarAction) {
        match action {
            SerialTopBarAction::Refresh => self.refresh_ports_silent(),
            SerialTopBarAction::RequestPort => self.refresh_ports_silent(),
            SerialTopBarAction::Connect { port } => {
                if self.serial.selected_port.as_deref() != Some(port.as_str()) {
                    let old_port = self.serial.selected_port.clone();
                    self.switch_port_selection(old_port.as_deref(), &port);
                }
                self.open_selected_port();
            }
            SerialTopBarAction::Disconnect { port } => {
                self.cancel_pending_port_open_notice(&port);
                match self
                    .workbench
                    .dispatch(tool_application::AppCommand::Disconnect {
                        port: tool_platform::PortId::new(port.clone()),
                    }) {
                    Ok(tool_application::CommandOutcome::Pending { .. }) => {
                        self.set_status(StatusLevel::Info, format!("正在关闭 {port}..."));
                    }
                    Ok(tool_application::CommandOutcome::Done) => {}
                    Err(error) => self.set_status(StatusLevel::Error, error.to_string()),
                }
            }
            SerialTopBarAction::Reconnect { port } => {
                if self.serial.selected_port.as_deref() != Some(port.as_str()) {
                    let old_port = self.serial.selected_port.clone();
                    self.switch_port_selection(old_port.as_deref(), &port);
                }
                self.reconnect_selected_port();
            }
        }
    }
}
