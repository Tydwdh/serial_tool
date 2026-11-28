//! 串口参数：数据位/停止位/校验位枚举、字符串解析与 `SerialConfig`。
//!
//! `SerialConfig` 是打开端口的输入；`From` 实现只负责映射到 `serialport` 的枚举，
//! 解析函数的默认值（无效输入落到 8/1/none）是既有行为，测试钉住。

use serde::{Deserialize, Serialize};
use serialport as sp;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DataBits {
    Five,
    Six,
    Seven,
    Eight,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopBits {
    One,
    Two,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Parity {
    None,
    Odd,
    Even,
}

/// 解析数据位字符串，无效输入默认 `DataBits::Eight`。
pub fn parse_data_bits(v: &str) -> DataBits {
    match v {
        "5" => DataBits::Five,
        "6" => DataBits::Six,
        "7" => DataBits::Seven,
        _ => DataBits::Eight,
    }
}

/// 解析停止位字符串，无效输入默认 `StopBits::One`。
pub fn parse_stop_bits(v: &str) -> StopBits {
    match v {
        "2" => StopBits::Two,
        _ => StopBits::One,
    }
}

/// 解析校验位字符串，无效输入默认 `Parity::None`。
pub fn parse_parity(v: &str) -> Parity {
    match v {
        "odd" => Parity::Odd,
        "even" => Parity::Even,
        _ => Parity::None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SerialConfig {
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: DataBits,
    pub stop_bits: StopBits,
    pub parity: Parity,
}

impl Default for SerialConfig {
    fn default() -> Self {
        Self {
            port_name: String::new(),
            baud_rate: 115_200,
            data_bits: DataBits::Eight,
            stop_bits: StopBits::One,
            parity: Parity::None,
        }
    }
}

impl From<DataBits> for sp::DataBits {
    fn from(v: DataBits) -> Self {
        match v {
            DataBits::Five => Self::Five,
            DataBits::Six => Self::Six,
            DataBits::Seven => Self::Seven,
            DataBits::Eight => Self::Eight,
        }
    }
}

impl From<StopBits> for sp::StopBits {
    fn from(v: StopBits) -> Self {
        match v {
            StopBits::One => Self::One,
            StopBits::Two => Self::Two,
        }
    }
}

impl From<Parity> for sp::Parity {
    fn from(v: Parity) -> Self {
        match v {
            Parity::None => Self::None,
            Parity::Odd => Self::Odd,
            Parity::Even => Self::Even,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_data_bits_default_and_valid() {
        assert_eq!(parse_data_bits("5"), DataBits::Five);
        assert_eq!(parse_data_bits("6"), DataBits::Six);
        assert_eq!(parse_data_bits("7"), DataBits::Seven);
        assert_eq!(parse_data_bits("8"), DataBits::Eight);
        assert_eq!(parse_data_bits("9"), DataBits::Eight); // 无效→默认 Eight
        assert_eq!(parse_data_bits(""), DataBits::Eight);
    }

    #[test]
    fn parse_stop_bits_default_and_valid() {
        assert_eq!(parse_stop_bits("1"), StopBits::One);
        assert_eq!(parse_stop_bits("2"), StopBits::Two);
        assert_eq!(parse_stop_bits("3"), StopBits::One); // 无效→默认 One
    }

    #[test]
    fn parse_parity_default_and_valid() {
        assert_eq!(parse_parity("none"), Parity::None);
        assert_eq!(parse_parity("odd"), Parity::Odd);
        assert_eq!(parse_parity("even"), Parity::Even);
        assert_eq!(parse_parity("mark"), Parity::None); // 无效→默认 None
    }
}
