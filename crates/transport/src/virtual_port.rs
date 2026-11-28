//! 内存虚拟串口：插件场景与 CI 使用，不访问硬件。
//!
//! 虚拟端口走与真实串口相同的 `SerialCommand` 队列与 TX/RX 事件链路，只是把
//! 命令执行换成直接回填成功并发布 TX 事件。

use tool_databus::DataBus;

use crate::events::{serial_rx_event, serial_tx_event};
use crate::worker::SerialCommand;

/// 插件场景测试使用的内存串口控制器。它走与真实串口相同的
/// `TransportManager::send_to` 和 DataBus TX/RX 事件链路。
#[derive(Clone)]
pub struct VirtualSerialPort {
    bus: DataBus,
    port_name: String,
}

impl VirtualSerialPort {
    pub(crate) fn new(bus: DataBus, port_name: String) -> Self {
        Self { bus, port_name }
    }

    pub fn port_name(&self) -> &str {
        &self.port_name
    }

    pub fn inject_rx(&self, bytes: impl Into<Vec<u8>>) {
        self.bus.publish(serial_rx_event(
            format!("serial:{}", self.port_name),
            bytes.into(),
        ));
    }
}

pub(crate) fn execute_virtual_command(bus: &DataBus, source: &str, command: SerialCommand) {
    match command {
        SerialCommand::Write { bytes, completion } => {
            bus.publish(serial_tx_event(source.to_owned(), bytes));
            if let Some(completion) = completion {
                let _ = completion.send(Ok(()));
            }
        }
        SerialCommand::SetDtr { completion, .. } | SerialCommand::SetRts { completion, .. } => {
            if let Some(completion) = completion {
                let _ = completion.send(Ok(()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TransportManager, serial_topics};
    use std::time::Duration;
    use tool_databus::TopicFilter;

    #[test]
    fn virtual_send_blocking_completes_after_tx_event() {
        let bus = DataBus::new();
        let tx = bus.subscribe_lossless(TopicFilter::exact(serial_topics::SERIAL_TX));
        let tm = TransportManager::new(bus);
        let virtual_port = tm.open_virtual_serial("VIRTUAL1").unwrap();

        tm.send_to_blocking(
            virtual_port.port_name(),
            b"hello".to_vec(),
            Duration::from_secs(1),
        )
        .unwrap();

        let event = tx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(event.payload.text_lossy(), "hello");
        tm.close_port_blocking(virtual_port.port_name(), Duration::from_secs(1))
            .unwrap();
    }

    #[test]
    fn virtual_close_then_immediate_reopen_waits_for_worker_exit() {
        let tm = TransportManager::new(DataBus::new());
        let first = tm.open_virtual_serial("VIRTUAL2").unwrap();
        tm.close_port(first.port_name());

        // Reopen is allowed to proceed immediately because close_port_blocking
        // waits for the old worker instead of merely setting its stop flag.
        let second = tm.open_virtual_serial("VIRTUAL2").unwrap();
        assert_eq!(second.port_name(), "VIRTUAL2");
        tm.close_port_blocking(second.port_name(), Duration::from_secs(1))
            .unwrap();
    }
}
