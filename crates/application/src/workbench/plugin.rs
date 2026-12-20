//! Plugin lifecycle, settings, diagnostics plumbing, and file authorization.
//!
//! The authoritative plugin state stays in `PluginManager`; this module only
//! projects it and forwards commands. Scan tasks are spawned here so the
//! command adapter never touches worker internals.

use tool_platform::storage::FileHandle;

use crate::plugin::PluginDialogRequest;

use super::{Workbench, pending};
use crate::command::CommandOutcome;
use crate::error::AppError;
use crate::task::{TaskKind, TaskResult};

impl Workbench {
    /// 插件运行时是否仍在关闭中：重启交接等下一帧的依据，来自 PluginManager 的权威状态。
    pub fn plugin_is_stopping(&mut self, plugin_id: &str) -> bool {
        self.plugin_manager.is_stopping(plugin_id)
    }

    pub fn process_plugin_lifecycle(&mut self) -> usize {
        // 自然结束/失败的运行时要在 update_runtime_states 里推进到 Finished/Failed
        // 并发出清理请求；事件队列本身不会推进这个状态。
        self.plugin_manager.reap_finished();
        self.plugin_manager.process_pending()
    }

    pub fn take_plugin_cleanup_requests(&mut self) -> Vec<String> {
        self.plugin_manager.take_cleanup_requests()
    }

    pub fn plugin_config_root(&self) -> String {
        self.plugin_manager.config_root().display().to_string()
    }

    pub fn plugin_settings(&self) -> Vec<(String, String, Vec<crate::query::PluginSettingView>)> {
        self.plugin_manager
            .plugin_settings()
            .into_iter()
            .map(|(plugin_id, plugin_name, settings)| {
                (
                    plugin_id,
                    plugin_name,
                    settings.into_iter().map(Into::into).collect(),
                )
            })
            .collect()
    }

    pub fn plugin_setting_value(
        &self,
        plugin_id: &str,
        key: &str,
        default: serde_json::Value,
    ) -> serde_json::Value {
        self.plugin_manager
            .config_store()
            .get(plugin_id, key, default)
    }

    pub fn plugin_setting_keys(&self, plugin_id: &str) -> Vec<String> {
        self.plugin_manager.config_store().keys(plugin_id)
    }

    pub fn set_plugin_setting(
        &self,
        plugin_id: &str,
        key: &str,
        value: serde_json::Value,
    ) -> Result<(), AppError> {
        self.plugin_manager
            .config_store()
            .set(plugin_id, key, value)
            .map_err(|error| AppError::Plugin(error.to_string()))
    }

    pub fn try_dialog_request(&self) -> Option<PluginDialogRequest> {
        self._dialog_receiver.try_recv().ok().map(Into::into)
    }

    pub fn authorize_plugin_file(&self, plugin_id: &str, file: FileHandle) {
        if let Some(path) = file.native_path() {
            self._file_broker.authorize(plugin_id, path.to_path_buf());
        }
    }

    pub fn clear_plugin_file_authorization(&self, plugin_id: &str) {
        self._file_broker.clear(plugin_id);
    }

    /// 用应用侧记录的插件根目录重扫一次（与 `DiscoverPlugins` 的区别只在根从哪来）。
    pub(super) fn spawn_reload_plugins(&mut self) -> CommandOutcome {
        let roots = self.plugin_manager.roots();
        let task_id = self.tasks.spawn(TaskKind::ReloadPlugins, move |_context| {
            tool_extension::PluginManager::scan_roots(&roots)
                .map(TaskResult::PluginsDiscovered)
                .map_err(|error| tool_extension::translate_error(&error))
        });
        pending(task_id, "正在扫描插件")
    }

    pub(super) fn spawn_discover_plugins(
        &mut self,
        roots: Vec<std::path::PathBuf>,
    ) -> CommandOutcome {
        let task_id = self
            .tasks
            .spawn(TaskKind::DiscoverPlugins, move |_context| {
                tool_extension::PluginManager::scan_roots(&roots)
                    .map(TaskResult::PluginsDiscovered)
                    .map_err(|error| tool_extension::translate_error(&error))
            });
        pending(task_id, "正在扫描插件")
    }

    pub(super) fn publish_plugin_command(
        &self,
        plugin_id: String,
        command_id: String,
        context: serde_json::Value,
    ) {
        let mut payload = context;
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("plugin_id".to_owned(), serde_json::json!(plugin_id));
            obj.insert("command".to_owned(), serde_json::json!(command_id));
            obj.insert("origin".to_owned(), serde_json::json!("host.command"));
        }
        self.bus.publish(tool_core::Event::new(
            tool_core::topics::PLUGIN_COMMAND_EXECUTE,
            "plugin.command",
            tool_core::Direction::Internal,
            tool_core::Payload::Json(payload),
        ));
    }
}
