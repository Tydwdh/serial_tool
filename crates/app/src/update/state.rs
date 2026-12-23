//! 自动更新运行期状态机存储。

#[cfg(not(target_os = "linux"))]
use std::sync::Arc;
#[cfg(not(target_os = "linux"))]
use std::sync::atomic::{AtomicBool, AtomicU64};
#[cfg(not(target_os = "linux"))]
use std::thread::JoinHandle;
#[cfg(not(target_os = "linux"))]
use std::time::Instant;

#[cfg(target_os = "linux")]
use gpui::Context;

#[cfg(not(target_os = "linux"))]
use crate::update::runtime::UpdatePhase;

#[cfg(not(target_os = "linux"))]
pub(crate) struct UpdateCheckResult {
    pub(crate) version: String,
    pub(crate) download_url: String,
    pub(crate) sha256: String,
    pub(crate) changelog: Vec<String>,
    pub(crate) tag: Option<String>,
    pub(crate) cached: bool,
}

#[cfg(not(target_os = "linux"))]
#[derive(Default)]
pub(crate) struct UpdateRuntime {
    pub(crate) latest_version: Option<String>,
    pub(crate) latest_tag: Option<String>,
    pub(crate) changelog: Vec<String>,
    pub(crate) download_progress: f32,
    pub(crate) download_downloaded: u64,
    pub(crate) download_total: u64,
    pub(crate) phase: UpdatePhase,
    pub(crate) error: Option<String>,
    pub(crate) check_handle: Option<JoinHandle<Result<UpdateCheckResult, String>>>,
    pub(crate) download_handle: Option<JoinHandle<Result<String, String>>>,
    pub(crate) download_url: Option<String>,
    pub(crate) expected_sha256: Option<String>,
    pub(crate) want_restart: bool,
    pub(crate) force_check: bool,
    pub(crate) download_progress_arc: Option<Arc<AtomicU64>>,
    pub(crate) download_bytes_arc: Option<Arc<(AtomicU64, AtomicU64)>>,
    pub(crate) download_cancel: Option<Arc<AtomicBool>>,
    pub(crate) auto_checked: bool,
    pub(crate) next_auto_check: Option<Instant>,
}

#[cfg(not(target_os = "linux"))]
impl UpdateRuntime {
    pub(crate) fn initial() -> Self {
        Self::default()
    }

    pub(crate) fn pinned_sha256(&self) -> Option<&str> {
        self.expected_sha256
            .as_deref()
            .filter(|pin| tool_updater::update_info::is_pinned_sha256(pin))
    }
}

#[cfg(target_os = "linux")]
#[derive(Default)]
pub(crate) struct UpdateRuntime;

#[cfg(target_os = "linux")]
impl UpdateRuntime {
    pub(crate) fn initial() -> Self {
        Self
    }
}

#[cfg(target_os = "linux")]
impl crate::WorkbenchApp {
    pub(crate) fn tick_update(&mut self, _cx: &mut Context<Self>) -> bool {
        false
    }
}
