use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, IntoElement, MouseButton, ParentElement,
    Pixels, Styled, Window, div, prelude::*, px,
};
use tool_application::AppCommand;
use tool_application::query::PluginSummaryView;
use tool_platform::PortId;
use tool_ui::TextInput;
use tool_ui::components::{checkbox, chip, ghost_button, mini_button, section_title};
use tool_ui::theme::{
    BORDER, BORDER_SUBTLE, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use crate::WorkbenchApp;
use crate::app::helpers::value_label;
use crate::app::types::WindowConfirm;
use crate::config::AppSettings;

impl WorkbenchApp {
    pub(crate) fn plugin_open_dir_button(
        &self,
        summary: &PluginSummaryView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = PathBuf::from(&summary.path);
        let open_dir = if path.is_dir() {
            path
        } else {
            path.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        let plugin_name = summary.name.clone();
        mini_button(
            format!("plugin-open-dir:{}", summary.id),
            "打开目录",
            false,
            cx.listener(move |this, _, _, cx| {
                this.plugin_confirm_uninstall = None;
                if let Err(error) = open::that(&open_dir) {
                    this.status_message = format!("打开插件目录失败：{error}");
                }
                cx.notify();
            }),
        )
        .aria_label(format!("打开插件 {plugin_name} 的目录"))
        .into_any_element()
    }

    pub(crate) fn settings_plugins(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let groups = self.workbench.plugin_settings();
        let ports: Vec<String> = self
            .view
            .ports
            .iter()
            .map(|port| port.label.clone())
            .collect();
        let mut cards = Vec::new();
        for (plugin_id, plugin_name, settings) in groups {
            if settings.is_empty() {
                continue;
            }
            cards.push(self.plugin_settings_card(&plugin_id, &plugin_name, &settings, &ports, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("插件设置"))
            .when(cards.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(tool_ui::theme::c(TEXT_MUTED))
                        .child("暂无插件设置"),
                )
            })
            .children(cards)
    }

    fn plugin_settings_card(
        &mut self,
        plugin_id: &str,
        plugin_name: &str,
        settings: &[tool_application::query::PluginSettingView],
        ports: &[String],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut fields = Vec::new();
        for setting in settings {
            fields.push(self.plugin_setting_field(plugin_id, setting, ports, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(9.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .text_size(px(12.))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(format!("{plugin_name} 设置")),
            )
            .children(fields)
            .into_any_element()
    }

    fn plugin_setting_field(
        &mut self,
        plugin_id: &str,
        setting: &tool_application::query::PluginSettingView,
        ports: &[String],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("{plugin_id}\0{}", setting.id);
        let current =
            self.workbench
                .plugin_setting_value(plugin_id, &setting.id, setting.default.clone());
        let label = div()
            .w(px(160.))
            .text_size(px(11.5))
            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
            .child(setting.title.clone());
        let control = match setting.kind.as_str() {
            "boolean" | "bool" | "checkbox" => {
                self.plugin_setting_bool(plugin_id, setting, &current, cx)
            }
            "select" | "choice" | "enum" | "dropdown" | "serial" | "serial_port" | "comport" => {
                self.plugin_setting_select(plugin_id, setting, &current, ports, cx)
            }
            "number" | "slider" | "range" => {
                self.plugin_setting_number(plugin_id, setting, &current, cx)
            }
            _ => self.plugin_setting_text(setting, &current, &key, cx),
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(label)
            .child(control);
        let mut column = div().flex().flex_col().gap(px(4.)).child(row);
        if let Some(description) = setting.description.as_deref() {
            column = column.child(
                div()
                    .pl(px(168.))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(description.to_owned()),
            );
        }
        column.into_any_element()
    }

    fn plugin_setting_bool(
        &self,
        plugin_id: &str,
        setting: &tool_application::query::PluginSettingView,
        current: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checked = current.as_bool().unwrap_or(false);
        let pid = plugin_id.to_owned();
        let sid = setting.id.clone();
        checkbox(
            format!("plugin-setting-bool:{plugin_id}:{}", setting.id),
            if checked { "已启用" } else { "未启用" },
            checked,
            cx.listener(move |this, _, _, cx| {
                this.set_plugin_setting_value(&pid, &sid, serde_json::Value::Bool(!checked));
                cx.notify();
            }),
        )
        .into_any_element()
    }

    fn plugin_setting_options(
        setting: &tool_application::query::PluginSettingView,
        ports: &[String],
    ) -> Vec<(String, serde_json::Value)> {
        if matches!(setting.kind.as_str(), "serial" | "serial_port" | "comport") {
            ports
                .iter()
                .map(|port| (port.clone(), serde_json::Value::String(port.clone())))
                .collect()
        } else {
            setting
                .options
                .iter()
                .map(|option| {
                    let value = option
                        .get("value")
                        .cloned()
                        .unwrap_or_else(|| option.clone());
                    let label = option
                        .get("label")
                        .or_else(|| option.get("title"))
                        .and_then(|value| value.as_str())
                        .map(str::to_owned)
                        .or_else(|| option.as_str().map(str::to_owned))
                        .unwrap_or_else(|| value.to_string());
                    (label, value)
                })
                .collect()
        }
    }

    fn plugin_setting_select(
        &self,
        plugin_id: &str,
        setting: &tool_application::query::PluginSettingView,
        current: &serde_json::Value,
        ports: &[String],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options = Self::plugin_setting_options(setting, ports);
        let mut chips = Vec::new();
        for (index, (label, value)) in options.into_iter().enumerate() {
            let active = &value == current;
            let pid = plugin_id.to_owned();
            let sid = setting.id.clone();
            let next = value.clone();
            let aria_label = if active {
                format!("{label}，当前")
            } else {
                format!("选择 {label}")
            };
            chips.push(
                chip(
                    format!("plugin-opt:{plugin_id}:{}:{index}", setting.id),
                    label,
                    active,
                    cx.listener(move |this, _, _, cx| {
                        this.set_plugin_setting_value(&pid, &sid, next.clone());
                        cx.notify();
                    }),
                )
                .aria_label(aria_label)
                .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_wrap()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(4.))
            .children(chips)
            .into_any_element()
    }

    fn plugin_setting_number(
        &self,
        plugin_id: &str,
        setting: &tool_application::query::PluginSettingView,
        current: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let number = current.as_f64().unwrap_or_default();
        let min = setting.min.unwrap_or(f64::NEG_INFINITY);
        let max = setting.max.unwrap_or(f64::INFINITY).max(min);
        let step = setting.step.filter(|step| *step > 0.0).unwrap_or(1.0);
        let pid_dec = plugin_id.to_owned();
        let sid_dec = setting.id.clone();
        let pid_inc = plugin_id.to_owned();
        let sid_inc = setting.id.clone();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                mini_button(
                    format!("plugin-num-dec:{plugin_id}:{}", setting.id),
                    "−",
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.set_plugin_setting_value(
                            &pid_dec,
                            &sid_dec,
                            serde_json::json!((number - step).clamp(min, max)),
                        );
                        cx.notify();
                    }),
                )
                .aria_label(format!("减小 {}", setting.title)),
            )
            .child(value_label(format!("{number}")))
            .child(
                mini_button(
                    format!("plugin-num-inc:{plugin_id}:{}", setting.id),
                    "+",
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.set_plugin_setting_value(
                            &pid_inc,
                            &sid_inc,
                            serde_json::json!((number + step).clamp(min, max)),
                        );
                        cx.notify();
                    }),
                )
                .aria_label(format!("增大 {}", setting.title)),
            )
            .into_any_element()
    }

    fn plugin_setting_text(
        &mut self,
        setting: &tool_application::query::PluginSettingView,
        current: &serde_json::Value,
        key: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = current.as_str().unwrap_or_default().to_owned();
        let multiline = setting.kind == "textarea";
        let entity = if let Some(entity) = self.plugin_setting_inputs.get(key) {
            entity.clone()
        } else {
            let title = setting.title.clone();
            let initial = text.clone();
            let entity = cx.new(|cx| {
                let input = TextInput::new(title, initial.clone(), cx).font_size(px(11.5));
                if multiline { input.multiline() } else { input }
            });
            self._subscriptions.push(cx.observe(&entity, |this, _, cx| {
                this.wake.notify();
                cx.notify();
            }));
            self.plugin_setting_inputs
                .insert(key.to_owned(), entity.clone());
            self.plugin_setting_input_cache
                .insert(key.to_owned(), initial);
            entity
        };
        if multiline {
            let rows = setting.rows.unwrap_or(3).clamp(1, 8);
            return self
                .plugin_setting_textarea_box(entity, px(260.), rows, cx)
                .into_any_element();
        }
        self.input_box(entity, px(260.), cx).into_any_element()
    }

    fn plugin_setting_textarea_box(
        &self,
        entity: Entity<TextInput>,
        width: Pixels,
        rows: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus_entity = entity.clone();
        div()
            .flex()
            .items_start()
            .w(width)
            .h(px(rows as f32 * 16.5 + 10.0))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_this, _, window, cx| {
                    let handle = focus_entity.focus_handle(cx);
                    window.focus(&handle, cx);
                    window.prevent_default();
                }),
            )
            .child(entity)
    }

    pub(crate) fn set_plugin_setting_value(
        &mut self,
        plugin_id: &str,
        setting_id: &str,
        value: serde_json::Value,
    ) {
        if let Err(error) = self
            .workbench
            .set_plugin_setting(plugin_id, setting_id, value)
        {
            self.status_message = format!("保存插件设置失败：{error}");
        } else {
            self.status_message = "插件设置已保存".to_owned();
        }
    }

    pub(crate) fn settings_about(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("关于"))
            .child(self.settings_about_repo_row(cx))
            .child(self.settings_about_update_section(cx))
            .child(section_title("恢复默认"))
            .child(self.settings_about_restore_row(cx))
    }

    fn settings_about_repo_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let repository = env!("CARGO_PKG_REPOSITORY");
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(12.))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(format!(
                        "硬件调试工作台 v{} · GPUI",
                        env!("CARGO_PKG_VERSION")
                    )),
            )
            .child(mini_button(
                "about-repo",
                "打开仓库",
                false,
                cx.listener(move |this, _, _, cx| {
                    if let Err(error) = open::that(repository) {
                        this.status_message = format!("打开仓库失败：{error}");
                    }
                    cx.notify();
                }),
            ))
    }

    fn settings_about_restore_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let armed = self.window_confirm_armed(WindowConfirm::RestoreDefaults);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(ghost_button(
                "restore-defaults",
                None,
                if armed {
                    "确认恢复默认设置"
                } else {
                    "恢复默认设置"
                },
                cx.listener(|this, _, window, cx| {
                    if this.arm_or_confirm_window_action(
                        WindowConfirm::RestoreDefaults,
                        "再次点击“确认恢复默认设置”以重置（3 秒内有效）",
                    ) {
                        this.restore_defaults(window, cx);
                    }
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(if armed { RED } else { TEXT_FAINT }))
                    .child(if armed {
                        "再次点击确认；重置参数/发送/布局/字体/主题，保留连接配置与历史"
                    } else {
                        "重置参数/发送/布局/字体/主题，保留连接配置与历史"
                    }),
            )
    }

    pub(crate) fn restore_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = defaults_preserving_connections(&self.settings);
        self.ssh_panel
            .update(cx, |panel, cx| panel.disconnect_panel(cx));
        self.apply_ssh_deferred(cx);
        self.connection_mode = defaults.connection_mode;
        self.settings = defaults.clone();
        self.window_state.confirm = None;
        self.close_sender_history(cx);
        self.sender_error = None;
        self.dock.reset();
        self.serial.port_meta_editor = None;
        self.layout_menu.open = false;
        self.dragging_tab = None;
        self.resize = None;
        self.reconnect = None;
        self.serial.baud_rate = defaults.baud_rate.clone();
        self.serial.data_bits = defaults.data_bits.clone();
        self.serial.stop_bits = defaults.stop_bits.clone();
        self.serial.parity = defaults.parity.clone();
        self.serial.auto_reconnect = defaults.auto_reconnect;
        self.serial.dtr = true;
        self.serial.rts = true;
        self.sender.hex_mode = defaults.sender_hex;
        self.sync_sender_placeholder(cx);
        self.sender.hex_strict = true;
        self.sender.history_index = None;
        self.sender.history_recalled_text = None;
        self.sender.history_saved_input.clear();
        self.sender.line_ending = defaults.line_ending;
        self.sender.periodic_enabled = false;
        self.sender.periodic_next = None;
        self.sender.periodic_count = 0;
        self.terminal.set_limits(defaults.terminal_max_entries);
        self.logs.set_limits(defaults.log_max_entries);
        self.terminal.dirty_visible = true;
        self.logs.dirty_visible = true;
        self.terminal.rebuild_visible();
        self.logs.rebuild_visible();
        self.proxy_input.update(cx, |input, cx| {
            input.set_value(String::new(), window, cx);
        });
        self.periodic_input.update(cx, |input, cx| {
            input.set_value(defaults.periodic_interval_ms.clone(), window, cx);
        });
        tool_ui::theme::reset_theme();
        self.apply_serial_settings();
        if let Some(port) = self.connected_port() {
            let port = PortId::new(port);
            let _ = self.workbench.dispatch(AppCommand::SetDtr {
                port: port.clone(),
                value: true,
            });
            let _ = self
                .workbench
                .dispatch(AppCommand::SetRts { port, value: true });
        }
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMaxEntries {
            max: defaults.terminal_max_entries,
        });
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMergeWindow {
            ms: defaults.terminal_merge_window_ms,
        });
        self.persist();
        self.status_message = "已恢复默认设置".to_owned();
    }
}

fn defaults_preserving_connections(current: &AppSettings) -> AppSettings {
    AppSettings {
        enabled_plugins: current.enabled_plugins.clone(),
        network_ports: current.network_ports.clone(),
        selected_port: current.selected_port.clone(),
        ssh_ports: current.ssh_ports.clone(),
        selected_ssh_profile: current.selected_ssh_profile.clone(),
        send_history: current.send_history.clone(),
        port_aliases: current.port_aliases.clone(),
        port_groups: current.port_groups.clone(),
        port_profiles: current.port_profiles.clone(),
        ..AppSettings::default()
    }
}

#[cfg(test)]
mod tests {
    use super::defaults_preserving_connections;
    use crate::config::{AppSettings, ConnectionMode};
    use tool_core::SshSerialConfig;

    #[test]
    fn restore_defaults_keeps_saved_connection_profiles_but_resets_preferences() {
        let profile = SshSerialConfig {
            host: "172.18.30.90".into(),
            username: "root".into(),
            ..SshSerialConfig::default()
        };
        let current = AppSettings {
            selected_port: Some("COM3".into()),
            connection_mode: ConnectionMode::Ssh,
            selected_ssh_profile: Some("root@172.18.30.90".into()),
            enabled_plugins: vec!["demo".into()],
            ssh_ports: vec![profile.clone()],
            send_history: vec!["help".into(), "status".into()],
            port_aliases: std::collections::BTreeMap::from([("COM3".into(), "主板".into())]),
            port_groups: std::collections::BTreeMap::from([("COM3".into(), "台架".into())]),
            port_profiles: std::collections::BTreeMap::from([(
                "COM3".into(),
                crate::config::SerialProfile {
                    baud_rate: "921600".into(),
                    ..Default::default()
                },
            )]),
            baud_rate: "921600".into(),
            monospace_font_size: 20.0,
            network_proxy_url: "http://127.0.0.1:8080".into(),
            ..AppSettings::default()
        };
        let restored = defaults_preserving_connections(&current);
        assert_eq!(restored.selected_port, current.selected_port);
        assert_eq!(restored.enabled_plugins, current.enabled_plugins);
        assert_eq!(restored.ssh_ports, vec![profile]);
        assert_eq!(restored.selected_ssh_profile, current.selected_ssh_profile);
        assert_eq!(restored.send_history, current.send_history);
        assert_eq!(restored.port_aliases, current.port_aliases);
        assert_eq!(restored.port_groups, current.port_groups);
        assert_eq!(restored.port_profiles, current.port_profiles);
        assert_eq!(restored.connection_mode, ConnectionMode::Serial);
        assert_ne!(restored.baud_rate, current.baud_rate);
        assert_ne!(restored.monospace_font_size, current.monospace_font_size);
        assert!(restored.network_proxy_url.is_empty());
    }
}
