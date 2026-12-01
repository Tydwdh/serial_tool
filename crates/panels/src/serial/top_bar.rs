//! 共享顶部栏：端口选择、打开/关闭/重连按钮与串口参数。
//!
//! 输入：[`SerialTopBarView`]；输出：[`SerialTopBarAction`] 列表。
//! 不变量：任一控件被点击都只上报动作，不直接修改传输状态；串口打开或
//! 连接中时线路参数只读——这些值在打开端口时生效，此时改动会让界面显示
//! 与实际线路不一致。

use egui::Ui;
use egui_material_icons::icons::{
    ICON_CABLE, ICON_LINK_OFF, ICON_POWER_SETTINGS_NEW, ICON_REFRESH,
};
use std::collections::BTreeMap;
use tool_platform::{SerialParity, SerialSettings};

use super::{
    BAUD_RATES, DATA_BITS, STOP_BITS, SerialPanel, SerialPortItem, SerialTopBarAction,
    SerialTopBarView,
};

impl SerialPanel {
    pub fn top_bar_contents_ui(
        ui: &mut Ui,
        view: &mut SerialTopBarView<'_>,
    ) -> Vec<SerialTopBarAction> {
        let mut actions = Vec::new();

        Self::port_controls(ui, view, &mut actions);

        let settings_locked = view.connected.is_some() || view.connecting;
        Self::settings_controls(ui, &mut *view.settings, settings_locked);

        if view.show_request_port
            && crate::design::button(ui, ICON_CABLE, "添加设备", crate::design::ButtonKind::Ghost)
                .clicked()
        {
            actions.push(SerialTopBarAction::RequestPort);
        }

        actions
    }

    /// 串口线路参数。端口打开或连接中时整组禁用；hover 给出原因。
    fn settings_controls(ui: &mut Ui, settings: &mut SerialSettings, locked: bool) {
        let response = ui
            .add_enabled_ui(!locked, |ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    setting_combo(
                        ui,
                        "波特率",
                        "top-bar-baud-rate",
                        76.0,
                        &mut settings.baud_rate,
                        BAUD_RATES
                            .iter()
                            .map(|rate| (*rate, rate.to_string()))
                            .collect(),
                    );
                    setting_combo(
                        ui,
                        "数据位",
                        "top-bar-data-bits",
                        42.0,
                        &mut settings.data_bits,
                        DATA_BITS
                            .iter()
                            .map(|bits| (*bits, bits.to_string()))
                            .collect(),
                    );
                    setting_combo(
                        ui,
                        "停止位",
                        "top-bar-stop-bits",
                        42.0,
                        &mut settings.stop_bits,
                        STOP_BITS
                            .iter()
                            .map(|bits| (*bits, bits.to_string()))
                            .collect(),
                    );
                    setting_combo(
                        ui,
                        "校验",
                        "top-bar-parity",
                        50.0,
                        &mut settings.parity,
                        vec![
                            (SerialParity::None, "无".to_owned()),
                            (SerialParity::Odd, "奇".to_owned()),
                            (SerialParity::Even, "偶".to_owned()),
                        ],
                    );
                });
            })
            .response;
        if locked {
            response.on_hover_text("串口打开时不可修改参数，请先关闭端口");
        }
    }

    fn port_controls(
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

/// 一个带小标签的参数下拉。`options` 是（值，显示文本）对。
fn setting_combo<T: PartialEq + Copy>(
    ui: &mut Ui,
    label: &str,
    id: &str,
    width: f32,
    value: &mut T,
    options: Vec<(T, String)>,
) {
    let selected = options
        .iter()
        .find(|(option, _)| option == value)
        .map(|(_, text)| text.clone())
        .unwrap_or_default();
    ui.label(
        egui::RichText::new(label)
            .size(10.5)
            .color(crate::theme::text_secondary()),
    );
    crate::design::combo_slot(ui, width, |ui| {
        egui::ComboBox::from_id_salt(id)
            .width(width)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (option, text) in options {
                    ui.selectable_value(value, option, text);
                }
            });
    });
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
