use super::*;
use crate::runtime::next_periodic_deadline;

impl Showcase {
    pub(crate) fn sync_sender_placeholder(&self, cx: &mut Context<Self>) {
        let placeholder = if self.sender.hex_mode {
            crate::sender::SENDER_HEX_PLACEHOLDER
        } else {
            crate::sender::SENDER_TEXT_PLACEHOLDER
        };
        self.sender
            .input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
    }

    pub(crate) fn sync_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        changed |= self.sync_sender_enter(cx);
        changed |= self.sync_sender_history_keys(cx);
        changed |= self.sync_search_inputs(cx);
        changed |= self.sync_network_inputs(cx);
        changed |= self.sync_limits_and_exports();
        changed |= self.sync_plugin_setting_inputs(cx);
        changed
    }

    fn sync_sender_history_keys(&mut self, cx: &mut Context<Self>) -> bool {
        let input = self.sender.input.clone();
        let ups = input.read(cx).history_up_count();
        let downs = input.read(cx).history_down_count();
        let mut text = input.read(cx).value().to_owned();
        if ups == self.sender.seen_history_up
            && downs == self.sender.seen_history_down
            && self
                .sender
                .history_recalled_text
                .as_deref()
                .is_some_and(|recalled| recalled != text)
        {
            self.sender.history_index = None;
            self.sender.history_recalled_text = None;
            self.sender.history_saved_input.clear();
            return false;
        }
        let mut changed = false;
        if ups != self.sender.seen_history_up {
            let delta = ups.wrapping_sub(self.sender.seen_history_up).min(64);
            self.sender.seen_history_up = ups;
            for _ in 0..delta {
                let Some(recalled) = self.recall_older_send(&text) else {
                    break;
                };
                text = recalled;
                changed = true;
            }
        }
        if downs != self.sender.seen_history_down {
            let delta = downs.wrapping_sub(self.sender.seen_history_down).min(64);
            self.sender.seen_history_down = downs;
            for _ in 0..delta {
                let Some(recalled) = self.recall_newer_send() else {
                    break;
                };
                text = recalled;
                changed = true;
            }
        }
        if changed {
            self.sender.history_recalled_text = Some(text.clone());
            input.update(cx, |input, cx| input.set_text_silent(text.clone(), cx));
        }
        if text != self.sender.last_input {
            self.sender.last_input = text;
            if self.sender_error.take().is_some() {
                changed = true;
            }
        }
        changed
    }

    fn recall_older_send(&mut self, current: &str) -> Option<String> {
        let len = self.settings.send_history.len();
        if len == 0 {
            return None;
        }
        let index = match self.sender.history_index {
            None => {
                self.sender.history_saved_input = current.to_owned();
                0
            }
            Some(index) => (index + 1).min(len - 1),
        };
        self.sender.history_index = Some(index);
        self.settings.send_history.get(len - 1 - index).cloned()
    }

    fn recall_newer_send(&mut self) -> Option<String> {
        let len = self.settings.send_history.len();
        match self.sender.history_index.take()? {
            0 => Some(std::mem::take(&mut self.sender.history_saved_input)),
            index => {
                let next = index.saturating_sub(1);
                self.sender.history_index = Some(next);
                self.settings
                    .send_history
                    .get(len.saturating_sub(1 + next))
                    .cloned()
            }
        }
    }

    fn sync_sender_enter(&mut self, cx: &Context<Self>) -> bool {
        let submit_count = self.sender.input.read(cx).submit_count();
        if submit_count == self.sender.last_submit_count {
            return false;
        }
        self.sender.last_submit_count = submit_count;
        let result = self.send_from_input(cx);
        self.apply_send_result(result);
        true
    }

    fn sync_search_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let term_escape = self.term_search.read(cx).escape_count();
        if term_escape != self.terminal.search_escape_seen {
            self.terminal.search_escape_seen = term_escape;
            if !self.terminal.query.is_empty() {
                self.terminal.query.clear();
                self.terminal.invalid_regex = false;
                self.terminal.dirty_visible = true;
                changed = true;
            }
            self.term_search
                .update(cx, |input, cx| input.set_text_silent("", cx));
        }
        if self.terminal.search_reset_pending {
            self.terminal.search_reset_pending = false;
            self.terminal.query.clear();
            self.term_search
                .update(cx, |input, cx| input.set_text_silent("", cx));
            changed = true;
        }
        let log_escape = self.log_search.read(cx).escape_count();
        if log_escape != self.logs.search_escape_seen {
            self.logs.search_escape_seen = log_escape;
            if !self.logs.query.is_empty() {
                self.logs.query.clear();
                self.logs.invalid_regex = false;
                self.logs.dirty_visible = true;
                changed = true;
            }
            self.log_search
                .update(cx, |input, cx| input.set_text_silent("", cx));
        }
        let history_escape = self.sender_history_search.read(cx).escape_count();
        if history_escape != self.sender.search_escape_seen {
            self.sender.search_escape_seen = history_escape;
            if self.sender.show_history {
                self.close_sender_history(cx);
                changed = true;
            }
        }
        let term_query = self.term_search.read(cx).value().to_owned();
        if term_query != self.terminal.query {
            self.terminal.set_query(term_query);
            self.terminal.clear_armed_at = None;
            self.terminal.text_selection.clear();
            changed = true;
        }
        let log_query = self.log_search.read(cx).value().to_owned();
        if log_query != self.logs.query {
            self.logs.set_query(log_query);
            self.logs.clear_armed_at = None;
            self.log_export_menu = false;
            self.logs.source_menu = false;
            changed = true;
        }
        changed
    }

    fn sync_network_inputs(&mut self, cx: &Context<Self>) -> bool {
        let mut changed = false;
        let proxy = self.proxy_input.read(cx).value().to_owned();
        if proxy != self.settings.network_proxy_url {
            self.settings.network_proxy_url = proxy;
            self.persist();
            changed = true;
        }
        let periodic = self.periodic_input.read(cx).value().to_owned();
        if periodic != self.settings.periodic_interval_ms {
            self.settings.periodic_interval_ms = periodic;
            if self.sender.periodic_enabled {
                self.sender.periodic_next = None;
            }
            self.persist();
            changed = true;
        }
        changed
    }

    fn sync_limits_and_exports(&mut self) -> bool {
        let mut changed = false;
        if self.terminal.max_rows != self.settings.terminal_max_entries {
            self.terminal.set_limits(self.settings.terminal_max_entries);
            changed = true;
        }
        if self.logs.max_rows != self.settings.log_max_entries {
            self.logs.set_limits(self.settings.log_max_entries);
            changed = true;
        }
        while let Ok(result) = self.export_rx.try_recv() {
            match result {
                Ok(message) => self.status_message = message,
                Err(error) => self.status_message = error,
            }
            changed = true;
        }
        changed
    }

    fn sync_plugin_setting_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let keys: Vec<String> = self.plugin_setting_inputs.keys().cloned().collect();
        for key in keys {
            let Some((plugin_id, setting_id)) = key.split_once('\0') else {
                continue;
            };
            let Some(entity) = self.plugin_setting_inputs.get(&key) else {
                continue;
            };
            let text = entity.read(cx).value().to_owned();
            let cached = self
                .plugin_setting_input_cache
                .get(&key)
                .cloned()
                .unwrap_or_default();
            if text != cached {
                self.plugin_setting_input_cache
                    .insert(key.clone(), text.clone());
                if let Err(error) = self.workbench.set_plugin_setting(
                    plugin_id,
                    setting_id,
                    serde_json::Value::String(text),
                ) {
                    self.status_message = format!("保存插件设置失败：{error}");
                }
                changed = true;
                continue;
            }
            let current =
                self.workbench
                    .plugin_setting_value(plugin_id, setting_id, serde_json::Value::Null);
            let current_text = match current {
                serde_json::Value::String(text) => text,
                serde_json::Value::Null => cached.clone(),
                other => other.to_string(),
            };
            if current_text != cached {
                self.plugin_setting_input_cache
                    .insert(key.clone(), current_text.clone());
                entity.update(cx, |input, cx| {
                    input.set_text_silent(current_text, cx);
                });
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn cleanup_plugin_runtime(&mut self, plugin_id: &str) -> Vec<u64> {
        self.workbench.clear_plugin_file_authorization(plugin_id);
        let contribution_prefix = format!("{plugin_id}:");
        self.contribution_states
            .retain(|key, _| !key.starts_with(&contribution_prefix));
        let setting_prefix = format!("{plugin_id}\0");
        if self
            .plugin_setting_inputs
            .keys()
            .any(|key| key.starts_with(&setting_prefix))
        {
            self.focus_restore = render::FocusRestore::Root;
        }
        self.plugin_setting_inputs
            .retain(|key, _| !key.starts_with(&setting_prefix));
        self.plugin_setting_input_cache
            .retain(|key, _| !key.starts_with(&setting_prefix));
        self.dynamic.remove_by_plugin(plugin_id)
    }

    fn close_plugin_panels(&mut self, closed: &[u64]) -> bool {
        let mut changed = false;
        for id in closed {
            changed |= self.dock.close_plugin_panel(*id);
        }
        if changed {
            self.focus_restore = render::FocusRestore::Root;
            self.persist();
        }
        changed
    }

    pub(crate) fn tick_plugins(&mut self, _cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        changed |= self.poll_marketplace_reenables();
        // 恢复配置中启用的插件：每个插件初始只尝试一次，避免失败后每帧重试。
        for plugin_id in self.settings.enabled_plugins.clone() {
            if self.plugin_restore_attempted.contains(&plugin_id) {
                continue;
            }
            if self.workbench.plugin_state(&plugin_id) == Some(PluginStateView::Discovered) {
                self.plugin_restore_attempted.insert(plugin_id.clone());
                match self
                    .workbench
                    .dispatch(AppCommand::EnablePlugin { plugin_id })
                {
                    Ok(_) => changed = true,
                    Err(error) => {
                        self.status_message = format!("恢复启用插件失败：{error}");
                        changed = true;
                    }
                }
            }
        }
        if self.workbench.process_plugin_lifecycle() > 0 {
            changed = true;
        }
        for event in self.ui_events.drain_contribution_set_value(64) {
            if let Payload::Json(payload) = event.payload
                && payload.get("panel_id").and_then(|value| value.as_str())
                    == Some("__contribution__")
                && let Some(field_id) = payload.get("field_id").and_then(|value| value.as_str())
                && let Some(value) = payload.get("value")
            {
                let plugin_id = event
                    .source
                    .strip_prefix("plugin:")
                    .unwrap_or(&event.source);
                self.contribution_states
                    .insert(format!("{plugin_id}:{field_id}"), value.clone());
                changed = true;
            }
        }
        for plugin_id in self.workbench.take_plugin_cleanup_requests() {
            let closed = self.cleanup_plugin_runtime(&plugin_id);
            let _ = self.close_plugin_panels(&closed);
            changed = true;
        }
        let pending: Vec<String> = self.pending_plugin_reloads.iter().cloned().collect();
        for plugin_id in pending {
            if self.workbench.plugin_is_stopping(&plugin_id) {
                continue;
            }
            let Some(state) = self.workbench.plugin_state(&plugin_id) else {
                self.pending_plugin_reloads.remove(&plugin_id);
                changed = true;
                continue;
            };
            if matches!(state, PluginStateView::Running | PluginStateView::Enabled) {
                continue;
            }
            self.pending_plugin_reloads.remove(&plugin_id);
            match self
                .workbench
                .dispatch(AppCommand::EnablePlugin { plugin_id })
            {
                Ok(_) => {
                    self.status_message = "插件已重载".to_owned();
                }
                Err(error) => {
                    self.status_message = format!("重载插件失败：{error}");
                }
            }
            changed = true;
        }
        changed
    }

    pub(crate) fn reload_plugin(&mut self, plugin_id: &str, cx: &mut Context<Self>) {
        let state = self.workbench.plugin_state(plugin_id);
        if matches!(
            state,
            Some(PluginStateView::Running | PluginStateView::Enabled)
        ) {
            self.pending_plugin_reloads.insert(plugin_id.to_owned());
            match self.workbench.dispatch(AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            }) {
                Ok(_) => self.status_message = format!("正在重载插件 {plugin_id}…"),
                Err(error) => {
                    self.pending_plugin_reloads.remove(plugin_id);
                    self.status_message = error.to_string();
                }
            }
        } else {
            match self.workbench.dispatch(AppCommand::ReloadPlugins) {
                Ok(_) => {
                    self.status_message = "正在重新扫描插件…".to_owned();
                }
                Err(error) => {
                    self.status_message = error.to_string();
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn periodic_interval(&self) -> Option<Duration> {
        let value = self
            .settings
            .periodic_interval_ms
            .trim()
            .parse::<f64>()
            .ok()?;
        if value.is_finite() && (1.0..=MAX_PERIODIC_INTERVAL_MS).contains(&value) {
            Duration::try_from_secs_f64(value / 1000.0).ok()
        } else {
            None
        }
    }

    pub(crate) fn tick_periodic_send(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.sender.periodic_enabled {
            self.sender.periodic_next = None;
            return false;
        }
        if self.connected_port().is_none() {
            self.sender.periodic_enabled = false;
            self.sender.periodic_next = None;
            self.status_message = "周期发送已停止：目标串口未打开".to_owned();
            return true;
        }
        let Some(interval) = self.periodic_interval() else {
            self.sender.periodic_enabled = false;
            self.sender.periodic_next = None;
            self.status_message = "周期发送间隔必须是 1–86400000 之间的数字".to_owned();
            return true;
        };
        let now = Instant::now();
        let Some(mut next) = self.sender.periodic_next else {
            self.sender.periodic_next = Some(now + interval);
            return true;
        };
        if now < next {
            return false;
        }
        match self.send_from_input(cx) {
            Ok(()) => {
                self.sender_error = None;
                self.sender.periodic_count = self.sender.periodic_count.wrapping_add(1);
                next = next_periodic_deadline(next, interval, now);
                self.sender.periodic_next = Some(next);
                true
            }
            Err(error) => {
                self.sender.periodic_enabled = false;
                self.sender.periodic_next = None;
                self.status_message = format!(
                    "周期发送已在第 {} 次后停止：{error}",
                    self.sender.periodic_count
                );
                self.sender_error = Some(error);
                true
            }
        }
    }

    pub(crate) fn send_from_input(&mut self, cx: &Context<Self>) -> Result<(), String> {
        if self.connection_mode == ConnectionMode::Ssh {
            return Err("发送器不支持 SSH 终端，请切换到串口/网络连接".to_owned());
        }
        let Some(port) = self.connected_port() else {
            return Err("未连接端口，无法发送".to_owned());
        };
        self.sender_validate_input(cx)?;
        let text = self.sender.input.read(cx).value().to_owned();
        let command = if self.sender.hex_mode {
            AppCommand::SendHex {
                port: PortId::new(port),
                hex: text.clone(),
                strict: self.sender.hex_strict,
            }
        } else {
            AppCommand::SendText {
                port: PortId::new(port),
                text: format!("{text}{}", self.sender.line_ending.suffix()),
            }
        };
        self.workbench
            .dispatch(command)
            .map_err(|error| error.to_string())?;
        self.record_send_history(text, cx);
        self.sender_error = None;
        self.status_message = "已提交发送".to_owned();
        Ok(())
    }

    pub(crate) fn apply_send_result(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.sender_error = None,
            Err(error) => {
                self.sender_error = Some(error.clone());
                self.status_message = error;
            }
        }
    }

    pub(crate) fn record_send_history(&mut self, text: String, cx: &Context<Self>) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let _ = cx;
        if self.settings.send_history.last() == Some(&text) {
            return;
        }
        self.settings.send_history.retain(|entry| entry != &text);
        self.settings.send_history.push(text);
        if self.settings.send_history.len() > config::MAX_SEND_HISTORY {
            let excess = self.settings.send_history.len() - config::MAX_SEND_HISTORY;
            self.settings.send_history.drain(0..excess);
        }
        self.sender.history_index = None;
        self.sender.history_recalled_text = None;
        self.sender.history_saved_input.clear();
        self.persist();
    }

    pub(crate) fn submit_send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let result = self.send_from_input(cx);
        self.apply_send_result(result);
        cx.notify();
    }

    pub(crate) fn network_settings(&self) -> tool_updater::NetworkSettings {
        let proxy = (!self.settings.network_proxy_url.trim().is_empty())
            .then(|| self.settings.network_proxy_url.trim().to_owned());
        tool_updater::NetworkSettings::with_proxy(proxy)
    }

    pub(crate) fn tick_marketplace(&mut self) -> bool {
        let mut changed = false;
        if let Some(handle) = self.market.refresh_handle.take() {
            if handle.is_finished() {
                self.market.refreshing = false;
                match handle.join() {
                    Ok(Ok(fetched)) => {
                        let diagnostics = fetched.network_diagnostics.summary();
                        self.market.view = Some(MarketplaceView::from(fetched.registry.clone()));
                        self.market.registry = Some(fetched.registry);
                        self.market.error = None;
                        self.status_message = format!("市场索引已刷新（{diagnostics}）");
                    }
                    Ok(Err(error)) => {
                        self.market.error = Some(error.clone());
                        self.status_message = error;
                    }
                    Err(_) => {
                        let message = "刷新市场索引线程异常退出".to_owned();
                        self.market.error = Some(message.clone());
                        self.status_message = message;
                    }
                }
                changed = true;
            } else {
                self.market.refresh_handle = Some(handle);
            }
        }
        if let Some(mut job) = self.market.install_job.take() {
            let raw = job.progress.load(Ordering::Relaxed) as f32 / 1000.0;
            self.market.progress.insert(job.plugin_id.clone(), raw);
            if let Some(handle) = job.handle.take() {
                if handle.is_finished() {
                    let id = job.plugin_id.clone();
                    let was_active = job.was_active;
                    let target_version = job.target_version.clone();
                    self.market.installing_ids.remove(&id);
                    self.market.progress.remove(&id);
                    match handle.join() {
                        Ok(Ok(())) => {
                            let _ = self.workbench.dispatch(AppCommand::DiscoverPlugins {
                                roots: vec![config::user_plugins_dir()],
                            });
                            if was_active {
                                self.market
                                    .pending_reenable
                                    .insert(id.clone(), target_version);
                                self.status_message = format!("插件 {id} 更新成功，正在恢复启用…");
                            } else {
                                self.status_message =
                                    format!("插件 {id} 安装成功，可在「已安装」启用");
                            }
                        }
                        Ok(Err(error)) => {
                            if was_active {
                                self.restore_plugin_after_failed_update(&id, &error);
                            } else {
                                self.status_message = format!("安装 {id} 失败：{error}");
                            }
                        }
                        Err(_) => {
                            if was_active {
                                self.restore_plugin_after_failed_update(&id, "线程异常退出");
                            } else {
                                self.status_message = format!("安装 {id} 线程异常退出");
                            }
                        }
                    }
                    changed = true;
                } else {
                    job.handle = Some(handle);
                    self.market.install_job = Some(job);
                    changed = true;
                }
            }
        }
        changed
    }

    pub(crate) fn start_marketplace_refresh(&mut self) {
        if self.market.refresh_handle.is_some() {
            return;
        }
        self.market.refreshing = true;
        self.market.error = None;
        self.status_message = "正在刷新插件市场索引…".to_owned();
        let url = self
            .market
            .url
            .clone()
            .unwrap_or_else(|| tool_marketplace::DEFAULT_REGISTRY_URL.to_owned());
        let network = self.network_settings();
        self.market.refresh_handle = Some(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(tool_marketplace::fetch_registry(&url, &network))
        }));
    }

    pub(crate) fn start_marketplace_install(&mut self, plugin_id: &str) {
        if self.market.install_job.is_some() {
            self.status_message = "已有插件正在安装，请稍候".to_owned();
            return;
        }
        let Some(entry) = self
            .market
            .registry
            .as_ref()
            .and_then(|registry| registry.plugins.iter().find(|p| p.id == plugin_id))
            .cloned()
        else {
            self.status_message = "市场条目不存在，请先刷新索引".to_owned();
            return;
        };
        let was_active = matches!(
            self.workbench.plugin_state(plugin_id),
            Some(PluginStateView::Running | PluginStateView::Enabled)
        );
        let target_version = entry.version.clone();
        self.market.pending_reenable.remove(plugin_id);
        self.pending_plugin_reloads.remove(plugin_id);
        if was_active {
            let _ = self.workbench.dispatch(AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            });
            let closed = self.cleanup_plugin_runtime(plugin_id);
            self.close_plugin_panels(&closed);
            self.settings.enabled_plugins.retain(|id| id != plugin_id);
            self.persist();
        }
        self.market.installing_ids.insert(plugin_id.to_owned());
        self.market.progress.insert(plugin_id.to_owned(), 0.0);
        let install_dir = config::user_plugins_dir();
        let network = self.network_settings();
        let progress = Arc::new(AtomicU64::new(0));
        let progress_clone = progress.clone();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(tool_marketplace::install_plugin(
                &entry,
                &install_dir,
                &network,
                move |downloaded, total| {
                    let pct = if total > 0 {
                        ((downloaded as f64 / total as f64) * 1000.0) as u64
                    } else {
                        0
                    };
                    progress_clone.store(pct, Ordering::Relaxed);
                },
            ))
        });
        self.market.install_job = Some(MarketplaceInstallJob {
            plugin_id: plugin_id.to_owned(),
            target_version,
            was_active,
            progress,
            handle: Some(handle),
        });
    }

    pub(crate) fn uninstall_plugin(&mut self, plugin_id: &str) {
        let plugin_dir = config::user_plugins_dir();
        let plugin_root = self
            .workbench
            .query_plugins()
            .summaries
            .into_iter()
            .find(|summary| summary.id == plugin_id)
            .map(|summary| std::path::PathBuf::from(summary.path));
        let was_active = matches!(
            self.workbench.plugin_state(plugin_id),
            Some(PluginStateView::Running | PluginStateView::Enabled)
        );
        if was_active
            && let Err(error) = self.workbench.dispatch(AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            })
        {
            log::warn!("marketplace: 卸载前禁用 {plugin_id} 失败（继续卸载）：{error}");
        }
        let target = match plugin_root {
            Some(root) if root.parent() == Some(plugin_dir.as_path()) => root,
            _ => plugin_dir.join(plugin_id),
        };
        if target.exists()
            && let Err(_remove_error) = std::fs::remove_dir_all(&target)
        {
            let old_dir = tool_marketplace::ensure_unique_dir(
                &plugin_dir.join(format!("{plugin_id}.old.{}", std::process::id())),
            );
            if let Err(error) = std::fs::rename(&target, &old_dir) {
                self.status_message = format!(
                    "卸载 {plugin_id} 失败：无法删除或暂存目录（{error}）。请先禁用该插件后重试"
                );
                return;
            }
            let _ = std::fs::remove_dir_all(&old_dir);
        }
        let _ = self.workbench.dispatch(AppCommand::DiscoverPlugins {
            roots: vec![plugin_dir],
        });
        let closed = self.cleanup_plugin_runtime(plugin_id);
        self.close_plugin_panels(&closed);
        self.pending_plugin_reloads.remove(plugin_id);
        self.plugin_restore_attempted.remove(plugin_id);
        self.settings.enabled_plugins.retain(|id| id != plugin_id);
        self.persist();
        self.status_message = format!("插件 {plugin_id} 已卸载");
    }

    pub(crate) fn set_plugin_enabled(&mut self, plugin_id: &str, enable: bool) {
        let command = if enable {
            AppCommand::EnablePlugin {
                plugin_id: plugin_id.to_owned(),
            }
        } else {
            AppCommand::DisablePlugin {
                plugin_id: plugin_id.to_owned(),
            }
        };
        match self.workbench.dispatch(command) {
            Ok(_) => {
                if enable {
                    if !self
                        .settings
                        .enabled_plugins
                        .iter()
                        .any(|id| id == plugin_id)
                    {
                        self.settings.enabled_plugins.push(plugin_id.to_owned());
                    }
                    self.status_message = format!("已启用插件 {plugin_id}");
                } else {
                    self.pending_plugin_reloads.remove(plugin_id);
                    self.settings.enabled_plugins.retain(|id| id != plugin_id);
                    let closed = self.cleanup_plugin_runtime(plugin_id);
                    self.close_plugin_panels(&closed);
                    self.status_message = format!("已禁用插件 {plugin_id}");
                }
                self.persist();
            }
            Err(error) => self.status_message = error.to_string(),
        }
    }
}

#[cfg(test)]
mod periodic_timing_tests {
    use crate::runtime::next_periodic_deadline;
    use std::time::{Duration, Instant};

    #[test]
    fn periodic_deadline_stays_on_fixed_grid_after_late_ticks() {
        let base = Instant::now();
        let interval = Duration::from_secs(1);
        let scheduled = base + interval;
        assert_eq!(
            next_periodic_deadline(scheduled, interval, base + Duration::from_millis(1010)),
            base + Duration::from_secs(2)
        );
        assert_eq!(
            next_periodic_deadline(scheduled, interval, base + Duration::from_millis(3000)),
            base + Duration::from_secs(4)
        );
        assert_eq!(
            next_periodic_deadline(scheduled, interval, base + Duration::from_millis(4050)),
            base + Duration::from_secs(5)
        );
    }
}
