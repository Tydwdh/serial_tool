//! 插件市场运行期状态与扩展点解析记录。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::thread::JoinHandle;

use tool_application::marketplace::MarketplaceView;

pub(crate) struct MarketplaceInstallJob {
    pub(crate) plugin_id: String,
    pub(crate) target_version: String,
    pub(crate) was_active: bool,
    pub(crate) progress: Arc<AtomicU64>,
    pub(crate) handle: Option<JoinHandle<Result<(), String>>>,
}

impl Drop for MarketplaceInstallJob {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            std::mem::forget(handle);
        }
    }
}

#[derive(Clone)]
pub(crate) struct ResolvedContribution {
    pub(crate) plugin_id: String,
    pub(crate) plugin_name: String,
    pub(crate) id: String,
    pub(crate) slot: String,
    pub(crate) kind: String,
    pub(crate) title: String,
    pub(crate) command: Option<String>,
    pub(crate) order: i32,
    pub(crate) enabled: bool,
    pub(crate) record_send_input: bool,
    pub(crate) default: serde_json::Value,
    pub(crate) permissions: Vec<String>,
    pub(crate) tooltip: Option<String>,
}

#[derive(Default)]
pub(crate) struct MarketplaceRuntime {
    pub(crate) view: Option<MarketplaceView>,
    pub(crate) registry: Option<tool_marketplace::Registry>,
    pub(crate) refreshing: bool,
    pub(crate) error: Option<String>,
    pub(crate) refresh_handle: Option<JoinHandle<Result<tool_marketplace::RegistryFetch, String>>>,
    pub(crate) install_job: Option<MarketplaceInstallJob>,
    pub(crate) installing_ids: HashSet<String>,
    pub(crate) progress: HashMap<String, f32>,
    pub(crate) pending_reenable: HashMap<String, String>,
    pub(crate) url: Option<String>,
}
