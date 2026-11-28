//! Windows 原生串口句柄：overlapped I/O、DCB 配置与控制信号。
//!
//! `NativeSerialPort` 只持有 `HANDLE`；读/写都走 overlapped 路径并带超时，
//! `EventHandle`/`WakeEvent` 是本模块管理的两个事件句柄。探活逻辑在 `probe`。

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use windows_sys::Win32::Devices::Communication::{
    CLRDTR, CLRRTS, COMMTIMEOUTS, COMSTAT, ClearCommError, DCB, EVENPARITY, EscapeCommFunction,
    GetCommState, NOPARITY, ODDPARITY, ONESTOPBIT, PURGE_RXABORT, PURGE_RXCLEAR, PURGE_TXABORT,
    PURGE_TXCLEAR, PurgeComm, SETDTR, SETRTS, SetCommState, SetCommTimeouts, SetupComm,
    TWOSTOPBITS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_FAILED, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ, FILE_GENERIC_WRITE, OPEN_EXISTING,
    ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

use crate::{DataBits, Parity, SerialConfig, StopBits};

pub(crate) struct WakeEvent {
    pub(super) handle: HANDLE,
}

unsafe impl Send for WakeEvent {}
unsafe impl Sync for WakeEvent {}

impl WakeEvent {
    pub(crate) fn new() -> io::Result<Arc<Self>> {
        // Manual reset event. The worker resets it after draining queued commands.
        Ok(Arc::new(Self {
            handle: create_event(true)?,
        }))
    }

    pub(crate) fn set(&self) {
        unsafe {
            let _ = SetEvent(self.handle);
        }
    }

    pub(super) fn reset(&self) {
        unsafe {
            let _ = ResetEvent(self.handle);
        }
    }

    pub(super) fn raw(&self) -> HANDLE {
        self.handle
    }
}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub(super) struct EventHandle {
    pub(super) handle: HANDLE,
}

impl EventHandle {
    pub(super) fn new(manual_reset: bool) -> io::Result<Self> {
        Ok(Self {
            handle: create_event(manual_reset)?,
        })
    }

    pub(super) fn raw(&self) -> HANDLE {
        self.handle
    }

    pub(super) fn reset(&self) {
        unsafe {
            let _ = ResetEvent(self.handle);
        }
    }
}

impl Drop for EventHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub(super) struct NativeSerialPort {
    pub(super) handle: HANDLE,
}

unsafe impl Send for NativeSerialPort {}

impl Drop for NativeSerialPort {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub(super) enum ReadStart {
    Completed(usize),
    Pending,
}

impl NativeSerialPort {
    pub(super) fn open(config: &SerialConfig) -> io::Result<Self> {
        let path = windows_port_path(&config.port_name);
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                FILE_GENERIC_READ | FILE_GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(last_error());
        }

        let port = Self { handle };
        port.configure(config)?;
        Ok(port)
    }

    fn configure(&self, config: &SerialConfig) -> io::Result<()> {
        cvt(unsafe { SetupComm(self.handle, 64 * 1024, 64 * 1024) })?;
        cvt(unsafe {
            PurgeComm(
                self.handle,
                PURGE_RXABORT | PURGE_RXCLEAR | PURGE_TXABORT | PURGE_TXCLEAR,
            )
        })?;

        let mut dcb = DCB {
            DCBlength: size_of::<DCB>() as u32,
            ..Default::default()
        };
        cvt(unsafe { GetCommState(self.handle, &mut dcb) })?;
        dcb.BaudRate = config.baud_rate;
        dcb.ByteSize = match config.data_bits {
            DataBits::Five => 5,
            DataBits::Six => 6,
            DataBits::Seven => 7,
            DataBits::Eight => 8,
        };
        dcb.Parity = match config.parity {
            Parity::None => NOPARITY,
            Parity::Odd => ODDPARITY,
            Parity::Even => EVENPARITY,
        };
        dcb.StopBits = match config.stop_bits {
            StopBits::One => ONESTOPBIT,
            StopBits::Two => TWOSTOPBITS,
        };
        // DCB bitfield: fBinary=1, fParity follows parity, DTR/RTS enabled, no flow control.
        dcb._bitfield = 1 | ((config.parity != Parity::None) as u32) << 1 | (1 << 4) | (1 << 12);
        cvt(unsafe { SetCommState(self.handle, &dcb) })?;

        let timeouts = COMMTIMEOUTS {
            WriteTotalTimeoutConstant: 5000, // 写超时 5s
            ..Default::default()
        };
        cvt(unsafe { SetCommTimeouts(self.handle, &timeouts) })?;
        Ok(())
    }

    pub(super) fn start_read(
        &self,
        buf: &mut [u8],
        overlapped: &mut OVERLAPPED,
    ) -> io::Result<ReadStart> {
        let mut read = 0_u32;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read,
                overlapped,
            )
        };
        if ok != 0 {
            return Ok(ReadStart::Completed(read as usize));
        }
        let error = unsafe { GetLastError() };
        if error == ERROR_IO_PENDING {
            Ok(ReadStart::Pending)
        } else {
            Err(io::Error::from_raw_os_error(error as i32))
        }
    }

    pub(super) fn read_once(&self, buf: &mut [u8]) -> io::Result<usize> {
        let event = EventHandle::new(true)?;
        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };
        let mut read = 0_u32;
        let ok = unsafe {
            ReadFile(
                self.handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read,
                &mut overlapped,
            )
        };
        if ok != 0 {
            return Ok(read as usize);
        }
        // RX drain 的读也必须可超时：设备在 ReadFile 挂起后被拔掉时，
        // 这里若等 INFINITE 会永远不回到 probe/stop 检查，worker 无法 join。
        wait_overlapped_timeout(self.handle, &overlapped, event.raw(), 5_000)
    }

    pub(super) fn write_all(&self, mut buf: &[u8]) -> io::Result<()> {
        while !buf.is_empty() {
            let written = self.write_once(buf)?;
            if written == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "serial write completed with zero bytes",
                ));
            }
            buf = &buf[written..];
        }
        Ok(())
    }

    fn write_once(&self, buf: &[u8]) -> io::Result<usize> {
        let event = EventHandle::new(true)?;
        let mut overlapped = OVERLAPPED {
            hEvent: event.raw(),
            ..Default::default()
        };
        let mut written = 0_u32;
        let ok = unsafe {
            WriteFile(
                self.handle,
                buf.as_ptr(),
                buf.len() as u32,
                &mut written,
                &mut overlapped,
            )
        };
        if ok != 0 {
            return Ok(written as usize);
        }
        // A serial driver may leave an overlapped write pending indefinitely
        // (for example after unplug or flow-control trouble). Never let that
        // strand the per-port session and make every later command appear
        // frozen. The cancellation is completed before the stack OVERLAPPED
        // is released.
        wait_overlapped_timeout(self.handle, &overlapped, event.raw(), 5_000)
    }

    pub(super) fn bytes_to_read(&self) -> io::Result<usize> {
        let mut errors = 0_u32;
        let mut status = COMSTAT::default();
        cvt(unsafe { ClearCommError(self.handle, &mut errors, &mut status) })?;
        Ok(status.cbInQue as usize)
    }

    pub(super) fn set_dtr(&self, value: bool) -> io::Result<()> {
        cvt(unsafe { EscapeCommFunction(self.handle, if value { SETDTR } else { CLRDTR }) })
    }

    pub(super) fn set_rts(&self, value: bool) -> io::Result<()> {
        cvt(unsafe { EscapeCommFunction(self.handle, if value { SETRTS } else { CLRRTS }) })
    }
}

fn wait_overlapped_timeout(
    handle: HANDLE,
    overlapped: &OVERLAPPED,
    event: HANDLE,
    timeout_ms: u32,
) -> io::Result<usize> {
    let error = unsafe { GetLastError() };
    if error != ERROR_IO_PENDING {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let wait = if timeout_ms == INFINITE {
        let handles = [event];
        unsafe { WaitForMultipleObjects(1, handles.as_ptr(), 0, INFINITE) }
    } else {
        unsafe { WaitForSingleObject(event, timeout_ms) }
    };
    if wait == WAIT_FAILED {
        return Err(last_error());
    }
    if wait == WAIT_TIMEOUT {
        unsafe {
            let _ = CancelIoEx(handle, overlapped);
        }
        let mut transferred = 0_u32;
        let completed = unsafe {
            // bWait=TRUE is intentional: CancelIoEx only requests
            // cancellation; this call establishes that the kernel no longer
            // owns the OVERLAPPED before this function returns.
            GetOverlappedResult(handle, overlapped, &mut transferred, 1)
        };
        if completed != 0 {
            return Ok(transferred as usize);
        }
        let cancel_error = last_error();
        if cancel_error.raw_os_error() != Some(ERROR_OPERATION_ABORTED as i32) {
            return Err(cancel_error);
        }
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "serial write timed out",
        ));
    }
    let mut transferred = 0_u32;
    cvt(unsafe { GetOverlappedResult(handle, overlapped, &mut transferred, 0) })?;
    Ok(transferred as usize)
}

fn windows_port_path(port_name: &str) -> Vec<u16> {
    let path = if port_name.starts_with(r"\\.\") {
        port_name.to_owned()
    } else {
        format!(r"\\.\{port_name}")
    };
    OsStr::new(&path).encode_wide().chain(Some(0)).collect()
}

pub(super) fn cvt(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

/// 创建匿名事件句柄；句柄为空即失败，错误取 `GetLastError()`。
fn create_event(manual_reset: bool) -> io::Result<HANDLE> {
    let handle = unsafe { CreateEventW(null(), manual_reset as i32, 0, null()) };
    if handle.is_null() {
        return Err(last_error());
    }
    Ok(handle)
}

pub(super) fn last_error() -> io::Error {
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}
