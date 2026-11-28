//! 串口事件构造器与 topic 常量。
//!
//! 事件形状（topic、source、metadata 里的 `port`）只在这里定义一次；
//! worker、虚拟端口与网络端口都经由这些构造器发布。

use tool_core::{Direction, Event, Payload};

/// 串口 topic 常量。从 tool_core::topics 上移至此，core 中保留向后兼容 re-export。
pub mod serial_topics {
    pub const SERIAL_RX: &str = "transport.serial.default.rx";
    pub const SERIAL_TX: &str = "transport.serial.default.tx";
}

/// 从 source 字符串中提取端口名（去除 "serial:" 前缀）。
pub(crate) fn extract_port(source: &str) -> String {
    source.strip_prefix("serial:").unwrap_or(source).to_owned()
}

/// 构建串口事件的通用方法。
fn serial_event(
    topic: &str,
    direction: Direction,
    source: impl Into<String>,
    bytes: Vec<u8>,
) -> Event {
    let source = source.into();
    let port = extract_port(&source);
    Event::new(topic, source, direction, Payload::Bytes(bytes))
        .with_metadata(serde_json::json!({ "port": port }))
}

/// 构建串口 RX 事件。
pub fn serial_rx_event(source: impl Into<String>, bytes: Vec<u8>) -> Event {
    serial_event(serial_topics::SERIAL_RX, Direction::Rx, source, bytes)
}

/// 构建串口 TX 事件。
pub fn serial_tx_event(source: impl Into<String>, bytes: Vec<u8>) -> Event {
    serial_event(serial_topics::SERIAL_TX, Direction::Tx, source, bytes)
}
