//! SSH 面板与全局连接栏之间的模式、偏好持久化桥接。

use super::*;

impl Showcase {
    pub(crate) fn ensure_ssh_panel_active(&mut self, cx: &mut Context<Self>) {
        if self.dock.ensure_builtin_panel(PanelKind::Ssh) {
            self.persist();
        }
        self.remember_ssh_context(cx);
    }

    pub(crate) fn toggle_ssh_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_ssh_panel_active(cx);
        self.clear_pending_confirmations(cx);
        self.ssh_panel
            .update(cx, |panel, cx| panel.toggle_search(window, cx));
        cx.notify();
    }

    pub(crate) fn sync_ssh_panel_font(&mut self, cx: &mut Context<Self>) -> bool {
        let desired = self.settings.monospace_font_size;
        let current = self.ssh_panel.read(cx).font_size();
        if (current - desired).abs() <= f32::EPSILON {
            return false;
        }
        self.ssh_panel
            .update(cx, |panel, cx| panel.set_font_size(desired, cx));
        true
    }

    pub(crate) fn serial_connection_busy(&self) -> bool {
        serial_connection_blocks_ssh(
            self.connected_port().is_some(),
            self.connecting_in_progress(),
            self.reconnect.is_some(),
            self.pending_connect_port.is_some(),
        )
    }

    pub(crate) fn prepare_ssh_mode(&mut self) {
        if self.serial_connection_busy() {
            self.disconnect_current();
        }
    }

    pub(crate) fn remember_ssh_context(&mut self, cx: &App) {
        self.prepare_ssh_mode();
        let selected = { self.ssh_panel.read(cx).selected_profile_name() };
        let changed = self.connection_mode != ConnectionMode::Ssh
            || self.settings.connection_mode != ConnectionMode::Ssh
            || self.settings.selected_ssh_profile != selected;
        self.connection_mode = ConnectionMode::Ssh;
        self.settings.connection_mode = ConnectionMode::Ssh;
        self.settings.selected_ssh_profile = selected;
        if changed {
            self.persist();
        }
    }

    pub(crate) fn open_ssh_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock.ensure_builtin_panel(PanelKind::Ssh) {
            self.persist();
        }
        self.ssh_panel.update(cx, |panel, cx| {
            panel.prepare_open();
            if panel.sidebar_visible() {
                panel.focus_sidebar_host(window, cx);
            } else {
                panel.focus_panel(window, cx);
            }
        });
        if !self.serial_connection_busy() {
            self.remember_ssh_context(cx);
        }
        cx.notify();
    }

    pub(crate) fn apply_ssh_deferred(&mut self, cx: &mut Context<Self>) {
        let (status, mode_ssh, profiles) = self
            .ssh_panel
            .update(cx, |panel, _cx| panel.take_deferred_updates());
        let selected = { self.ssh_panel.read(cx).selected_profile_name() };
        let mut prefs_changed = profiles.is_some();
        if let Some(profiles) = profiles {
            self.settings.ssh_ports = profiles;
        }
        if mode_ssh && self.connection_mode != ConnectionMode::Ssh {
            self.connection_mode = ConnectionMode::Ssh;
            prefs_changed = true;
        }
        if self.connection_mode == ConnectionMode::Ssh
            && self.settings.selected_ssh_profile != selected
        {
            self.settings.selected_ssh_profile = selected;
            prefs_changed = true;
        }
        if self.settings.connection_mode != self.connection_mode {
            self.settings.connection_mode = self.connection_mode;
            prefs_changed = true;
        }
        if prefs_changed {
            self.persist();
        }
        if let Some(status) = status {
            self.status_message = status;
        }
        cx.notify();
    }

    pub(crate) fn leave_ssh_mode_after_hide(&mut self) {
        if self.connection_mode == ConnectionMode::Ssh {
            self.connection_mode = ConnectionMode::Serial;
            self.settings.connection_mode = ConnectionMode::Serial;
        }
    }

    pub(crate) fn toggle_ssh_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dock.ensure_builtin_panel(PanelKind::Ssh) {
            self.persist();
        }
        self.ssh_panel
            .update(cx, |panel, cx| panel.toggle_config(cx));
        let sidebar_visible = self.ssh_panel.read(cx).sidebar_visible();
        self.ssh_panel.update(cx, |panel, cx| {
            if sidebar_visible {
                panel.focus_sidebar_host(window, cx);
            } else {
                panel.focus_panel(window, cx);
            }
        });
        self.remember_ssh_context(cx);
        cx.notify();
    }
}

impl Showcase {
    pub(crate) fn export_ssh_transcript(&mut self, cx: &mut Context<Self>) {
        let payload = self
            .ssh_panel
            .update(cx, |panel, cx| panel.transcript_export_payload(cx));
        self.finish_ssh_transcript_export(payload, cx);
    }

    pub(crate) fn finish_ssh_transcript_export(
        &mut self,
        payload: Option<(String, usize)>,
        cx: &mut Context<Self>,
    ) {
        let Some((content, count)) = payload else {
            self.status_message = "终端暂无可导出的输出".to_owned();
            cx.notify();
            return;
        };
        self.status_message = "正在选择导出位置…".to_owned();
        let tx = self.export_tx.clone();
        std::thread::spawn(move || {
            let Some(path) = crate::export::pick_export_path(
                "导出 SSH 终端记录为",
                "ssh-transcript",
                crate::export::ExportFormat::Txt,
            ) else {
                let _ = tx.send(Ok("已取消导出".to_owned()));
                return;
            };
            let result = match std::fs::write(&path, content) {
                Ok(()) => Ok(format!("已导出 {count} 行到 {}", path.display())),
                Err(error) => Err(format!("导出失败：{error}")),
            };
            let _ = tx.send(result);
        });
        cx.notify();
    }
}

fn serial_connection_blocks_ssh(
    connected: bool,
    connecting: bool,
    reconnecting: bool,
    pending_connect: bool,
) -> bool {
    connected || connecting || reconnecting || pending_connect
}

#[cfg(test)]
mod tests {
    use super::serial_connection_blocks_ssh;

    #[test]
    fn switching_to_ssh_disconnects_live_or_pending_serial_work() {
        assert!(serial_connection_blocks_ssh(true, false, false, false));
        assert!(serial_connection_blocks_ssh(false, true, false, false));
        assert!(serial_connection_blocks_ssh(false, false, true, false));
        assert!(serial_connection_blocks_ssh(false, false, false, true));
        assert!(!serial_connection_blocks_ssh(false, false, false, false));
    }
}
