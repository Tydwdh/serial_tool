//! 端口描述与状态快照：`PortType`、`SerialPortDescriptor`、`TransportStatus`，
//! 以及端口名自然排序的 key。
//!
//! 这些类型是 UI/插件读取的只读视图；排序 key 保证端口列表顺序稳定。

use serde::{Deserialize, Serialize};
use serialport as sp;

/// 串口类型描述。从 `serialport::SerialPortType` 映射而来。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum PortType {
    /// USB 串口，可选附带产品名。
    #[serde(rename = "usb")]
    Usb(String),
    /// 蓝牙串口。
    #[serde(rename = "bluetooth")]
    Bluetooth,
    /// PCI 串口。
    #[serde(rename = "pci")]
    Pci,
    /// 网络模拟串口（WebSocket + JSON-RPC gcode 桥，Nexus Prime 等 Klipper 服务器）。
    #[serde(rename = "network")]
    Network,
    /// 交互式 SSH 串口会话（系统 OpenSSH 进程透传）。
    #[serde(rename = "ssh")]
    Ssh,
    /// 未知类型。
    #[default]
    #[serde(rename = "unknown")]
    Unknown,
}

impl std::fmt::Display for PortType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usb(product) => {
                if product.is_empty() {
                    write!(f, "USB")
                } else {
                    write!(f, "{product}")
                }
            }
            Self::Bluetooth => write!(f, "Bluetooth"),
            Self::Pci => write!(f, "PCI"),
            Self::Network => write!(f, "网络"),
            Self::Ssh => write!(f, "SSH"),
            Self::Unknown => write!(f, ""),
        }
    }
}

pub(crate) fn from_serialport_type(port_type: sp::SerialPortType) -> PortType {
    match port_type {
        sp::SerialPortType::UsbPort(usb) => {
            PortType::Usb(usb.product.unwrap_or_else(|| "USB".to_owned()))
        }
        sp::SerialPortType::BluetoothPort => PortType::Bluetooth,
        sp::SerialPortType::PciPort => PortType::Pci,
        sp::SerialPortType::Unknown => PortType::Unknown,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SerialPortDescriptor {
    pub port_name: String,
    pub port_type: PortType,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransportStatus {
    pub open: bool,
    pub port_name: Option<String>,
    pub baud_rate: Option<u32>,
    /// 网络模拟串口连接中（异步连接尚未完成）。
    #[serde(default)]
    pub connecting: bool,
}

impl TransportStatus {
    pub fn closed() -> Self {
        Self {
            open: false,
            port_name: None,
            baud_rate: None,
            connecting: false,
        }
    }
}

pub fn natural_sort_key(name: &str) -> (String, u64) {
    let prefix: String = name.chars().take_while(|c| !c.is_ascii_digit()).collect();
    let number: u64 = name
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(0);
    (prefix, number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort_key_extracts_prefix_and_number() {
        assert_eq!(natural_sort_key("COM3"), ("COM".to_owned(), 3));
        assert_eq!(natural_sort_key("COM10"), ("COM".to_owned(), 10));
        assert_eq!(natural_sort_key("USB0"), ("USB".to_owned(), 0));
    }
}
