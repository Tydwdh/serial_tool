//! 共用的插件设置表单。
//!
//! Native 与 Web 运行时在持久化和 Lua 更新机制上各不相同，但由 manifest 驱动
//! 的设置表单是同一份 UI。JSON 的编辑逻辑留在这里，浏览器端就不会长出第二套
//! 表单渲染器——那套渲染器总会带着略有出入的默认值、取值范围和选项处理。
//!
//! 单个设置项的控件渲染见 `field.rs`；本文件保留卡片外壳与选项文案转换。

mod field;

use serde_json::Value;
use std::collections::BTreeMap;
use tool_application::plugin::PluginSettingView;

use crate::design;
use egui_material_icons::icons::ICON_APPS;

use field::plugin_setting_field_ui;

/// 由应用组合根提供的可变设置状态。
pub struct PluginSettingsView<'a> {
    pub plugin_id: &'a str,
    pub plugin_name: &'a str,
    pub settings: &'a [PluginSettingView],
    pub ports: &'a [String],
    pub values: &'a mut BTreeMap<String, Value>,
}

/// 在任意平台上用同一张卡片渲染一个插件的设置项。
///
/// 返回值为 true 表示至少有一个值被改动过；持久化与运行期通知仍由调用方负责。
pub fn plugin_settings_ui(ui: &mut egui::Ui, view: &mut PluginSettingsView<'_>) -> bool {
    if view.settings.is_empty() {
        return false;
    }

    let mut changed = false;
    design::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        design::section_header(ui, ICON_APPS, format!("{} 设置", view.plugin_name));
        ui.separator();

        for setting in view.settings {
            // 先把值取出、渲染完再写回：控件要 &mut Value，而 view.settings 仍在被借用
            let mut value = view
                .values
                .remove(&setting.id)
                .unwrap_or_else(|| setting.default.clone());
            let field_changed =
                plugin_setting_field_ui(ui, view.plugin_id, setting, view.ports, &mut value);
            if let Some(description) = setting.description.as_deref() {
                ui.small(description);
            }
            view.values.insert(setting.id.clone(), value);
            changed |= field_changed;
        }
    });
    changed
}

/// 选项的值：对象取 `value` 字段，标量取自身。
fn option_value(option: &Value) -> Value {
    option
        .get("value")
        .cloned()
        .unwrap_or_else(|| option.clone())
}

/// 选项的显示文案：`label` > `title` > 字符串本身 > 值。
fn option_label(option: &Value) -> String {
    if let Some(label) = option.get("label").and_then(Value::as_str) {
        return label.to_owned();
    }
    if let Some(title) = option.get("title").and_then(Value::as_str) {
        return title.to_owned();
    }
    if let Some(text) = option.as_str() {
        return text.to_owned();
    }
    option_value(option).to_string()
}

#[cfg(test)]
mod tests {
    use super::{option_label, option_value};
    use serde_json::json;

    #[test]
    fn option_helpers_support_manifest_objects_and_scalars() {
        let object = json!({"value": "fast", "label": "快速"});
        assert_eq!(option_value(&object), json!("fast"));
        assert_eq!(option_label(&object), "快速");
        assert_eq!(option_value(&json!("slow")), json!("slow"));
        assert_eq!(option_label(&json!("slow")), "slow");
    }
}
