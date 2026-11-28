//! 读路径的跨次状态与常量。
//!
//! `ReadState` 里保存挂起读的首字节与探测失败计数；`cancel_pending_read` 负责在
//! 释放栈上 OVERLAPPED 之前确认内核已不再持有它。

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// 空闲等待的单次上限：到点就做一次存活探测（[`NativeSerialPort::probe_alive`]）。
///
/// 取值权衡：设备失效到句柄被判死最多晚这么久，代价是每秒一次 `ClearCommError`。
pub(super) const IDLE_PROBE_MS: u32 = 1_000;

/// 连续这么多次探测失败才判定设备已失效（每秒探一次）。
pub(super) const PROBE_FAILURES_BEFORE_DEAD: u32 = 2;

/// 读路径的可变状态：跨多次等待保持。
pub(super) struct ReadState {
    pub(super) pending: bool,
    pub(super) first_byte: [u8; 1],
    /// 连续探测失败次数（成功一次就清零）。
    pub(super) probe_failures: u32,
}

/// MSDN 契约：`CancelIoEx` 返回 ≠ I/O 完成，必须经 `GetOverlappedResult` 确认取消完成
/// 方可释放栈上的 OVERLAPPED，否则内核/驱动仍持有其引用。
pub(super) fn cancel_pending_read(handle: HANDLE, overlapped: &OVERLAPPED) {
    unsafe {
        let _ = CancelIoEx(handle, overlapped);
        let mut transferred = 0_u32;
        // bWait=TRUE：CancelIoEx 只请求取消，必须等 GetOverlappedResult 确认
        // 内核不再持有这个栈上 OVERLAPPED 后才能返回。
        let _ = GetOverlappedResult(handle, overlapped, &mut transferred, 1);
    }
}
