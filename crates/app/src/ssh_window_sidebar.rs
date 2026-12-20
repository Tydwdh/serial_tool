//! Saved-profile list and connection form for the dedicated SSH window.

use super::*;

impl SshTerminalWindow {
    fn input_box(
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
                }),
            )
            .child(entity)
    }

    fn labeled_input(
        &self,
        label: &'static str,
        entity: Entity<TextInput>,
        cx: &mut Context<Self>,
    ) -> Div {
        self.labeled_input_width(label, entity, px(284.), cx)
    }

    fn labeled_input_width(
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

    pub(super) fn load_profile(
        &mut self,
        index: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(config) = self.profiles.get(index).cloned() else {
            return;
        };
        self.editing_profile = Some(index);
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
        ];
        for (input, value) in values {
            let input = input.clone();
            input.update(cx, |input, cx| input.set_text_silent(value, cx));
        }
        self.status = format!("已载入 {}", config.display_name());
        self.error = None;
        cx.notify();
    }

    fn reset_form(&mut self, cx: &mut Context<Self>) {
        self.editing_profile = None;
        let values = [
            (&self.form.name, String::new()),
            (&self.form.host, String::new()),
            (&self.form.port, "22".to_owned()),
            (&self.form.username, String::new()),
            (&self.form.password, String::new()),
            (&self.form.key_path, String::new()),
            (&self.form.remote_command, String::new()),
        ];
        for (input, value) in values {
            let input = input.clone();
            input.update(cx, |input, cx| input.set_text_silent(value, cx));
        }
        self.status = "新建 SSH 连接".to_owned();
        self.error = None;
        cx.notify();
    }

    pub(super) fn build_form_config(
        &self,
        cx: &mut Context<Self>,
    ) -> Result<(SshSerialConfig, Option<usize>), String> {
        let port_text = self.form.port.read(cx).value().trim().to_owned();
        let port = if port_text.is_empty() {
            22
        } else {
            match port_text.parse::<u16>() {
                Ok(port) if port > 0 => port,
                _ => return Err("SSH 端口必须是 1–65535 的数字".to_owned()),
            }
        };
        let draft = SshSerialConfig {
            name: self.form.name.read(cx).value().trim().to_owned(),
            host: self.form.host.read(cx).value().trim().to_owned(),
            port,
            username: self.form.username.read(cx).value().trim().to_owned(),
            key_path: self.form.key_path.read(cx).value().trim().to_owned(),
            remote_command: self.form.remote_command.read(cx).value().trim().to_owned(),
            password: None,
        }
        .normalized();
        let display = draft.display_name();
        let mut profile_index = self
            .editing_profile
            .filter(|index| *index < self.profiles.len());
        if let Some(found) = self
            .profiles
            .iter()
            .position(|profile| profile.display_name() == display)
        {
            if profile_index.is_some_and(|index| index != found) {
                return Err(format!("SSH 配置名称“{display}”已被其他连接使用"));
            }
            profile_index = Some(found);
        }
        let existing_password =
            profile_index.and_then(|index| self.profiles[index].password.clone());
        let password = self.form.password.read(cx).value().to_owned();
        let config = SshSerialConfig {
            password: if password.is_empty() {
                existing_password
            } else {
                Some(password)
            },
            ..draft
        }
        .normalized();
        config.validate()?;
        Ok((config, profile_index))
    }

    pub(super) fn sync_profiles(&self, cx: &mut Context<Self>) {
        let profiles = self.profiles.clone();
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
        if self.active_profile == Some(index) && !self.connected && !self.connecting {
            self.active_profile = None;
        }
        self.sync_profiles(cx);
        self.reset_form(cx);
        self.status = format!("已删除 SSH 连接 {}", removed.display_name());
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
                    .child(ghost_button(
                        "ssh-profile-new",
                        Some(icons::PLUS),
                        "新建",
                        cx.listener(|this, _, _, cx| this.reset_form(cx)),
                    )),
            )
            .when(self.profiles.is_empty(), |el| {
                el.child(
                    div()
                        .px(px(4.))
                        .py(px(8.))
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                        .child("暂无保存的连接，填写下方主机即可连接。"),
                )
            })
            .children(rows)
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
        let auth = if profile.password.is_some() {
            "已保存密码"
        } else if !profile.key_path.trim().is_empty() {
            "私钥"
        } else {
            "密钥 / SSH Agent"
        };
        let dot_color = if active && self.connected {
            tool_ui::theme::GREEN
        } else if active && self.connecting {
            tool_ui::theme::AMBER
        } else {
            tool_ui::theme::TEXT_FAINT
        };
        div()
            .id(("ssh-profile-row", index as u64))
            .role(Role::Button)
            .aria_label(format!("选择 SSH 连接 {display}"))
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
            .on_click(cx.listener(move |this, _, window, cx| {
                this.load_profile(index, window, cx);
            }))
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
                            .child(format!("{} · {auth}", profile.target())),
                    ),
            )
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
                            .child(if editing { "编辑连接" } else { "新建连接" }),
                    )
                    .when(editing, |el| {
                        el.child(mini_button(
                            "ssh-profile-delete",
                            "删除",
                            true,
                            cx.listener(|this, _, _, cx| this.delete_editing_profile(cx)),
                        ))
                    }),
            )
            .child(self.labeled_input("名称", self.form.name.clone(), cx))
            .child(self.labeled_input("主机 *", self.form.host.clone(), cx))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.labeled_input_width(
                        "SSH 端口",
                        self.form.port.clone(),
                        px(84.),
                        cx,
                    ))
                    .child(self.labeled_input_width(
                        "用户名",
                        self.form.username.clone(),
                        px(192.),
                        cx,
                    )),
            )
            .child(self.labeled_input("登录密码", self.form.password.clone(), cx))
            .child(self.labeled_input("私钥路径", self.form.key_path.clone(), cx))
            .child(self.labeled_input(
                "远程命令",
                self.form.remote_command.clone(),
                cx,
            ))
            .child(
                div()
                    .text_size(px(9.5))
                    .line_height(px(13.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                    .child("密码保存在本机工作区配置中并以掩码显示，下次打开可直接连接；留空则使用 SSH Agent、默认密钥或私钥路径。"),
            )
            .child(primary_button(
                "ssh-window-connect",
                icons::PLAY,
                if self.connected || self.connecting {
                    "重新连接"
                } else {
                    "连接"
                },
                cx.listener(|this, _, window, cx| this.connect_from_form(window, cx)),
            ))
    }
}
