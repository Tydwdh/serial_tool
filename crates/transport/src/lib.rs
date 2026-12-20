//! 串口 / 网络串口 / 虚拟串口的端口 worker 生命周期管理。
//!
//! 本文件只保留 crate 的公开表面与 `RepaintWaker` 契约；实现按职责分在
//! `manager`（`TransportManager` 外观、打开与发送路径）、`close`（关闭路径与关闭原因）、
//! `worker`（`SerialCommand` 协议与共享串口 worker）、`virtual_port`、`network`、
//! `config`、`descriptor`、`error` 与 `events`。
//!
//! 不变量：公共方法签名、事件 topic/负载、错误文案与 worker 时序与拆分前一致；
//! 所有旧的 `tool_transport::*` 路径由本文件的 `pub use` 保持不变。

mod close;
mod config;
mod descriptor;
mod error;
mod events;
mod manager;
mod network;
mod ssh;
mod virtual_port;
mod worker;

#[cfg(windows)]
mod windows_native;

pub use close::{CloseReason, SerialClosed, serial_closed_from_event};
pub use config::{
    DataBits, Parity, SerialConfig, StopBits, parse_data_bits, parse_parity, parse_stop_bits,
};
pub use descriptor::{PortType, SerialPortDescriptor, TransportStatus, natural_sort_key};
pub use error::{TransportError, TransportResult, translate_error};
pub use events::{serial_rx_event, serial_topics, serial_tx_event};
pub use manager::TransportManager;
pub use network::NetworkSerialConfig;
pub use ssh::{SshSerialConfig, SshTerminalEvent, SshTerminalSession};
pub use virtual_port::VirtualSerialPort;

pub(crate) use events::extract_port;
pub(crate) use manager::AliveGuard;
pub(crate) use worker::{SerialCommand, wait_for_completion};

/// UI 重绘唤醒器。由 app 层注入，worker 在 publish RX/TX 事件后调用，
/// 使 UI 立即重绘而非等待 80ms 轮询。
///
/// 实现应为 `Weak::upgrade + has_repaint + request_repaint` 的轻量闭包。
/// 失败（Weak 失效）必须静默忽略，不得 panic。
pub trait RepaintWaker: Send + Sync + 'static {
    fn wake(&self);
}

impl<F: Fn() + Send + Sync + 'static> RepaintWaker for F {
    fn wake(&self) {
        (self)();
    }
}
