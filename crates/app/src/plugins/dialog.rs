use std::path::PathBuf;

use gpui::Context;
use tool_application::PluginDialogRequest;
use tool_core::{Direction, Event, Payload, topics};
use tool_platform::storage::FileHandle;

use crate::WorkbenchApp;

pub(crate) struct FileDialogState {
    pub(crate) tx: std::sync::mpsc::Sender<FileDialogResult>,
    pub(crate) rx: std::sync::mpsc::Receiver<FileDialogResult>,
    pending: Option<PendingFileDialog>,
}

impl FileDialogState {
    pub(crate) fn new(
        tx: std::sync::mpsc::Sender<FileDialogResult>,
        rx: std::sync::mpsc::Receiver<FileDialogResult>,
    ) -> Self {
        Self {
            tx,
            rx,
            pending: None,
        }
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
}

pub(crate) struct FileDialogResult {
    pub(crate) path: Option<PathBuf>,
}

enum PendingFileDialog {
    Form {
        owner: Option<String>,
        panel_id: String,
        field_id: String,
    },
    SshKey,
    Plugin(PluginDialogRequest),
}

impl WorkbenchApp {
    pub(crate) fn poll_file_dialogs(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        if let Ok(result) = self.file_dialog.rx.try_recv()
            && let Some(pending) = self.file_dialog.pending.take()
        {
            match pending {
                PendingFileDialog::Form {
                    owner,
                    panel_id,
                    field_id,
                } => {
                    if let Some(path) = result.path {
                        if let Some(owner) = owner.as_deref() {
                            self.workbench.authorize_plugin_file(
                                owner,
                                FileHandle::from_native_path(path.clone()),
                            );
                        }
                        self.workbench.publish_event(Event::new(
                            topics::UI_FORM_FILE_SELECTED,
                            "ui",
                            Direction::Internal,
                            Payload::Json(serde_json::json!({
                                "panel_id": panel_id,
                                "field_id": field_id,
                                "path": path.display().to_string(),
                            })),
                        ));
                        changed = true;
                    }
                }
                PendingFileDialog::SshKey => {
                    if let Some(path) = result.path {
                        let path = path.display().to_string();
                        self.ssh_panel.update(cx, |panel, cx| {
                            panel.set_key_path_from_browser(path, cx);
                        });
                    } else {
                        self.status_message = "已取消选择 SSH 私钥".to_owned();
                    }
                    changed = true;
                }

                PendingFileDialog::Plugin(request) => {
                    let plugin_id = request.plugin_id.clone();
                    if let Some(path) = result.path.as_ref() {
                        self.workbench.authorize_plugin_file(
                            &plugin_id,
                            FileHandle::from_native_path(path.clone()),
                        );
                    }
                    if !request.respond(result.path) {
                        self.workbench.clear_plugin_file_authorization(&plugin_id);
                    }
                    changed = true;
                }
            }
        }
        if self.file_dialog.pending.is_none() {
            if let Some(event) = self.ui_events.try_file_browse()
                && let Payload::Json(value) = event.payload
            {
                self.spawn_form_file_dialog(&value);
            } else if let Some(request) = self.workbench.try_dialog_request() {
                self.spawn_plugin_file_dialog(request);
            }
        }
        changed
    }

    fn spawn_form_file_dialog(&mut self, value: &serde_json::Value) {
        let panel_id = value
            .get("panel_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let field_id = value
            .get("field_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let owner = self.dynamic.owner_of(&panel_id).map(str::to_owned);
        let filters = value
            .get("filters")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|filter| {
                        let name = filter
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let extensions = filter
                            .get("extensions")
                            .and_then(serde_json::Value::as_array)
                            .map(|exts| {
                                exts.iter()
                                    .filter_map(|v| v.as_str().map(str::to_owned))
                                    .collect()
                            })
                            .unwrap_or_default();
                        (name, extensions)
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.spawn_file_picker(
            "选择文件".to_owned(),
            filters,
            PendingFileDialog::Form {
                owner,
                panel_id,
                field_id,
            },
        );
    }

    pub(crate) fn browse_ssh_private_key(&mut self, cx: &mut Context<Self>) {
        if self.file_dialog.pending.is_some() {
            self.status_message = "已有文件选择窗口打开，请先完成或取消".to_owned();
            cx.notify();
            return;
        }
        self.spawn_file_picker(
            "选择 SSH 私钥".to_owned(),
            Vec::new(),
            PendingFileDialog::SshKey,
        );
    }

    fn spawn_plugin_file_dialog(&mut self, request: PluginDialogRequest) {
        let title = if request.title.trim().is_empty() {
            "选择文件".to_owned()
        } else {
            request.title.trim().to_owned()
        };
        let filters = request
            .filters
            .iter()
            .map(|filter| (filter.name.clone(), filter.extensions.clone()))
            .collect();
        self.spawn_file_picker(title, filters, PendingFileDialog::Plugin(request));
    }

    fn spawn_file_picker(
        &mut self,
        title: String,
        filters: Vec<(String, Vec<String>)>,
        pending: PendingFileDialog,
    ) {
        let tx = self.file_dialog.tx.clone();
        let wake = self.wake.hook();
        self.file_dialog.pending = Some(pending);
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            for (name, extensions) in filters {
                let extensions: Vec<String> = extensions
                    .into_iter()
                    .map(|extension| extension.trim().trim_start_matches('.').to_owned())
                    .filter(|extension| !extension.is_empty() && extension != "*")
                    .collect();
                if extensions.is_empty() {
                    continue;
                }
                let refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(name, &refs);
            }
            let path = dialog.pick_file();
            let _ = tx.send(FileDialogResult { path });
            wake();
        });
    }
}
