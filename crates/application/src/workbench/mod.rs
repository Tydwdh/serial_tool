//! `Workbench` facade: construction, configuration, shared state fields, and
//! transport lifecycle entry points.
//!
//! Cohesive behaviour lives in child modules: read-only projections (`query`),
//! command effects (`command`), plugin lifecycle (`plugin`), task bookkeeping
//! (`task`), file export (`export`), and bus-facing values (`events`). The
//! facade remains the single entry point for callers; the `pub use` below
//! preserves the `tool_application::workbench::*` paths.

use std::collections::HashMap;

use tool_databus::DataBus;
use tool_extension::PluginManager;
use tool_lua_host::{DialogRequest, FileAccessBroker};
use tool_platform::storage::native::NativeFileService;
use tool_transport::{SerialPortDescriptor, TransportManager};

use crate::command::CommandOutcome;
use crate::query::NetworkPortConfig;
use crate::task::{TaskId, TaskManager};

mod command;
mod events;
mod export;
mod plugin;
mod query;
mod task;

pub use events::{EventSink, TransportEndpoint, UiEventSubscriptions};

#[derive(Debug, Clone)]
pub struct ApplicationConfig {
    pub selected_port: Option<String>,
    pub baud_rate: String,
    pub data_bits: String,
    pub stop_bits: String,
    pub parity: String,
    pub auto_reconnect: bool,
    /// Terminal display-block idle-finalize threshold, not a protocol merge window.
    pub terminal_merge_window_ms: u64,
    pub terminal_max_entries: usize,
    pub log_max_entries: usize,
    pub network_ports: Vec<NetworkPortConfig>,
    pub port_aliases: HashMap<String, String>,
    pub port_groups: HashMap<String, String>,
    pub enabled_plugins: Vec<String>,
    pub network_proxy_url: Option<String>,
}

impl Default for ApplicationConfig {
    fn default() -> Self {
        Self {
            selected_port: None,
            baud_rate: "115200".to_owned(),
            data_bits: "8".to_owned(),
            stop_bits: "1".to_owned(),
            parity: "none".to_owned(),
            auto_reconnect: true,
            terminal_merge_window_ms: 5,
            terminal_max_entries: 50_000,
            log_max_entries: 50_000,
            network_ports: Vec::new(),
            port_aliases: HashMap::new(),
            port_groups: HashMap::new(),
            enabled_plugins: Vec::new(),
            network_proxy_url: None,
        }
    }
}

pub struct Workbench {
    bus: DataBus,
    transport: TransportManager,
    file_service: NativeFileService,
    plugin_manager: PluginManager,
    app_config: ApplicationConfig,
    ports: Vec<SerialPortDescriptor>,
    selected_port: Option<String>,
    tasks: TaskManager,
    reconnect_tasks: HashMap<String, TaskId>,
    _file_broker: std::sync::Arc<FileAccessBroker>,
    _dialog_receiver: crossbeam_channel::Receiver<DialogRequest>,
}

impl Workbench {
    pub fn new(bus: DataBus) -> Self {
        let transport = TransportManager::new(bus.clone());
        let (dialog_sender, dialog_receiver) = crossbeam_channel::unbounded::<DialogRequest>();
        let file_broker = std::sync::Arc::new(FileAccessBroker::default());
        let mut pm = PluginManager::new(bus.clone(), transport.clone());
        pm.set_host_services(dialog_sender, file_broker.clone());
        Self {
            bus,
            transport,
            file_service: NativeFileService::new("."),
            plugin_manager: pm,
            app_config: ApplicationConfig::default(),
            ports: Vec::new(),
            selected_port: None,
            tasks: TaskManager::new(),
            reconnect_tasks: HashMap::new(),
            _file_broker: file_broker,
            _dialog_receiver: dialog_receiver,
        }
    }

    pub fn with_config(mut self, config: ApplicationConfig) -> Self {
        self.selected_port = config.selected_port.clone();
        self.app_config = config;
        self
    }

    pub fn tick(&mut self, _now_secs: f64) {
        self.poll_tasks();
    }

    /// 仅用于进程退出时释放串口资源。
    pub fn shutdown_serial(&self) {
        self.transport.close_serial();
    }

    pub fn set_transport_repaint_waker(
        &self,
        waker: std::sync::Arc<dyn tool_transport::RepaintWaker>,
    ) {
        self.transport.set_repaint_waker(waker);
    }

    /// 统一注册底层唤醒回调（传输 RX/TX + 后台任务事件 + 总线发布）。
    pub fn set_wake_hook(&self, hook: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.bus.set_wake_hook(std::sync::Arc::clone(&hook));
        self.tasks.set_wake_hook(std::sync::Arc::clone(&hook));
        let transport_waker: std::sync::Arc<dyn tool_transport::RepaintWaker> =
            std::sync::Arc::new(move || hook());
        self.transport.set_repaint_waker(transport_waker);
    }
}

fn pending(task_id: TaskId, message: impl Into<String>) -> CommandOutcome {
    CommandOutcome::Pending {
        task_id,
        message: message.into(),
    }
}

/// 「这个名字指的是不是这份已注册的网络端口配置」—— 全平台唯一的这一判定。
///
/// 两种形态都认：`display_name()`（`host:port`，本平台注册与 `workspace.json` 用的形态，
/// 也是 `TransportManager` 端口表的键）与 `port_id()`（`network://host:port`，wasm 侧网络行
/// 的键形态，见 `crates/app/src/web/serial.rs`）。写成一条而不是各站点抄一份，是因为它
/// 分叉过：`connect` / `start_reconnect` 只认前者，于是同一个 id 点名时连接、重连、关闭整个
/// 走错分支，而发送虽然被路由到网络分支，也会因端口表（以 `display_name()` 为键）查不到
/// 这个名字而拿到 `PortNotOpen` —— 两种形态其实谁都不好用，只是各处坏法不同；而
/// `RemoveNetworkPort` 删得掉的端口，换个名字就又当成串口。
///
/// 串口名不可能误命中：`port_id()` 恒以 `network://` 开头，而真实串口名是 `COMx` /
/// `/dev/tty*`；由 `headless.rs` 的 `network_port_ids_are_recognized_in_both_naming_forms`
/// 双向钉住（网络两形态 → `send_network`，普通串口名 → `send_serial`），
/// `network_ports_connect_and_reconnect_in_both_naming_forms` 钉住 connect / reconnect
/// 两条分支同样两形态都认。
fn network_config_matches(config: &NetworkPortConfig, port_name: &str) -> bool {
    config.display_name() == port_name
        || tool_platform::network_port_id(config).to_string() == port_name
}
