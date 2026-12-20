//! Device-panel form inputs for network serial and interactive SSH endpoints.

use super::*;

pub(crate) struct SshFormInputs {
    pub(crate) name: Entity<TextInput>,
    pub(crate) host: Entity<TextInput>,
    pub(crate) port: Entity<TextInput>,
    pub(crate) username: Entity<TextInput>,
    pub(crate) key_path: Entity<TextInput>,
    pub(crate) remote_command: Entity<TextInput>,
}

pub(crate) struct DeviceFormInputs {
    pub(crate) net_host: Entity<TextInput>,
    pub(crate) net_port: Entity<TextInput>,
    pub(crate) net_key: Entity<TextInput>,
    pub(crate) ssh: SshFormInputs,
}

impl DeviceFormInputs {
    pub(crate) fn new(cx: &mut gpui::App, _settings: &AppSettings) -> Self {
        let net_host =
            cx.new(|cx| TextInput::new("主机，如 192.168.1.20", "", cx).font_size(px(11.5)));
        let net_port = cx.new(|cx| {
            TextInput::new("端口", "7125", cx)
                .mono()
                .font_size(px(11.5))
        });
        let net_key = cx.new(|cx| {
            TextInput::new("API Key（可选）", "", cx)
                .font_size(px(11.5))
                .masked()
        });
        let ssh = SshFormInputs {
            name: cx
                .new(|cx| TextInput::new("名称（可选，如 板端串口）", "", cx).font_size(px(11.5))),
            host: cx.new(|cx| TextInput::new("主机名或 IP", "", cx).font_size(px(11.5))),
            port: cx.new(|cx| TextInput::new("22", "22", cx).mono().font_size(px(11.5))),
            username: cx.new(|cx| TextInput::new("用户名（可选）", "", cx).font_size(px(11.5))),
            key_path: cx.new(|cx| {
                TextInput::new("私钥路径（可选，如 ~/.ssh/id_ed25519）", "", cx).font_size(px(11.5))
            }),
            remote_command: cx.new(|cx| {
                TextInput::new(
                    "远程命令（可选，如 picocom -b 115200 /dev/ttyUSB0；留空进入交互 Shell）",
                    "",
                    cx,
                )
                .font_size(px(11.5))
            }),
        };
        Self {
            net_host,
            net_port,
            net_key,
            ssh,
        }
    }
}
