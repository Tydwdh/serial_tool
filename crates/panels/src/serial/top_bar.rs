//! 共享顶部栏：连接状态 chip、端口选择与打开/关闭/重连按钮。
//!
//! 输入：[`SerialTopBarView`]；输出：[`SerialTopBarAction`] 列表。
//! 不变量：折叠时只渲染 chip；展开状态的任一控件被点击都只上报动作，不直接
//! 修改传输状态。

use egui::Ui;
use egui_material_icons::icons::{
    ICON_CABLE, ICON_CHEVRON_RIGHT, ICON_EXPAND_MORE, ICON_LINK_OFF, ICON_POWER_SETTINGS_NEW,
    ICON_REFRESH,
};
use std::collections::BTreeMap;
use tool_platform::SerialSettings;

use super::{SerialPanel, SerialPortItem, SerialTopBarAction, SerialTopBarView};

impl SerialPanel {
    pub fn top_bar_contents_ui(
        ui: &mut Ui,
        view: &mut SerialTopBarView<'_>,
    ) -> Vec<SerialTopBarAction> {
        let mut actions = Vec::new();
        let connected_label = view
            .connected
            .and_then(|id| view.ports.iter().find(|port| port.id == id))
            .map(|port| port_display_label(port, view.aliases))
            .unwrap_or_else(|| "未连接".to_owned());

        if Self::connection_chip(
            ui,
            &connected_label,
            view.connected.is_some(),
            view.connecting,
            view.settings,
            view.collapsed,
        ) {
            actions.push(SerialTopBarAction::Refresh);
        }

        if !*view.collapsed {
            Self::top_bar_expanded_controls(ui, view, &mut actions);
        }

        if view.show_request_port
            && crate::design::button(ui, ICON_CABLE, "添加设备", crate::design::ButtonKind::Ghost)
                .clicked()
        {
            actions.push(SerialTopBarAction::RequestPort);
        }

        actions
    }

    /// 连接 chip；返回 true 表示用户刚从折叠切回展开（需要刷新端口）。
    fn connection_chip(
        ui: &mut Ui,
        connected_label: &str,
        connected: bool,
        connecting: bool,
        settings: SerialSettings,
        collapsed: &mut bool,
    ) -> bool {
        let state_color = if connecting {
            crate::theme::yellow()
        } else if connected {
            crate::theme::green()
        } else {
            crate::theme::text_dimmed()
        };
        let label_color = if connected {
            crate::theme::text_primary()
        } else {
            crate::theme::text_secondary()
        };
        // Linear 式连接 chip：中性表面 + 状态点，不再用红/绿整块染色。
        let chip = egui::Frame::new()
            .fill(crate::theme::bg_secondary())
            .stroke(egui::Stroke::new(1.0, crate::theme::border()))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(9, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, state_color);
                    ui.label(
                        egui::RichText::new(connected_label)
                            .size(11.5)
                            .strong()
                            .color(label_color),
                    );
                    if connected {
                        ui.label(
                            egui::RichText::new(serial_settings_label(settings))
                                .size(9.5)
                                .color(crate::theme::text_dimmed()),
                        );
                    }
                    let chevron = if *collapsed {
                        ICON_CHEVRON_RIGHT.codepoint
                    } else {
                        ICON_EXPAND_MORE.codepoint
                    };
                    ui.label(
                        egui::RichText::new(chevron)
                            .size(14.0)
                            .color(crate::theme::text_dimmed()),
                    );
                });
            })
            .response
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if chip.clicked() {
            let was_collapsed = *collapsed;
            *collapsed = !*collapsed;
            return was_collapsed;
        }
        false
    }

    fn top_bar_expanded_controls(
        ui: &mut Ui,
        view: &mut SerialTopBarView<'_>,
        actions: &mut Vec<SerialTopBarAction>,
    ) {
        let ports = view.ports;
        let aliases = view.aliases;
        let connected = view.connected;
        let connecting = view.connecting;
        let selected = &mut *view.selected;
        let selected_text = selected
            .as_deref()
            .and_then(|id| ports.iter().find(|port| port.id == id))
            .map(|port| port_display_label(port, aliases))
            .or_else(|| selected.clone())
            .unwrap_or_else(|| {
                if ports.is_empty() {
                    "无可用串口".to_owned()
                } else {
                    "请选择串口".to_owned()
                }
            });
        let combo_response = egui::ComboBox::from_id_salt("shared-top-port")
            .width(120.0)
            .selected_text(selected_text)
            .show_ui(ui, |ui| {
                if ports.is_empty() {
                    ui.add_enabled(false, egui::Label::new("无可用串口"));
                } else {
                    for port in ports {
                        ui.selectable_value(
                            selected,
                            Some(port.id.clone()),
                            port_display_label(port, aliases),
                        );
                    }
                }
            });
        if combo_response.response.clicked() {
            actions.push(SerialTopBarAction::Refresh);
        }

        Self::top_bar_connection_buttons(ui, selected, connected, connecting, actions);
    }

    fn top_bar_connection_buttons(
        ui: &mut Ui,
        selected: &mut Option<String>,
        connected: Option<&str>,
        connecting: bool,
        actions: &mut Vec<SerialTopBarAction>,
    ) {
        let selected_open = selected
            .as_deref()
            .is_some_and(|port| connected == Some(port));
        if !connecting && selected_open {
            if crate::design::icon_button(ui, ICON_REFRESH, "重连").clicked()
                && let Some(port) = selected.clone()
            {
                actions.push(SerialTopBarAction::Reconnect { port });
            }
        } else if connecting {
            ui.add_enabled_ui(false, |ui| {
                let _ = crate::design::button(
                    ui,
                    ICON_POWER_SETTINGS_NEW,
                    "连接中",
                    crate::design::ButtonKind::Ghost,
                );
            });
        } else if let Some(port) = selected.clone() {
            if crate::design::button(
                ui,
                ICON_POWER_SETTINGS_NEW,
                "打开",
                crate::design::ButtonKind::Primary,
            )
            .clicked()
            {
                actions.push(SerialTopBarAction::Connect { port });
            }
        } else {
            let _ = ui.add_enabled(
                false,
                egui::Button::new(crate::design::icon_text(ICON_POWER_SETTINGS_NEW, "打开")),
            );
        }

        let mut close = ui
            .add_enabled_ui(selected_open, |ui| {
                crate::design::button(
                    ui,
                    ICON_LINK_OFF,
                    "关闭",
                    crate::design::ButtonKind::Secondary,
                )
            })
            .inner;
        if !selected_open {
            close = close.on_disabled_hover_text("端口未打开");
        }
        if close.clicked()
            && let Some(port) = selected.clone()
        {
            actions.push(SerialTopBarAction::Disconnect { port });
        }
    }
}

fn port_display_label(port: &SerialPortItem, aliases: &BTreeMap<String, String>) -> String {
    if let Some(alias) = aliases
        .get(&port.id)
        .map(|alias| alias.trim())
        .filter(|alias| !alias.is_empty())
    {
        return format!("{alias} ({})", port.id);
    }
    if port.label.trim().is_empty() || port.label == port.id {
        port.id.clone()
    } else {
        format!("{} ({})", port.label, port.id)
    }
}

fn serial_settings_label(settings: SerialSettings) -> String {
    let parity = match settings.parity {
        tool_platform::SerialParity::None => 'N',
        tool_platform::SerialParity::Odd => 'O',
        tool_platform::SerialParity::Even => 'E',
    };
    format!(
        "{} {}{}{}",
        settings.baud_rate, settings.data_bits, parity, settings.stop_bits
    )
}
