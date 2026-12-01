//! Shared serial UI primitives used by the Native and Web composition roots.
//!
//! The panel deliberately knows nothing about `Workbench`, `WebApplication`,
//! or a concrete transport. It renders a [`SerialView`] and returns
//! [`SerialAction`] values for the composition root to dispatch.
//!
//! 模块边界：顶部栏在 `top_bar`，分组端口列表与内联编辑器在 `port_list`，
//! 串口参数/发送/DTR-RTS 表单位于 `form`。所有类型仍是本模块的公开 API。

use egui::Ui;
use std::collections::BTreeMap;
use tool_platform::{SerialSettings, TransportCapabilities};

mod form;
mod port_list;
mod top_bar;

// The grouped row contains status, port name, alias editor and group selector.
// Below this width it is rendered as two explicit rows instead of relying on
// `horizontal_wrapped`, whose nested layout can place the wrapped editor on
// top of the status row in narrow docks.
pub(super) const PORT_INLINE_MIN_WIDTH: f32 = 560.0;

/// 串口参数下拉的候选值。顶部栏与设置表单共用，避免两处列表漂移。
pub(super) const BAUD_RATES: [u32; 11] = [
    9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600, 1_000_000, 2_000_000,
    3_000_000,
];
pub(super) const DATA_BITS: [u8; 4] = [5, 6, 7, 8];
pub(super) const STOP_BITS: [u8; 2] = [1, 2];

/// 未归入任何分组的端口所在的分组名，同时充当“该端口没有分组”的哨兵值。
pub(super) const UNGROUPED: &str = "未分组";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialPortItem {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub open: bool,
    pub connecting: bool,
    pub pending_reconnect: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SerialAction {
    Refresh,
    RequestPort,
    Connect {
        port: String,
        settings: SerialSettings,
    },
    Disconnect {
        port: String,
    },
    SendText {
        port: String,
        text: String,
    },
    SendHex {
        port: String,
        hex: String,
    },
    SetDtr {
        port: String,
        value: bool,
    },
    SetRts {
        port: String,
        value: bool,
    },
    CancelReconnect {
        port: String,
    },
    RemoveNetwork {
        port: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SerialTopBarAction {
    Refresh,
    RequestPort,
    Connect { port: String },
    Disconnect { port: String },
    Reconnect { port: String },
}

/// The platform-neutral serial controls shown in the application top bar.
///
/// Native and Web only adapt their transport state into this view and handle
/// the returned actions. Keeping the widget here prevents the two composition
/// roots from drifting in labels, spacing and button states.
pub struct SerialTopBarView<'a> {
    pub ports: &'a [SerialPortItem],
    pub aliases: &'a BTreeMap<String, String>,
    pub selected: &'a mut Option<String>,
    pub connected: Option<&'a str>,
    pub connecting: bool,
    /// 线路参数（波特率/数据位/停止位/校验）；端口打开时控件会被禁用，
    /// 改动只对下一次打开生效。
    pub settings: &'a mut SerialSettings,
    /// Web exposes the browser permission request from the shared top bar.
    /// Native keeps this disabled because its ports are already enumerated.
    pub show_request_port: bool,
}

/// Mutable UI state plus read-only transport data for one frame.
pub struct SerialView<'a> {
    pub ports: &'a [SerialPortItem],
    pub connected: Option<&'a str>,
    pub connecting: Option<&'a str>,
    pub status: &'a str,
    pub settings: &'a mut SerialSettings,
    pub send_input: &'a mut String,
    pub tx_hex: &'a mut bool,
    pub dtr: &'a mut bool,
    pub rts: &'a mut bool,
    pub capabilities: TransportCapabilities,
    /// Native keeps its richer grouped-port editor beside this shared core.
    pub show_ports: bool,
    /// The Native sender has a dedicated panel; Web keeps TX in Serial.
    pub show_sender: bool,
    /// Optional shared alias/group editor. Native can keep its richer device
    /// management surface, while Web uses this same row/group presentation
    /// instead of falling back to a flat port list.
    pub metadata: Option<SerialPortMetadata<'a>>,
}

pub struct SerialPortMetadata<'a> {
    pub aliases: &'a mut BTreeMap<String, String>,
    pub groups: &'a mut BTreeMap<String, String>,
}

pub struct SerialPanel;

impl SerialPanel {
    pub fn ui(ui: &mut Ui, view: &mut SerialView<'_>) -> Vec<SerialAction> {
        ui.heading("串口");
        ui.separator();
        Self::settings_ui(ui, view.settings);

        let mut actions = Self::port_list_ui(ui, view);
        if view.show_sender {
            Self::sender_ui(ui, view, &mut actions);
        }
        Self::signal_ui(ui, view, &mut actions);
        actions
    }
}
