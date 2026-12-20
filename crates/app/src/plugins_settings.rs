use super::*;

impl Showcase {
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
            chips.push(
                mini_button(
                    format!("plugin-opt:{plugin_id}:{}:{index}", setting.id),
                    label,
                    active,
                    cx.listener(move |this, _, _, cx| {
                        this.set_plugin_setting_value(&pid, &sid, next.clone());
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        div()
            .flex()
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
            .child(mini_button(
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
            ))
            .child(value_label(format!("{number}")))
            .child(mini_button(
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
            ))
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

    #[cfg(not(target_os = "linux"))]
    fn settings_about_update_section(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("自动更新"))
            .child(self.settings_about_update_card(cx))
            .into_any_element()
    }

    #[cfg(target_os = "linux")]
    fn settings_about_update_section(&self, _cx: &mut Context<Self>) -> AnyElement {
        let _ = &self.update;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("自动更新"))
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(9.))
                    .bg(tool_ui::theme::a(0xFFFFFF04))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("自动更新仅用于 Windows 便携版；Ubuntu 版本请使用 apt / dpkg 升级。"),
            )
            .into_any_element()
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

    #[cfg(not(target_os = "linux"))]
    fn update_status_text(&self) -> String {
        let update = &self.update;
        let latest = update.latest_version.clone();
        if update.checking {
            "正在检查更新…".to_owned()
        } else if let Some(error) = &update.error {
            format!("更新错误：{error}")
        } else if update.downloading {
            format!("正在下载更新… {:.0}%", update.download_progress * 100.0)
        } else if update.downloaded {
            format!("更新包 v{} 已下载，可重启安装", latest.unwrap_or_default())
        } else if update.update_available {
            format!("发现新版本 v{}", latest.unwrap_or_default())
        } else if let Some(version) = &latest {
            format!("当前已是最新版本 v{version}")
        } else {
            "尚未检查更新".to_owned()
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn settings_about_update_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let update = &self.update;
        let downloaded = update.downloaded;
        let available = update.update_available;
        let downloading = update.downloading;
        let can_download =
            available && !downloaded && !downloading && update.download_url.is_some();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(9.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child(self.update_status_text()),
            )
            .children(update.changelog.iter().take(8).map(|line| {
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(format!("· {line}"))
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(ghost_button(
                        "update-check",
                        None,
                        "检查更新",
                        cx.listener(|this, _, _, cx| {
                            this.force_check_update();
                            cx.notify();
                        }),
                    ))
                    .when(can_download, |el| {
                        el.child(primary_button(
                            "update-download",
                            icons::REFRESH,
                            "下载更新",
                            cx.listener(|this, _, _, cx| {
                                this.start_update_download();
                                cx.notify();
                            }),
                        ))
                    })
                    .when(downloaded, |el| {
                        el.child(primary_button(
                            "update-restart",
                            icons::REFRESH,
                            "更新并重启",
                            cx.listener(|this, _, _, cx| {
                                this.update.want_restart = true;
                                cx.notify();
                            }),
                        ))
                    }),
            )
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
                        "再次点击确认；将重置串口参数、发送设置、布局、数据上限、字体与主题"
                    } else {
                        "重置串口参数、发送设置、布局、数据上限、字体与主题"
                    }),
            )
    }

    pub(crate) fn restore_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = AppSettings {
            enabled_plugins: self.settings.enabled_plugins.clone(),
            network_ports: self.settings.network_ports.clone(),
            selected_port: self.settings.selected_port.clone(),
            ..AppSettings::default()
        };
        self.settings = defaults.clone();
        self.window_state.confirm = None;
        self.dock.reset();
        self.serial.port_meta_editor = None;
        self.main_ratio = layout::DEFAULT_MAIN_RATIO;
        self.sender_visible = true;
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
        self.sender.hex_strict = true;
        self.sender.history_index = None;
        self.sender.history_recalled_text = None;
        self.sender.history_saved_input.clear();
        self.sender.line_ending = defaults.line_ending;
        self.sender.periodic_enabled = false;
        self.sender.periodic_next = None;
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
