//! Platform-neutral plugin presentation DTOs.
//!
//! Native and browser Lua plugins use the same manifest, source and DTOs.
//! Runtime adapters convert into these DTOs before they reach the UI.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginStateView {
    Discovered,
    Enabled,
    Running,
    Finished,
    Failed,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginDiagnosticSeverityView {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginDiagnosticView {
    pub severity: PluginDiagnosticSeverityView,
    pub code: String,
    pub plugin_id: Option<String>,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommandView {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginUiContributionView {
    pub id: String,
    pub slot: String,
    pub kind: String,
    pub title: Option<String>,
    pub command: Option<String>,
    pub tooltip: Option<String>,
    pub order: i32,
    pub enabled: bool,
    pub visible: bool,
    pub record_send_input: bool,
    pub default: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginPanelContributionView {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub config: std::collections::BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginSettingView {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub default: serde_json::Value,
    pub options: Vec<serde_json::Value>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub rows: Option<usize>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

/// Platform-neutral file dialog request raised by a plugin via `ctx.dialog.open_file`.
///
/// The UI decides when to display the dialog and calls [`PluginDialogRequest::respond`]
/// with the chosen path (or `None` when cancelled) so the blocked Lua task can resume.
pub struct PluginDialogRequest {
    pub plugin_id: String,
    pub title: String,
    pub filters: Vec<PluginDialogFilter>,
    responder: crossbeam_channel::Sender<Option<PathBuf>>,
}

impl PluginDialogRequest {
    pub(crate) fn new(
        plugin_id: String,
        title: String,
        filters: Vec<PluginDialogFilter>,
        responder: crossbeam_channel::Sender<Option<PathBuf>>,
    ) -> Self {
        Self {
            plugin_id,
            title,
            filters,
            responder,
        }
    }

    /// Deliver the dialog outcome to the waiting plugin task.
    ///
    /// Returns `false` when the plugin stopped while the dialog was open.
    pub fn respond(self, path: Option<PathBuf>) -> bool {
        self.responder.send(path).is_ok()
    }
}

impl From<tool_lua_host::DialogRequest> for PluginDialogRequest {
    fn from(request: tool_lua_host::DialogRequest) -> Self {
        Self::new(
            request.plugin_id,
            request.title,
            request
                .filters
                .into_iter()
                .map(|filter| PluginDialogFilter {
                    name: filter.name,
                    extensions: filter.extensions,
                })
                .collect(),
            request.response_sender,
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginContributesView {
    pub commands: Vec<PluginCommandView>,
    pub ui: Vec<PluginUiContributionView>,
    pub panels: Vec<PluginPanelContributionView>,
    pub settings: Vec<PluginSettingView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginSummaryView {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: String,
    pub runtime: String,
    pub state: PluginStateView,
    pub permissions: Vec<String>,
    pub contributes: PluginContributesView,
    pub path: String,
    pub last_error: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub homepage: Option<String>,
    pub repository: Option<String>,
    pub license: Option<String>,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub registered_commands: Vec<String>,
    pub missing_commands: Vec<String>,
    pub undeclared_commands: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PluginView {
    pub summaries: Vec<PluginSummaryView>,
    pub diagnostics: Vec<PluginDiagnosticView>,
}

/// Plugin intent crossing the Application boundary.
///
/// The native implementation executes these through `PluginManager`; the
/// browser implementation queues them for its Lua capability. Neither UI is
/// allowed to manipulate a Lua VM or host handle directly.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginCommand {
    Enable {
        plugin_id: String,
    },
    Disable {
        plugin_id: String,
    },
    Reload,
    Execute {
        plugin_id: String,
        command_id: String,
        context: serde_json::Value,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_dialog_request_round_trips_pick_and_cancel() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let request = PluginDialogRequest::new(
            "gcode-sender".to_owned(),
            "选择 G-code 文件".to_owned(),
            vec![PluginDialogFilter {
                name: "Marlin G-code".to_owned(),
                extensions: vec!["gcode".to_owned()],
            }],
            tx,
        );
        let picked = PathBuf::from("C:/jobs/test.gcode");
        assert!(request.respond(Some(picked.clone())));
        assert_eq!(rx.try_recv(), Ok(Some(picked)));

        let (tx, rx) = crossbeam_channel::bounded(1);
        let request = PluginDialogRequest::new(
            "gcode-sender".to_owned(),
            "选择 G-code 文件".to_owned(),
            Vec::new(),
            tx,
        );
        assert!(request.respond(None));
        assert_eq!(rx.try_recv(), Ok(None));
    }

    #[test]
    fn plugin_dialog_request_disconnected_receiver_reports_false() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        drop(rx);
        let request = PluginDialogRequest::new(
            "stopped-plugin".to_owned(),
            "选择文件".to_owned(),
            Vec::new(),
            tx,
        );
        assert!(!request.respond(None));
    }
}
