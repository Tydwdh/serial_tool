use gpui::Context;
use tool_application::{AppCommand, TaskKind};
use tool_platform::PortId;

use crate::WorkbenchApp;
use crate::app::helpers::port_display_name;
use crate::config::{self, ConnectionMode};

impl WorkbenchApp {
    pub(crate) fn is_network_port(&self, name: &str) -> bool {
        self.view
            .ports
            .iter()
            .any(|port| port.label == name && port.kind == tool_platform::PortKind::Network)
    }

    pub(crate) fn active_port_is_network(&self) -> bool {
        self.connected_port()
            .or_else(|| self.selected_port.clone())
            .is_some_and(|name| self.is_network_port(&name))
    }

    pub(crate) fn port_friendly_name(&self, id: &str) -> String {
        self.view
            .ports
            .iter()
            .find(|port| port.id.as_str() == id)
            .map(|port| port_display_name(port, &self.settings.port_aliases))
            .unwrap_or_else(|| id.to_owned())
    }

    pub(crate) fn selected_or_first_port(&self) -> Option<String> {
        self.selected_port
            .clone()
            .filter(|port| {
                self.view
                    .ports
                    .iter()
                    .any(|candidate| candidate.label == *port)
            })
            .or_else(|| self.view.ports.first().map(|port| port.label.clone()))
    }

    pub(crate) fn connect_port(&mut self, port_name: String, cx: &mut Context<Self>) {
        if self
            .workbench
            .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str())
        {
            self.status_message = "正在连接，请稍候…".to_owned();
            return;
        }
        if let Some(previous) = self.reconnect.take() {
            let _ = self.workbench.dispatch(AppCommand::CancelReconnect {
                port: PortId::new(previous.port),
            });
        }
        let ssh = self.ssh_panel.read(cx).connection_summary();
        if ssh.connected || ssh.connecting {
            self.ssh_panel
                .update(cx, |panel, cx| panel.disconnect_panel(cx));
            self.apply_ssh_deferred(cx);
        }
        let serial_mode_was_active = self.connection_mode == ConnectionMode::Serial;
        self.connection_mode = ConnectionMode::Serial;
        let restored = self.switch_selected_port(&port_name);
        if !serial_mode_was_active {
            self.settings.connection_mode = ConnectionMode::Serial;
            self.persist();
        }
        let settings = self.serial_settings();
        let _ = self
            .workbench
            .dispatch(AppCommand::SetSerialSettings { settings });
        match self.workbench.dispatch(AppCommand::Connect {
            port: PortId::new(port_name.clone()),
            settings,
        }) {
            Ok(_) => {
                self.pending_connect_port = Some(port_name.clone());
                let note = if restored.is_some() {
                    "（已恢复串口配置）"
                } else {
                    ""
                };
                self.status_message = format!("正在连接 {port_name}…{note}");
            }
            Err(error) => {
                self.pending_connect_port = None;
                self.status_message = error.to_string();
            }
        }
    }

    /// 切换当前选中端口：保存旧端口线路参数、恢复新端口档案并清空接收区。
    pub(crate) fn switch_selected_port(
        &mut self,
        port_name: &str,
    ) -> Option<config::SerialProfile> {
        let old = self.selected_port.clone();
        if old.as_deref() == Some(port_name) {
            return None;
        }
        let restored = self.settings.switch_port_profile(old.as_deref(), port_name);
        if let Some(profile) = &restored {
            self.serial.baud_rate = profile.baud_rate.clone();
            self.serial.data_bits = profile.data_bits.clone();
            self.serial.stop_bits = profile.stop_bits.clone();
            self.serial.parity = profile.parity.clone();
            self.apply_serial_settings();
        }
        self.selected_port = Some(port_name.to_owned());
        self.terminal.clear();
        self.persist();
        restored
    }

    pub(crate) fn disconnect_current(&mut self) {
        let reconnect = self.reconnect.take();
        let pending_connect = self.pending_connect_port.take();
        let had_active_connect = self
            .workbench
            .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
        if let Some(state) = &reconnect {
            let _ = self.workbench.dispatch(AppCommand::CancelReconnect {
                port: PortId::new(state.port.clone()),
            });
        } else if pending_connect.is_some() || had_active_connect {
            let port = self
                .selected_port
                .clone()
                .or_else(|| pending_connect.clone());
            if let Some(port) = port {
                let _ = self.workbench.dispatch(AppCommand::CancelReconnect {
                    port: PortId::new(port),
                });
            }
        }
        let Some(port) = self.connected_port() else {
            self.status_message =
                if reconnect.is_some() || pending_connect.is_some() || had_active_connect {
                    "已取消连接请求".to_owned()
                } else {
                    "当前没有已打开的端口".to_owned()
                };
            return;
        };
        match self.workbench.dispatch(AppCommand::Disconnect {
            port: PortId::new(port.clone()),
        }) {
            Ok(_) => self.status_message = format!("已请求断开 {port}"),
            Err(error) => self.status_message = error.to_string(),
        }
    }

    pub(crate) fn apply_serial_settings(&mut self) {
        let settings = self.serial_settings();
        if let Err(error) = self
            .workbench
            .dispatch(AppCommand::SetSerialSettings { settings })
        {
            self.status_message = error.to_string();
        }
    }
}
