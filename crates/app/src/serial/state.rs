//! 串口分行缓冲与自动重连状态。

use std::time::Instant;

pub(crate) struct PendingSerialLine {
    pub(crate) bytes: Vec<u8>,
    pub(crate) timestamp: String,
    pub(crate) last_instant: Instant,
    pub(crate) skip_leading_lf: bool,
    pub(crate) partial_row_id: Option<u64>,
}

pub(crate) struct ReconnectState {
    pub(crate) port: String,
    pub(crate) next: Instant,
    pub(crate) attempts: u32,
    pub(crate) display_tenths: u32,
}
