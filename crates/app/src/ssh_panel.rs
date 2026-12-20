//! Device-panel section for configuring interactive SSH serial endpoints.

use super::*;
use tool_core::SshSerialConfig;

impl Showcase {
    pub(crate) fn devices_ssh_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_title("SSH 串口"))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(
                        "交互式 OpenSSH 会话：用于远程 Shell 或远程串口命令（如 picocom）。优先使用本机 SSH Agent / 默认密钥或填写私钥路径，不保存密码。",
                    ),
            )
            .child(self.devices_ssh_form(cx))
            .children(
                self.settings
                    .ssh_ports
                    .iter()
                    .enumerate()
                    .map(|(index, config)| self.devices_ssh_port_row(index, config, cx)),
            )
    }

    fn devices_ssh_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ssh = &self.device_forms.ssh;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(self.input_box(ssh.name.clone(), px(160.), cx))
            .child(self.input_box(ssh.host.clone(), px(160.), cx))
            .child(self.input_box(ssh.port.clone(), px(64.), cx))
            .child(self.input_box(ssh.username.clone(), px(110.), cx))
            .child(self.input_box(ssh.key_path.clone(), px(190.), cx))
            .child(self.input_box(ssh.remote_command.clone(), px(270.), cx))
            .child(primary_button(
                "ssh-add-connect",
                icons::PLUS,
                "添加并连接",
                cx.listener(|this, _, _, cx| {
                    this.add_ssh_port(cx);
                }),
            ))
    }

    fn add_ssh_port(&mut self, cx: &mut Context<Self>) {
        let ssh = &self.device_forms.ssh;
        let name = ssh.name.read(cx).value().trim().to_owned();
        let host = ssh.host.read(cx).value().trim().to_owned();
        let port_text = ssh.port.read(cx).value().trim().to_owned();
        let username = ssh.username.read(cx).value().trim().to_owned();
        let key_path = ssh.key_path.read(cx).value().trim().to_owned();
        let remote_command = ssh.remote_command.read(cx).value().trim().to_owned();
        let port = if port_text.is_empty() {
            22
        } else {
            match port_text.parse::<u16>() {
                Ok(port) if port > 0 => port,
                _ => {
                    self.status_message = "SSH 端口必须是 1–65535 的数字".to_owned();
                    cx.notify();
                    return;
                }
            }
        };
        let config = SshSerialConfig {
            name,
            host,
            port,
            username,
            key_path,
            remote_command,
        }
        .normalized();
        if let Err(error) = config.validate() {
            self.status_message = error;
            cx.notify();
            return;
        }
        let display = config.display_name();
        if self
            .settings
            .ssh_ports
            .iter()
            .any(|existing| existing.display_name() == display)
        {
            self.status_message = format!("{display} 已存在，请更换名称或先移除");
            cx.notify();
            return;
        }
        if let Err(error) = self.workbench.dispatch(AppCommand::RegisterSshPort {
            config: config.clone(),
        }) {
            self.status_message = error.to_string();
            cx.notify();
            return;
        }
        self.settings.ssh_ports.push(config);
        self.persist();
        let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
        self.clear_ssh_form(cx);
        self.connect_port(display);
        cx.notify();
    }

    fn clear_ssh_form(&self, cx: &mut Context<Self>) {
        let ssh = &self.device_forms.ssh;
        for input in [
            &ssh.name,
            &ssh.host,
            &ssh.username,
            &ssh.key_path,
            &ssh.remote_command,
        ] {
            let input = input.clone();
            input.update(cx, |input, cx| input.set_text_silent("", cx));
        }
        ssh.port
            .update(cx, |input, cx| input.set_text_silent("22", cx));
    }

    fn devices_ssh_port_row(
        &self,
        index: usize,
        config: &SshSerialConfig,
        cx: &mut Context<Self>,
    ) -> Div {
        let display = config.display_name();
        let detail = if config.remote_command.trim().is_empty() {
            format!("{} · 登录后进入交互 Shell", config.target())
        } else {
            format!("{} · {}", config.target(), config.remote_command.trim())
        };
        let remove_name = display.clone();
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
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .min_w(px(0.))
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(11.))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .child(display.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(detail),
                    ),
            )
            .child(mini_button(
                format!("ssh-remove-{index}"),
                "移除",
                true,
                cx.listener(move |this, _, _, cx| {
                    this.remove_ssh_port(&remove_name, cx);
                }),
            ))
    }

    fn remove_ssh_port(&mut self, remove_name: &str, cx: &mut Context<Self>) {
        self.settings
            .ssh_ports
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
        let _ = self.workbench.dispatch(AppCommand::RemoveSshPort {
            port: PortId::new(remove_name.to_owned()),
        });
        let _ = self.workbench.dispatch(AppCommand::Disconnect {
            port: PortId::new(remove_name.to_owned()),
        });
        let _ = self.workbench.dispatch(AppCommand::RefreshPorts);
        self.status_message = format!("已移除 SSH 串口 {remove_name}");
        cx.notify();
    }
}
