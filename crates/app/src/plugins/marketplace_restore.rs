use std::collections::HashMap;

use tool_application::AppCommand;

use crate::WorkbenchApp;
use crate::config;

fn ready_marketplace_reenables(
    pending: &HashMap<String, String>,
    observed_versions: &HashMap<String, String>,
) -> Vec<String> {
    pending
        .iter()
        .filter(|(id, version)| observed_versions.get(*id) == Some(*version))
        .map(|(id, _)| id.clone())
        .collect()
}

impl WorkbenchApp {
    pub(crate) fn restore_plugin_after_failed_update(&mut self, plugin_id: &str, error: &str) {
        self.plugin_restore_attempted.remove(plugin_id);
        self.pending_plugin_reloads.insert(plugin_id.to_owned());
        if !self
            .settings
            .enabled_plugins
            .iter()
            .any(|enabled| enabled == plugin_id)
        {
            self.settings.enabled_plugins.push(plugin_id.to_owned());
        }
        let _ = self.workbench.dispatch(AppCommand::DiscoverPlugins {
            roots: vec![config::user_plugins_dir()],
        });
        self.persist();
        self.status_message = format!("更新 {plugin_id} 失败：{error}（正在恢复原插件启用）");
    }

    /// Finish restoring plugins that were active before a marketplace update/reinstall.
    ///
    /// The install worker replaces the plugin directory while the plugin is stopped, then asks
    /// Workbench to rediscover plugins. Once the newly installed manifest version is visible we
    /// queue the normal reload path, which waits for the old Lua runtime to finish stopping and
    /// enables the updated plugin again.
    pub(crate) fn poll_marketplace_reenables(&mut self) -> bool {
        if self.market.pending_reenable.is_empty() {
            return false;
        }
        let observed_versions: HashMap<String, String> = self
            .workbench
            .query_plugins()
            .summaries
            .into_iter()
            .map(|summary| (summary.id, summary.version))
            .collect();
        let ready = ready_marketplace_reenables(&self.market.pending_reenable, &observed_versions);
        let mut changed = false;
        for plugin_id in ready {
            self.market.pending_reenable.remove(&plugin_id);
            self.plugin_restore_attempted.remove(&plugin_id);
            self.pending_plugin_reloads.insert(plugin_id.clone());
            if !self
                .settings
                .enabled_plugins
                .iter()
                .any(|enabled| enabled == &plugin_id)
            {
                self.settings.enabled_plugins.push(plugin_id.clone());
            }
            self.status_message = format!("插件 {plugin_id} 更新完成，正在重新启用…");
            changed = true;
        }
        if changed {
            self.persist();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reenable_waits_for_the_new_manifest_version() {
        let pending = HashMap::from([("gcode-sender".to_owned(), "1.0.0".to_owned())]);
        let old = HashMap::from([("gcode-sender".to_owned(), "0.9.0".to_owned())]);
        assert!(ready_marketplace_reenables(&pending, &old).is_empty());

        let updated = HashMap::from([("gcode-sender".to_owned(), "1.0.0".to_owned())]);
        assert_eq!(
            ready_marketplace_reenables(&pending, &updated),
            vec!["gcode-sender".to_owned()]
        );
    }
}
