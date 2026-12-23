//! Secondary SSH sidebar fields and empty-terminal guidance.

use std::time::{Duration, Instant};

use gpui::{Context, Div, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};
use tool_core::SshTransport;
use tool_ui::TextInput;
use tool_ui::components::{chip, ghost_button, mini_button};
use tool_ui::icons;
use tool_ui::icons::icon;

use crate::app::helpers::tooltip_view;
use crate::runtime::wake::min_deadline;

use super::{SshProfileForm, SshTerminalPanel};

impl SshProfileForm {
    pub(super) fn new(cx: &mut Context<SshTerminalPanel>) -> Self {
        Self {
            transport: SshTransport::Network,
            name: cx.new(|cx| TextInput::new("名称（可选）", "", cx).font_size(px(11.5))),
            host: cx.new(|cx| {
                TextInput::new("主机名或 IP（用户名单独填写）", "", cx).font_size(px(11.5))
            }),
            port: cx.new(|cx| TextInput::new("22", "22", cx).mono().font_size(px(11.5))),
            username: cx.new(|cx| TextInput::new("用户名（可选）", "", cx).font_size(px(11.5))),
            password: cx.new(|cx| {
                TextInput::new("登录密码（保存在本机工作区配置）", "", cx)
                    .font_size(px(11.5))
                    .masked()
            }),
            key_path: cx.new(|cx| {
                TextInput::new("私钥路径（可选，如 ~/.ssh/id_ed25519）", "", cx).font_size(px(11.5))
            }),
            remote_command: cx.new(|cx| {
                TextInput::new("留空进入交互 Shell，或填 picocom / screen 命令", "", cx)
                    .font_size(px(11.5))
            }),
            serial_port: cx.new(|cx| {
                TextInput::new("串口端口，如 COM10", "", cx)
                    .mono()
                    .font_size(px(11.5))
            }),
            serial_baud_rate: cx.new(|cx| {
                TextInput::new("波特率", "115200", cx)
                    .mono()
                    .font_size(px(11.5))
            }),
        }
    }
}

impl SshTerminalPanel {
    pub(super) fn render_sidebar_fields(&self, cx: &mut Context<Self>) -> Div {
        let serial = self.form.transport == SshTransport::Serial;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        chip(
                            "ssh-transport-network",
                            "SSH",
                            !serial,
                            cx.listener(|this, _, _, cx| {
                                this.set_transport(SshTransport::Network, cx);
                            }),
                        )
                        .aria_label(if serial {
                            "切换到 SSH 网络连接"
                        } else {
                            "SSH 网络连接，当前"
                        }),
                    )
                    .child(
                        chip(
                            "ssh-transport-serial",
                            "串口控制台",
                            serial,
                            cx.listener(|this, _, _, cx| {
                                this.set_transport(SshTransport::Serial, cx);
                            }),
                        )
                        .aria_label(if serial {
                            "串口控制台，当前"
                        } else {
                            "切换到串口控制台"
                        }),
                    ),
            )
            .child(self.labeled_input("名称", self.form.name.clone(), cx))
            .child(if serial {
                self.render_serial_console_fields(cx).into_any_element()
            } else {
                self.render_ssh_fields(cx).into_any_element()
            })
    }

    pub(super) fn render_serial_console_fields(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.labeled_input_width(
                        "串口端口 *",
                        self.form.serial_port.clone(),
                        px(172.),
                        cx,
                    ))
                    .child(self.labeled_input_width(
                        "波特率（8N1）",
                        self.form.serial_baud_rate.clone(),
                        px(104.),
                        cx,
                    )),
            )
            .child(
                div()
                    .text_size(px(9.5))
                    .line_height(px(13.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_FAINT))
                    .child("直接打开内嵌串口终端；设备出现 login: / Password: 后，在终端内手动输入用户名和密码，无需在配置中保存凭据。支持 3000000 等高速波特率。"),
            )
    }

    pub(super) fn render_ssh_fields(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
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
            .child(self.render_password_field(cx))
            .child(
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
                            .child("私钥路径"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(Self::input_box(
                                self.form.key_path.clone(),
                                px(240.),
                                cx,
                            ))
                            .child(mini_button(
                                "ssh-key-browse",
                                "浏览",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    let _ = this
                                        .main
                                        .update(cx, |main, cx| main.browse_ssh_private_key(cx));
                                    cx.notify();
                                }),
                            )
                            .aria_label("浏览并选择 SSH 私钥文件")
                            .tooltip(tooltip_view("通过文件选择器填写私钥路径".to_owned()))),
                    ),
            )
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
                    .child("密码保存在本机工作区配置中，默认掩码显示，可点击“显示”查看；留空则使用 SSH Agent、默认密钥或私钥路径，认证需要时可在连接后的终端内输入密码或密钥口令。"),
            )
    }

    pub(super) fn render_terminal_welcome(&self, cx: &mut Context<Self>) -> Div {
        let serial = self.form.transport == SshTransport::Serial;
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(icon(
                icons::TERMINAL,
                38.0,
                tool_ui::theme::accent_with_alpha(0.75),
            ))
            .child(
                div()
                    .text_size(px(14.))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                    .child(if serial {
                        "串口控制台终端"
                    } else {
                        "SSH 交互终端"
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .text_center()
                    .text_size(px(11.5))
                    .line_height(px(16.))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                    .child(if serial {
                        "在左侧选择或填写串口控制台配置，再点击顶栏“连接”"
                    } else {
                        "在左侧选择或填写 SSH 配置，再点击顶栏“连接”"
                    })
                    .child(if serial {
                        "连接后在终端内输入设备提示的用户名和密码"
                    } else {
                        "连接成功后直接键入即可向远端发送按键"
                    }),
            )
            .when(!self.sidebar_open, |el| {
                el.child(ghost_button(
                    "ssh-welcome-open-list",
                    Some(icons::SLIDERS),
                    "连接配置",
                    cx.listener(|this, _, window, cx| {
                        this.set_sidebar_from_panel(true, cx);
                        this.focus_sidebar_host(window, cx);
                    }),
                ))
            })
    }

    fn next_wake_deadline(&self, now: Instant) -> Option<Instant> {
        let connect = self
            .connecting
            .then(|| self.connect_started.unwrap_or(now) + Duration::from_secs(16));
        min_deadline(
            connect,
            self.confirm_delete.map(|at| at + Duration::from_secs(3)),
        )
    }

    pub(super) fn next_poll_delay(&self, now: Instant) -> Option<Duration> {
        let deadline = self.next_wake_deadline(now);
        self.scheduled_wake_deadline.set(deadline);
        deadline.map(|until| until.saturating_duration_since(now))
    }

    pub(super) fn reschedule_wake_if_needed(&self) {
        let now = Instant::now();
        let needed = self.next_wake_deadline(now);
        let should_wake = match (needed, self.scheduled_wake_deadline.get()) {
            (Some(new_deadline), Some(scheduled)) => {
                new_deadline + Duration::from_millis(2) < scheduled
            }
            (Some(_), None) => true,
            (None, _) => false,
        };
        if should_wake {
            self.wake.notify();
        }
    }

    pub(super) fn start_poll_loop(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((epoch, delay, wake)) = this.read_with(cx, |this, _| {
                    let delay = this.next_poll_delay(Instant::now());
                    (this.wake.snapshot(), delay, this.wake.clone())
                }) else {
                    break;
                };
                if delay != Some(Duration::ZERO) {
                    cx.background_executor()
                        .spawn(async move {
                            wake.wait_from(epoch, delay);
                        })
                        .await;
                }
                let updated = this.update(cx, |this, cx| {
                    if this.tick(cx) {
                        let rx = this.rx_bytes;
                        let tx = this.tx_bytes;
                        this.main
                            .update(cx, |main, cx| {
                                main.on_ssh_byte_totals(rx, tx, cx);
                            })
                            .ok();
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}
