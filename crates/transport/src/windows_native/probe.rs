//! 设备存活探测：`ClearCommError` 是同步 ioctl，设备消失后立即失败。
//!
//! 心跳只能证明句柄背后的设备还在；真正的“读永远不完成”要靠 worker 的空闲探测。

use std::io;
use windows_sys::Win32::Devices::Communication::{COMSTAT, ClearCommError};

use super::io::{NativeSerialPort, cvt};

impl NativeSerialPort {
    /// 空闲心跳：确认这个句柄背后的设备还在。
    ///
    /// 为什么不能只靠那条挂起的读：设备被拔出后驱动**不一定完成**那次 `ReadFile`，
    /// 于是 worker 活着、`alive` 为真、`status_for` 报 `open: true`，UI 一直显示
    /// "已连接"，直到用户手动重连、那次 `open_serial` 才失败。`ClearCommError` 是设备对象上
    /// 的同步 ioctl：设备消失后它立刻失败，不需要有数据到达，也不动读缓冲区（返回的只是一份
    /// 状态快照，与 `bytes_to_read` 用的是同一个调用）。
    pub(super) fn probe_alive(&self) -> io::Result<()> {
        let mut errors = 0_u32;
        let mut status = COMSTAT::default();
        cvt(unsafe { ClearCommError(self.handle, &mut errors, &mut status) })?;
        Ok(())
    }
}

/// 探测函数本身的测试：它必须在"不是活着的 COM 端口"的句柄上失败。
///
/// 这里能构造的边界就是"句柄有效但不是 COM 设备"（普通文件）—— 真正的"设备被拔出"要在
/// 有硬件的机器上拔线，CI 里造不出来。这条用例钉的是探测**接在同一个 `ClearCommError`
/// 路径上、并且失败确实会冒上来**：一旦有人把 `probe_alive` 改成恒 `Ok(())`（等于把心跳
/// 关掉），它立刻红。
#[cfg(all(test, windows))]
mod probe_tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING,
    };

    #[test]
    fn probe_alive_fails_on_a_handle_that_is_not_a_live_com_port() {
        let path = std::env::temp_dir().join("hw-probe-alive-fixture.tmp");
        std::fs::write(&path, b"x").expect("写夹具文件");
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(
            handle, INVALID_HANDLE_VALUE,
            "夹具文件必须能打开，否则这条用例没测到探测函数"
        );

        let port = NativeSerialPort { handle };
        assert!(
            port.probe_alive().is_err(),
            "非 COM 设备上的 ClearCommError 必须失败：心跳据此判设备失效"
        );
        drop(port);
        let _ = std::fs::remove_file(&path);
    }
}
