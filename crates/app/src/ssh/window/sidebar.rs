//! Saved-profile list and connection form for the dockable SSH panel.

use std::time::{Duration, Instant};

use gpui::{
    Context, Div, Entity, Focusable, FontWeight, IntoElement, MouseButton, ParentElement, Pixels,
    Role, Stateful, Styled, Window, div, prelude::*, px,
};
use tool_core::{SshSerialConfig, SshTransport};
use tool_ui::TextInput;
use tool_ui::components::{ghost_button, mini_button};
use tool_ui::icons;

use crate::app::helpers::tooltip_view;

use super::SshTerminalPanel;

impl SshTerminalPanel {
    pub(super) fn input_box(
        entity: Entity<TextInput>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus_entity = entity.clone();
        div()
            .flex()
            .items_center()
            .w(width)
            .h(px(28.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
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

    pub(super) fn labeled_input(
        &self,
        label: &'static str,
        entity: Entity<TextInput>,
        cx: &mut Context<Self>,
    ) -> Div {
        self.labeled_input_width(label, entity, px(284.), cx)
    }

    pub(super) fn labeled_input_width(
        &self,
        label: &'static str,
        entity: Entity<TextInput>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .w(width)
            .child(
                div()
                    .text_size(px(9.5))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                    .child(label),
            )
            .child(Self::input_box(entity, width, cx))
    }

    pub(super) fn set_transport(&mut self, transport: SshTransport, cx: &mut Context<Self>) {
        if self.form.transport == transport {
            return;
        }
        self.form.transport = transport;
        self.error = None;
        self.reset_password_visibility(cx);
        cx.notify();
    }

    pub(super) fn focus_form_error(
        &self,
        error: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = if error.contains("波特率") {
            &self.form.serial_baud_rate
        } else if error.contains("串口") {
            &self.form.serial_port
        } else if error.contains("端口") {
            &self.form.port
        } else if error.contains("用户名") {
            &self.form.username
        } else if error.contains("名称") {
            &self.form.name
        } else if error.contains("私钥") {
            &self.form.key_path
        } else if error.contains("远程命令") {
            &self.form.remote_command
        } else if error.contains("密码") {
            &self.form.password
        } else {
            &self.form.host
        };
        let handle = input.focus_handle(cx);
        window.focus(&handle, cx);
    }

    pub(crate) fn set_key_path_from_browser(&mut self, path: String, cx: &mut Context<Self>) {
        let status = format!("已选择 SSH 私钥：{path}");
        self.form
            .key_path
            .update(cx, |input, cx| input.set_text_silent(path, cx));
        self.error = None;
        self.report_status(status, cx);
        cx.notify();
    }

    pub(super) fn reset_password_visibility(&mut self, cx: &mut Context<Self>) {
        if self.password_visible {
            self.password_visible = false;
            self.form
                .password
                .update(cx, |input, cx| input.set_masked(true, cx));
        }
    }

    fn toggle_password_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.password_visible = !self.password_visible;
        let masked = !self.password_visible;
        self.form
            .password
            .update(cx, |input, cx| input.set_masked(masked, cx));
        let handle = self.form.password.focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(super) fn render_password_field(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .w(px(284.))
            .child(
                div()
                    .text_size(px(9.5))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                    .child("登录密码"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(Self::input_box(self.form.password.clone(), px(240.), cx))
                    .child(
                        mini_button(
                            "ssh-password-toggle",
                            if self.password_visible {
                                "隐藏"
                            } else {
                                "显示"
                            },
                            false,
                            cx.listener(|this, _, window, cx| {
                                this.toggle_password_visibility(window, cx);
                            }),
                        )
                        .aria_label(if self.password_visible {
                            "隐藏登录密码明文"
                        } else {
                            "显示登录密码明文"
                        })
                        .tooltip(tooltip_view(
                            if self.password_visible {
                                "隐藏登录密码明文"
                            } else {
                                "显示登录密码明文"
                            }
                            .to_owned(),
                        )),
                    ),
            )
    }

    pub(super) fn load_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(config) = self.profiles.get(index).cloned() else {
            return;
        };
        self.reset_password_visibility(cx);
        self.editing_profile = Some(index);
        self.form.transport = config.transport;
        let values = [
            (&self.form.name, config.name.clone()),
            (&self.form.host, config.host.clone()),
            (&self.form.port, config.port.to_string()),
            (&self.form.username, config.username.clone()),
            (
                &self.form.password,
                config.password.clone().unwrap_or_default(),
            ),
            (&self.form.key_path, config.key_path.clone()),
            (&self.form.remote_command, config.remote_command.clone()),
            (&self.form.serial_port, config.serial_port.clone()),
            (
                &self.form.serial_baud_rate,
                config.serial_baud_rate.to_string(),
            ),
        ];
        for (input, value) in values {
            let input = input.clone();
            input.update(cx, |input, cx| input.set_text_silent(value, cx));
        }
        self.status = format!("已载入 {}", config.display_name());
        self.error = None;
        self.confirm_delete = None;
        cx.notify();
    }

    pub(crate) fn restore_profile_by_name(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(index) = self
            .profiles
            .iter()
            .position(|profile| profile.display_name() == name)
        {
            self.load_profile(index, cx);
        }
    }

    pub(crate) fn selected_profile_name(&self) -> Option<String> {
        self.editing_profile
            .and_then(|index| self.profiles.get(index))
            .map(tool_core::SshSerialConfig::display_name)
    }

    fn select_profile(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(config) = self.profiles.get(index).cloned() else {
            return;
        };
        self.load_profile(index, cx);
        self.publish_mode(cx);
        let kind = if config.is_serial() {
            "串口控制台"
        } else {
            "SSH 连接"
        };
        self.report_status(format!("已选择{kind} {}", config.display_name()), cx);
    }

    pub(super) fn reset_form(&mut self, cx: &mut Context<Self>) {
        self.reset_password_visibility(cx);
        self.editing_profile = None;
        self.form.transport = SshTransport::Network;
        let values = [
            (&self.form.name, String::new()),
            (&self.form.host, String::new()),
            (&self.form.port, "22".to_owned()),
            (&self.form.username, String::new()),
            (&self.form.password, String::new()),
            (&self.form.key_path, String::new()),
            (&self.form.remote_command, String::new()),
            (&self.form.serial_port, String::new()),
            (&self.form.serial_baud_rate, "115200".to_owned()),
        ];
        for (input, value) in values {
            let input = input.clone();
            input.update(cx, |input, cx| input.set_text_silent(value, cx));
        }
        self.error = None;
        self.confirm_delete = None;
        self.publish_mode(cx);
        self.report_status("新建 SSH / 串口连接", cx);
        cx.notify();
    }

    fn save_profile_from_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (config, profile_index) = match self.build_form_config(cx) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.clone());
                self.focus_form_error(&error, window, cx);
                let kind = if self.form.transport == SshTransport::Serial {
                    "串口控制台配置无效"
                } else {
                    "SSH 配置无效"
                };
                self.report_status(format!("{kind}：{error}"), cx);
                cx.notify();
                return;
            }
        };
        let changed = profile_index.is_some_and(|index| self.profiles[index].ne(&config));
        let index = if let Some(index) = profile_index {
            self.profiles[index] = config.clone();
            index
        } else {
            self.profiles.push(config.clone());
            self.profiles.len() - 1
        };
        self.active_profile = active_profile_after_save(
            self.active_profile,
            index,
            changed,
            self.connected || self.connecting,
        );
        self.editing_profile = Some(index);
        self.error = None;
        self.confirm_delete = None;
        self.reset_password_visibility(cx);
        self.sync_profiles(cx);
        self.publish_mode(cx);
        let kind = if config.is_serial() {
            "串口控制台"
        } else {
            "SSH 连接"
        };
        self.report_status(format!("已保存{kind} {}", config.display_name()), cx);
        cx.notify();
    }

    pub(super) fn build_form_config(
        &self,
        cx: &mut Context<Self>,
    ) -> Result<(SshSerialConfig, Option<usize>), String> {
        let name = self.form.name.read(cx).value().trim().to_owned();
        let serial = self.form.transport == SshTransport::Serial;
        let draft = if serial {
            let baud_text = self
                .form
                .serial_baud_rate
                .read(cx)
                .value()
                .trim()
                .to_owned();
            let baud = if baud_text.is_empty() {
                115_200
            } else {
                match baud_text.parse::<u32>() {
                    Ok(baud) if (1..=12_000_000).contains(&baud) => baud,
                    _ => return Err("串口控制台波特率必须是 1–12000000 的数字".to_owned()),
                }
            };
            SshSerialConfig {
                name,
                transport: SshTransport::Serial,
                serial_port: self.form.serial_port.read(cx).value().trim().to_owned(),
                serial_baud_rate: baud,
                ..SshSerialConfig::default()
            }
            .normalized()
        } else {
            let port_text = self.form.port.read(cx).value().trim().to_owned();
            let port = if port_text.is_empty() {
                22
            } else {
                match port_text.parse::<u16>() {
                    Ok(port) if port > 0 => port,
                    _ => return Err("SSH 端口必须是 1–65535 的数字".to_owned()),
                }
            };
            let password = self.form.password.read(cx).value().to_owned();
            SshSerialConfig {
                name,
                host: self.form.host.read(cx).value().trim().to_owned(),
                port,
                username: self.form.username.read(cx).value().trim().to_owned(),
                key_path: self.form.key_path.read(cx).value().trim().to_owned(),
                remote_command: self.form.remote_command.read(cx).value().trim().to_owned(),
                password: saved_password_from_input(&password),
                ..SshSerialConfig::default()
            }
            .normalized()
        };
        let display = draft.display_name();
        let profile_index = self
            .editing_profile
            .filter(|index| *index < self.profiles.len());
        if let Some(found) = self
            .profiles
            .iter()
            .position(|profile| profile.display_name() == display)
        {
            match profile_index {
                None => {
                    return Err(format!(
                        "SSH 配置名称“{display}”已存在，请选择左侧已保存连接后再编辑"
                    ));
                }
                Some(index) if index != found => {
                    return Err(format!("SSH 配置名称“{display}”已被其他连接使用"));
                }
                Some(_) => {}
            }
        }
        draft.validate()?;
        Ok((draft, profile_index))
    }

    pub(super) fn sync_profiles(&mut self, cx: &mut Context<Self>) {
        let profiles = self.profiles.clone();
        if self.defer_parent_updates {
            self.pending_profiles = Some(profiles);
            return;
        }
        self.main
            .update(cx, |main, _cx| {
                main.settings.ssh_ports = profiles;
                main.persist();
            })
            .ok();
    }

    fn delete_editing_profile(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.editing_profile else {
            return;
        };
        if index >= self.profiles.len() {
            self.editing_profile = None;
            return;
        }
        let removed = self.profiles.remove(index);
        self.confirm_delete = None;
        self.active_profile = adjust_active_profile(self.active_profile, index);
        self.sync_profiles(cx);
        self.reset_form(cx);
        self.report_status(format!("已删除 SSH 连接 {}", removed.display_name()), cx);
        cx.notify();
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .w(px(304.))
            .min_w(px(304.))
            .min_h(px(0.))
            .h_full()
            .border_r_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .child(self.render_sidebar_profiles(cx))
            .child(self.render_sidebar_form(cx))
    }

    fn render_sidebar_profiles(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let rows: Vec<Stateful<Div>> = self
            .profiles
            .iter()
            .enumerate()
            .map(|(index, profile)| self.render_profile_row(index, profile, cx))
            .collect();
        div()
            .id("ssh-sidebar-profiles")
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(10.))
            .max_h(px(200.))
            .flex_shrink_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                            .child(format!("已保存连接 · {}", self.profiles.len())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(ghost_button(
                                "ssh-sidebar-collapse",
                                Some(icons::CLOSE),
                                "收起",
                                cx.listener(|this, _, window, cx| {
                                    this.set_sidebar_from_panel(false, cx);
                                    this.focus_panel(window, cx);
                                }),
                            ))
                            .child(ghost_button(
                                "ssh-profile-new",
                                Some(icons::PLUS),
                                "新建",
                                cx.listener(|this, _, window, cx| {
                                    this.reset_form(cx);
                                    let handle = this.form.name.focus_handle(cx);
                                    window.focus(&handle, cx);
                                }),
                            )),
                    ),
            )
            .when(self.profiles.is_empty(), |el| {
                el.child(
                    div()
                        .px(px(4.))
                        .py(px(8.))
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                        .child("暂无保存的连接，填写下方配置即可连接。"),
                )
            })
            .children(rows)
    }

    fn activate_profile_row(
        &mut self,
        index: usize,
        connect_now: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_profile(index, cx);
        if connect_now {
            self.connect_inner(window, cx);
        }
    }

    fn render_profile_row(
        &self,
        index: usize,
        profile: &SshSerialConfig,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.editing_profile == Some(index);
        let active = self.active_profile == Some(index) && (self.connected || self.connecting);
        let display = profile.display_name();
        let auth = profile_auth_label(profile);
        let dot_color = if active && self.connected {
            tool_ui::theme::GREEN
        } else if active && self.connecting {
            tool_ui::theme::AMBER
        } else {
            tool_ui::theme::TEXT_FAINT
        };
        let on_click = cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
            this.activate_profile_row(index, event.click_count() >= 2, window, cx);
        });
        div()
            .id(("ssh-profile-row", index as u64))
            .role(Role::Button)
            .aria_label(format!("选择 SSH 连接 {display}，双击可连接"))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(7.))
            .rounded(px(7.))
            .cursor_pointer()
            .border_1()
            .border_color(if selected {
                tool_ui::theme::accent_with_alpha(0.35)
            } else {
                tool_ui::theme::a(0x00000000)
            })
            .bg(if selected {
                tool_ui::theme::accent_with_alpha(0.10)
            } else {
                tool_ui::theme::a(0x00000000)
            })
            .hover(|style| style.bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER)))
            .on_click(on_click)
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(tool_ui::theme::c(dot_color)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .min_w(px(0.))
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                            .child(display),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                            .child(profile_row_subtitle(profile, auth)),
                    ),
            )
    }

    fn render_delete_control(&self, cx: &mut Context<Self>) -> Div {
        if self
            .confirm_delete
            .is_some_and(|at| at.elapsed() < Duration::from_secs(3))
        {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(mini_button(
                    "ssh-profile-delete-cancel",
                    "取消",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.confirm_delete = None;
                        cx.notify();
                    }),
                ))
                .child(mini_button(
                    "ssh-profile-delete-confirm",
                    "确认删除",
                    true,
                    cx.listener(|this, _, _, cx| this.delete_editing_profile(cx)),
                ))
        } else {
            div().child(mini_button(
                "ssh-profile-delete",
                "删除",
                true,
                cx.listener(|this, _, _, cx| {
                    this.confirm_delete = Some(Instant::now());
                    cx.notify();
                }),
            ))
        }
    }

    fn render_sidebar_form(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing_profile.is_some();
        div()
            .id("ssh-sidebar-form")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap(px(8.))
            .p(px(10.))
            .border_t_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER_SUBTLE))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                            .child(if editing {
                                "编辑连接"
                            } else {
                                "新建连接"
                            }),
                    )
                    .when(editing, |el| el.child(self.render_delete_control(cx))),
            )
            .child(self.render_sidebar_fields(cx))
            .when_some(self.error.clone(), |el, error| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .line_height(px(14.))
                        .text_color(tool_ui::theme::c(tool_ui::theme::RED))
                        .child(error),
                )
            })
            .when(self.error.is_none() && !self.status.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .line_height(px(14.))
                        .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                        .child(self.status.clone()),
                )
            })
            .child(
                ghost_button(
                    "ssh-profile-save",
                    Some(icons::CHECK),
                    "保存配置",
                    cx.listener(|this, _, window, cx| this.save_profile_from_form(window, cx)),
                )
                .w_full()
                .justify_center(),
            )
            .child(
                div()
                    .text_size(px(9.5))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                    .child(if self.form.transport == SshTransport::Serial {
                        "使用顶部连接栏的“连接”按钮打开或关闭串口控制台。"
                    } else {
                        "使用顶部连接栏的“连接”按钮建立或断开 SSH 会话。"
                    }),
            )
    }
}

fn profile_auth_label(profile: &SshSerialConfig) -> &'static str {
    if profile.is_serial() {
        "串口控制台 · 8N1 · 交互登录"
    } else if profile.password.is_some() {
        "已保存密码"
    } else if !profile.key_path.trim().is_empty() {
        "私钥"
    } else {
        "密钥 / SSH Agent"
    }
}

fn profile_row_subtitle(profile: &SshSerialConfig, auth: &str) -> String {
    let target = if profile.is_serial() || profile.port == 22 {
        profile.target()
    } else {
        format!("{}:{}", profile.target(), profile.port)
    };
    let name = profile.name.trim();
    if name.is_empty() || name == target {
        return auth.to_owned();
    }
    format!("{target} · {auth}")
}

fn saved_password_from_input(input: &str) -> Option<String> {
    (!input.is_empty()).then(|| input.to_owned())
}

fn active_profile_after_save(
    active: Option<usize>,
    saved: usize,
    config_changed: bool,
    session_live: bool,
) -> Option<usize> {
    if session_live && config_changed && active == Some(saved) {
        None
    } else {
        active
    }
}

fn adjust_active_profile(active: Option<usize>, removed: usize) -> Option<usize> {
    match active {
        Some(index) if index == removed => None,
        Some(index) if index > removed => Some(index - 1),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::saved_password_from_input;

    #[test]
    fn profile_row_subtitle_avoids_duplicate_target() {
        use super::profile_row_subtitle;
        use tool_core::SshSerialConfig;

        let unnamed = SshSerialConfig {
            host: "172.18.30.90".into(),
            username: "root".into(),
            password: Some("secret".into()),
            ..SshSerialConfig::default()
        };
        assert_eq!(profile_row_subtitle(&unnamed, "已保存密码"), "已保存密码");
        let named = SshSerialConfig {
            name: "板端".into(),
            port: 2222,
            ..unnamed
        };
        assert_eq!(
            profile_row_subtitle(&named, "密钥 / SSH Agent"),
            "root@172.18.30.90:2222 · 密钥 / SSH Agent"
        );
        let target_named = SshSerialConfig {
            name: "root@172.18.30.90".into(),
            port: 22,
            ..named
        };
        assert_eq!(
            profile_row_subtitle(&target_named, "已保存密码"),
            "已保存密码"
        );
    }

    #[test]
    fn serial_console_profile_uses_console_subtitle_and_auth_label() {
        use super::{profile_auth_label, profile_row_subtitle};
        use tool_core::{SshSerialConfig, SshTransport};

        let serial = SshSerialConfig {
            transport: SshTransport::Serial,
            serial_port: "COM10".into(),
            serial_baud_rate: 3_000_000,
            ..SshSerialConfig::default()
        };
        assert_eq!(profile_auth_label(&serial), "串口控制台 · 8N1 · 交互登录");
        assert_eq!(
            profile_row_subtitle(&serial, profile_auth_label(&serial)),
            "串口控制台 · 8N1 · 交互登录"
        );
        let named = SshSerialConfig {
            name: "板端控制台".into(),
            ..serial
        };
        assert_eq!(
            profile_row_subtitle(&named, profile_auth_label(&named)),
            "COM10 @ 3000000 · 串口控制台 · 8N1 · 交互登录"
        );
    }

    #[test]
    fn clearing_ssh_password_field_removes_saved_password() {
        assert_eq!(saved_password_from_input(""), None);
        assert_eq!(
            saved_password_from_input("secret value"),
            Some("secret value".to_owned())
        );
    }

    #[test]
    fn editing_live_profile_detaches_its_active_marker() {
        use super::active_profile_after_save;

        assert_eq!(active_profile_after_save(Some(1), 1, true, true), None);
        assert_eq!(active_profile_after_save(Some(1), 1, false, true), Some(1));
        assert_eq!(active_profile_after_save(Some(1), 1, true, false), Some(1));
        assert_eq!(active_profile_after_save(Some(0), 1, true, true), Some(0));
    }

    #[test]
    fn deleting_profile_keeps_active_profile_index_aligned() {
        use super::adjust_active_profile;

        assert_eq!(adjust_active_profile(Some(2), 2), None);
        assert_eq!(adjust_active_profile(Some(2), 1), Some(1));
        assert_eq!(adjust_active_profile(Some(0), 1), Some(0));
        assert_eq!(adjust_active_profile(None, 0), None);
    }
}
