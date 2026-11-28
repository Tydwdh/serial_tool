//! 单个插件设置项的控件渲染：按 manifest 的 `kind` 分派。

use egui::{ComboBox, DragValue, Slider, TextEdit};
use serde_json::Value;
use tool_application::plugin::PluginSettingView;

use super::{option_label, option_value};

/// 按 `setting.kind` 渲染单个设置项控件；返回该项的值是否被改动。
pub(super) fn plugin_setting_field_ui(
    ui: &mut egui::Ui,
    plugin_id: &str,
    setting: &PluginSettingView,
    ports: &[String],
    value: &mut Value,
) -> bool {
    match setting.kind.as_str() {
        "boolean" | "bool" | "checkbox" => setting_bool(ui, setting, value),
        "number" => setting_number(ui, setting, value),
        "slider" | "range" => setting_slider(ui, setting, value),
        "select" | "choice" | "enum" | "dropdown" => setting_select(ui, plugin_id, setting, value),
        "serial" | "serial_port" | "comport" => {
            setting_serial(ui, plugin_id, setting, ports, value)
        }
        "textarea" => setting_textarea(ui, setting, value),
        _ => setting_text(ui, setting, value),
    }
}

fn setting_bool(ui: &mut egui::Ui, setting: &PluginSettingView, value: &mut Value) -> bool {
    let mut checked = value.as_bool().unwrap_or(false);
    let changed = ui.checkbox(&mut checked, &setting.title).changed();
    if changed {
        *value = Value::Bool(checked);
    }
    changed
}

fn setting_number(ui: &mut egui::Ui, setting: &PluginSettingView, value: &mut Value) -> bool {
    let min = setting.min.unwrap_or(f64::NEG_INFINITY);
    let max = setting.max.unwrap_or(f64::INFINITY).max(min);
    let mut number = value.as_f64().unwrap_or_default().clamp(min, max);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(&setting.title);
        let mut drag = DragValue::new(&mut number);
        if let Some(step) = setting.step.filter(|step| *step > 0.0) {
            drag = drag.speed(step);
        }
        if min.is_finite() && max.is_finite() {
            drag = drag.range(min..=max);
        }
        changed = ui.add(drag).changed();
    });
    if changed {
        *value = serde_json::json!(number.clamp(min, max));
    }
    changed
}

fn setting_slider(ui: &mut egui::Ui, setting: &PluginSettingView, value: &mut Value) -> bool {
    let min = setting.min.unwrap_or(0.0);
    let max = setting.max.unwrap_or(100.0).max(min);
    let mut number = value.as_f64().unwrap_or(min).clamp(min, max);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(&setting.title);
        let mut slider = Slider::new(&mut number, min..=max);
        if let Some(step) = setting.step.filter(|step| *step > 0.0) {
            slider = slider.step_by(step);
        }
        changed = ui.add(slider).changed();
    });
    if changed {
        *value = serde_json::json!(number);
    }
    changed
}

fn setting_select(
    ui: &mut egui::Ui,
    plugin_id: &str,
    setting: &PluginSettingView,
    value: &mut Value,
) -> bool {
    let mut selected = value.clone();
    let selected_text = setting
        .options
        .iter()
        .find(|option| option_value(option) == selected)
        .map(option_label)
        .unwrap_or_else(|| option_label(&selected));
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(&setting.title);
        ComboBox::from_id_salt(("plugin-setting", plugin_id, &setting.id))
            .selected_text(selected_text)
            .show_ui(ui, |ui| {
                for option in &setting.options {
                    let option_value = option_value(option);
                    if ui
                        .selectable_value(&mut selected, option_value, option_label(option))
                        .changed()
                    {
                        changed = true;
                    }
                }
            });
    });
    if changed {
        *value = selected;
    }
    changed
}

fn setting_serial(
    ui: &mut egui::Ui,
    plugin_id: &str,
    setting: &PluginSettingView,
    ports: &[String],
    value: &mut Value,
) -> bool {
    let mut selected = value.as_str().unwrap_or_default().to_owned();
    let selected_text = if let Some(port) = ports.iter().find(|port| *port == &selected) {
        port.clone()
    } else if ports.is_empty() {
        "无可用串口".to_owned()
    } else {
        "请选择串口".to_owned()
    };
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(&setting.title);
        ComboBox::from_id_salt(("plugin-setting", plugin_id, &setting.id))
            .selected_text(selected_text)
            .show_ui(ui, |ui| {
                if ports.is_empty() {
                    ui.add_enabled(false, egui::Label::new("无可用串口"));
                } else {
                    for port in ports {
                        if ui
                            .selectable_value(&mut selected, port.clone(), port)
                            .changed()
                        {
                            changed = true;
                        }
                    }
                }
            });
    });
    if changed {
        *value = Value::String(selected);
    }
    changed
}

fn setting_textarea(ui: &mut egui::Ui, setting: &PluginSettingView, value: &mut Value) -> bool {
    let mut text = value.as_str().unwrap_or_default().to_owned();
    ui.label(&setting.title);
    let changed = ui
        .add(
            TextEdit::multiline(&mut text)
                .desired_rows(setting.rows.unwrap_or(4).clamp(2, 20))
                .desired_width(ui.available_width()),
        )
        .changed();
    if changed {
        *value = Value::String(text);
    }
    changed
}

fn setting_text(ui: &mut egui::Ui, setting: &PluginSettingView, value: &mut Value) -> bool {
    let mut text = value.as_str().unwrap_or_default().to_owned();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(&setting.title);
        changed = ui.add(TextEdit::singleline(&mut text)).changed();
    });
    if changed {
        *value = Value::String(text);
    }
    changed
}
