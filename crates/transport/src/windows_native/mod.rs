//! Windows 原生串口 worker：overlapped 读 + 空闲探活 + 命令 FIFO。
//!
//! `NativeWorker` 是 Windows 上唯一的生产 worker。退出路径（正常返回或错误）都在
//! `run_impl` 里先收干净挂起的读，`run` 负责把 `alive` 交给 `AliveGuard` 清位。
//! 句柄 I/O 在 `io`，探活在 `probe`，跨次读状态在 `state`。

mod io;
mod probe;
mod state;

use std::io as stdio;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};

use crate::RepaintWaker;
use crossbeam_channel::{Receiver, Sender};
use tool_core::{Event, LogLevel};
use tool_databus::DataBus;
use windows_sys::Win32::Foundation::{
    ERROR_OPERATION_ABORTED, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::WaitForMultipleObjects;

use crate::{SerialCommand, SerialConfig, TransportResult, serial_rx_event, serial_tx_event};

pub(crate) use io::WakeEvent;

use io::{EventHandle, NativeSerialPort, ReadStart, last_error};
use state::{IDLE_PROBE_MS, PROBE_FAILURES_BEFORE_DEAD, ReadState, cancel_pending_read};

// 参数即工作线程的整套运行环境，函数体第一行就把它们原样搬进 `NativeWorker`。
// 再包一层 worker 上下文结构体只会多出一个只为跨 spawn 边界搬运同一批值而存在
// 的载体类型，可读性反而更差。7 个参数正好在 clippy 的阈值上，因此这里**不需要**
// 豁免；将来若再加参数，请改签名而不是把豁免加回模块级。
pub(crate) fn spawn_native_serial_worker(
    config: &SerialConfig,
    command_rx: Receiver<SerialCommand>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    bus: DataBus,
    source: String,
    repaint_waker: Option<Arc<dyn RepaintWaker>>,
) -> TransportResult<(JoinHandle<()>, Arc<WakeEvent>)> {
    let port = NativeSerialPort::open(config)?;
    let wake = WakeEvent::new()?;
    let worker_wake = Arc::clone(&wake);
    let join = thread::spawn(move || {
        NativeWorker {
            port,
            command_rx,
            wake: worker_wake,
            stop,
            alive,
            bus,
            source,
            repaint_waker,
        }
        .run();
    });
    Ok((join, wake))
}

struct NativeWorker {
    port: NativeSerialPort,
    command_rx: Receiver<SerialCommand>,
    wake: Arc<WakeEvent>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    bus: DataBus,
    source: String,
    repaint_waker: Option<Arc<dyn RepaintWaker>>,
}

impl NativeWorker {
    fn run(self) {
        // 线程退出（正常返回 **或 run_impl() panic 展开**）时清 alive。原先这里是
        // 函数尾的显式 store：非 panic 路径都能走到，展开路径整体跳过 —— 同一个
        // 僵尸端口缺陷，只是站点不同。Release 与调用方的 Acquire load 配对。
        let _alive_guard = crate::AliveGuard(Arc::clone(&self.alive));
        match self.run_impl() {
            Ok(()) => {}
            Err(error)
                if !self.stop.load(Ordering::Relaxed)
                    && error.raw_os_error() != Some(ERROR_OPERATION_ABORTED as i32) =>
            {
                publish_port_error(&self.bus, &self.source, format_args!("串口错误：{error}"));
            }
            Err(_) => {}
        }
    }

    fn run_impl(&self) -> stdio::Result<()> {
        let read_event = EventHandle::new(true)?;
        let mut read_overlapped = OVERLAPPED {
            hEvent: read_event.raw(),
            ..Default::default()
        };
        let mut state = ReadState {
            pending: false,
            first_byte: [0_u8; 1],
            probe_failures: 0,
        };
        let result = self.run_loop(&read_event, &mut read_overlapped, &mut state);
        // 任何退出路径（正常返回或错误）都要先把挂起的读收干净：OVERLAPPED 活在本帧栈上，
        // 带着未完成的 IRP 返回会让内核继续引用已失效的栈内存（`cancel_pending_read` 的契约）。
        // 从前只有 stop 那两条分支自己取消，`?` 冒出去的失败路径（写失败、探测失败、
        // `start_read` 失败）都直接返回 —— 那些路径上正好都有一条挂起的读。
        if state.pending {
            cancel_pending_read(self.port.handle, &read_overlapped);
        }
        result
    }

    fn run_loop(
        &self,
        read_event: &EventHandle,
        read_overlapped: &mut OVERLAPPED,
        state: &mut ReadState,
    ) -> stdio::Result<()> {
        loop {
            if self.stop.load(Ordering::Acquire) {
                return Ok(());
            }

            drain_commands(
                &self.port,
                &self.command_rx,
                &self.bus,
                &self.source,
                &self.repaint_waker,
            )?;
            if self.stop.load(Ordering::Acquire) {
                return Ok(());
            }

            if !state.pending && self.try_start_read(read_event, read_overlapped, state)? {
                continue;
            }

            match self.wait_for_io(read_event)? {
                IoWait::Read => {
                    if !self.complete_read(state, read_overlapped)? {
                        return Ok(());
                    }
                }
                IoWait::Wake => self.wake.reset(),
                IoWait::Timeout => self.probe_after_idle(state)?,
                IoWait::Other => {}
            }
        }
    }

    /// 发起一次 overlapped 读；`Ok(true)` 表示读已同步完成（调用方继续循环），
    /// `Ok(false)` 表示挂起，需要进入等待。
    fn try_start_read(
        &self,
        read_event: &EventHandle,
        read_overlapped: &mut OVERLAPPED,
        state: &mut ReadState,
    ) -> stdio::Result<bool> {
        read_event.reset();
        match self
            .port
            .start_read(&mut state.first_byte, read_overlapped)?
        {
            ReadStart::Completed(size) => {
                if size > 0 {
                    publish_available(
                        &self.port,
                        &self.bus,
                        &self.source,
                        &state.first_byte[..size],
                        &self.stop,
                        &self.repaint_waker,
                    )?;
                }
                Ok(true)
            }
            ReadStart::Pending => {
                state.pending = true;
                Ok(false)
            }
        }
    }

    /// 有上限地等待读事件 / 唤醒事件；超时由调用方做一次存活探测。
    ///
    /// 上限的意义：设备被拔出后驱动**不一定会完成**那次 overlapped 读，只靠
    /// "读失败"自证死亡的话，worker 会一直活着、`status_for` 一直报 open、
    /// UI 一直显示"已连接"，直到用户手动重连时那次 open 才失败。
    fn wait_for_io(&self, read_event: &EventHandle) -> stdio::Result<IoWait> {
        let handles = [read_event.raw(), self.wake.raw()];
        let wait = unsafe {
            WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, IDLE_PROBE_MS)
        };
        if wait == WAIT_FAILED {
            return Err(last_error());
        }
        if wait == WAIT_TIMEOUT {
            return Ok(IoWait::Timeout);
        }
        if wait == WAIT_OBJECT_0 {
            return Ok(IoWait::Read);
        }
        if wait == WAIT_OBJECT_0 + 1 {
            return Ok(IoWait::Wake);
        }
        Ok(IoWait::Other)
    }

    /// 收尾挂起读。`Ok(false)` 表示 stop 已被请求（调用方正常退出），
    /// `Err` 才是真正的链路失败。
    fn complete_read(
        &self,
        state: &mut ReadState,
        read_overlapped: &OVERLAPPED,
    ) -> stdio::Result<bool> {
        let mut transferred = 0_u32;
        let ok =
            unsafe { GetOverlappedResult(self.port.handle, read_overlapped, &mut transferred, 0) };
        state.pending = false;
        if ok == 0 {
            let error = last_error();
            if self.stop.load(Ordering::Relaxed) {
                return Ok(false);
            }
            if error.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) {
                // 非 stop 的 `ABORTED`：设备被意外移除时，驱动会取消挂起的读。
                // 从前这里直接 `return Ok(())` —— 日志与事件一个都没有。
                publish_port_error(
                    &self.bus,
                    &self.source,
                    "读操作被系统取消（设备可能已被拔出或链路失效）",
                );
            }
            return Err(error);
        }
        if transferred > 0 {
            publish_available(
                &self.port,
                &self.bus,
                &self.source,
                &state.first_byte[..(transferred as usize).min(state.first_byte.len())],
                &self.stop,
                &self.repaint_waker,
            )?;
        }
        Ok(true)
    }

    /// 空闲等待到点后探活。连续两次失败才判死：一次驱动打嗝不值得掐掉一条
    /// 还能用的链路，而真的失效多等一秒也不影响（UI 会亮明原因并自动重连）。
    fn probe_after_idle(&self, state: &mut ReadState) -> stdio::Result<()> {
        match self.port.probe_alive() {
            Ok(()) => {
                state.probe_failures = 0;
                Ok(())
            }
            Err(error) => {
                state.probe_failures += 1;
                if state.probe_failures >= PROBE_FAILURES_BEFORE_DEAD {
                    return Err(error);
                }
                Ok(())
            }
        }
    }
}

/// `WaitForMultipleObjects` 的解析结果；`Other` 保持原实现的“继续循环”行为。
enum IoWait {
    Read,
    Wake,
    Timeout,
    Other,
}

/// 把命令的执行结果回填给等待方：**错误按值搬进通道**，kind 与原始码都跟着走
/// （第 42 轮）。旧写法发的是 `ToString` 文案，等待方只能重新包一条
/// `ErrorKind::Other`，`translate_error` 按 kind 分派的那几臂因此永不命中。
/// `stdio::Error` 不是 `Clone`，所以调用点此后不能再用它 —— 需要先记日志的都在此之前记完，
/// 只有写失败那一臂还要把原件交给 `NativeWorker::run`，那里发的是同 kind 同文案的副本
/// （见 `drain_commands`）。按值接管 `completion`，发送句柄就在本行析构 ——
/// 与原内联写法同一个丢弃点。
fn report_completion(completion: Option<Sender<stdio::Result<()>>>, result: stdio::Result<()>) {
    if let Some(completion) = completion {
        let _ = completion.send(result);
    }
}

/// 给等待方的"同一条错误"：kind 与 `Display` 与原件逐字一致，只有 `raw_os_error()`
/// 不再带上。通道另一头（`wait_for_completion` → `TransportError::Io` →
/// `translate_error`）只读 kind 与文案，第 41 轮已核实原始码在那条路上不多出任何命中；
/// 反过来 `NativeWorker::run` 要读 `raw_os_error()` 来抑制"关闭中被取消"的噪声日志，
/// 所以那份保留原件。一个非 `Clone` 的值、两个消费者，只能有一个拿到本体。
fn completion_copy(error: &stdio::Error) -> stdio::Error {
    stdio::Error::new(error.kind(), error.to_string())
}

/// 发布一条 `transport.serial` 系统错误日志。端口名用 `trim_start_matches`，它会去掉
/// 连续多个 `serial:` 前缀 —— 与 `extract_port` 的单次 `strip_prefix` 口径并不相同。
fn publish_port_error(bus: &DataBus, source: &str, detail: impl std::fmt::Display) {
    bus.publish(Event::system_log(
        LogLevel::Error,
        "transport.serial",
        format!("{} {detail}", source.trim_start_matches("serial:")),
    ));
}

fn drain_commands(
    port: &NativeSerialPort,
    command_rx: &Receiver<SerialCommand>,
    bus: &DataBus,
    source: &str,
    repaint_waker: &Option<Arc<dyn RepaintWaker>>,
) -> stdio::Result<()> {
    while let Ok(command) = command_rx.try_recv() {
        match command {
            SerialCommand::Write { bytes, completion } => {
                let result = port.write_all(&bytes);
                // 两个消费者、一个 `stdio::Error`（不是 Clone）：原件要跟着 `result?` 交给
                // `NativeWorker::run`（它读 `raw_os_error()` 抑制"关闭中被取消"的噪声日志），
                // 所以这里给通道发同 kind 同文案的副本 —— 等待方要的按 kind 判定不再
                // 被抹成 `ErrorKind::Other`。
                report_completion(
                    completion,
                    result.as_ref().map(|_| ()).map_err(completion_copy),
                );
                result?;
                bus.publish(serial_tx_event(source.to_owned(), bytes));
                if let Some(w) = repaint_waker {
                    w.wake();
                }
            }
            SerialCommand::SetDtr { value, completion } => {
                let result = port.set_dtr(value);
                // 先记日志再按值交给通道（反过来就没有原件可发了）。
                if let Err(error) = &result {
                    publish_port_error(bus, source, format_args!("设置 DTR 失败：{error}"));
                }
                report_completion(completion, result);
            }
            SerialCommand::SetRts { value, completion } => {
                let result = port.set_rts(value);
                if let Err(error) = &result {
                    publish_port_error(bus, source, format_args!("设置 RTS 失败：{error}"));
                }
                report_completion(completion, result);
            }
        }
    }
    Ok(())
}

fn publish_available(
    port: &NativeSerialPort,
    bus: &DataBus,
    source: &str,
    first: &[u8],
    stop: &AtomicBool,
    repaint_waker: &Option<Arc<dyn RepaintWaker>>,
) -> stdio::Result<()> {
    let mut data = Vec::with_capacity(first.len() + 4096);
    data.extend_from_slice(first);

    // 排空循环加 stop 检查 + 预算，复刻 lib.rs 的 MAX_EXTRA_READS=8 / 5ms 模式，
    // 防止高速持续 RX（USB-CDC cbInQue 始终 >0）下循环无法退出，导致 worker 回不到
    // run_impl 顶部 stop 检查、close_port_blocking 超时。
    const MAX_EXTRA_READS: usize = 8;
    const MAX_EXTRA_READ_DURATION_MS: u64 = 5;
    let started = std::time::Instant::now();
    let mut extra_reads = 0usize;

    loop {
        if stop.load(Ordering::Relaxed)
            || extra_reads >= MAX_EXTRA_READS
            || started.elapsed() > std::time::Duration::from_millis(MAX_EXTRA_READ_DURATION_MS)
        {
            break;
        }
        let queued = port.bytes_to_read()?;
        if queued == 0 {
            break;
        }
        let mut buffer = vec![0_u8; queued.min(4096)];
        let size = port.read_once(&mut buffer)?;
        if size == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..size]);
        extra_reads += 1;
        if size < buffer.len() {
            break;
        }
    }

    if !data.is_empty() {
        bus.publish(serial_rx_event(source.to_owned(), data));
        if let Some(w) = repaint_waker {
            w.wake();
        }
    }
    Ok(())
}

/// Windows 生产入口的 **guard 站点**测试。
///
/// 本文件整体由 `lib.rs` 的 `#[cfg(windows)] mod windows_native;` 门控，故这里的
/// `windows` 只是把意图写在明面上：非 Windows 的 cfg 路径不编译、也就不需要这条测试。
///
/// 它补上的是 `AliveGuard` 那条共享单测覆盖不到的另一半事实：**那句 guard 确实挂在
/// `NativeWorker::run` 上**。原先"构造不出 NativeSerialPort 所以测不了"的说法不成立
/// —— 该类型只是 `{ handle: HANDLE }`，`WakeEvent::new()` 不需要端口，而 `run_impl`
/// 的第一条语句在 `stop` 已置位时直接 `return Ok(())`：`read_pending == false` 意味着
/// 没有 CancelIoEx / GetOverlappedResult，也没有 WaitForMultipleObjects，全程不碰句柄、
/// 不阻塞、不依赖硬件。
///
/// 仍然测不到的另一半：`run_impl` **内部** panic 展开时 guard 生效 —— 那里没有任何可
/// 注入 panic 的钩子（要真句柄），由共享的 `AliveGuard` 单测（`lib.rs`）代偿。
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

    #[test]
    fn native_worker_run_clears_alive_flag_when_it_returns() {
        let alive = Arc::new(AtomicBool::new(true));
        let (_writer, command_rx) = crossbeam_channel::bounded::<SerialCommand>(1);
        let worker = NativeWorker {
            // 哨兵句柄：本用例不会有任何 I/O 落到它上面；`Drop` 里的
            // `CloseHandle(INVALID_HANDLE_VALUE)` 只会失败、不会关掉别的真句柄。
            port: NativeSerialPort {
                handle: INVALID_HANDLE_VALUE,
            },
            command_rx,
            wake: WakeEvent::new().expect("创建唤醒事件不需要串口"),
            // 预先置位 ⇒ `run_impl` 第一条语句即返回 Ok(())。
            stop: Arc::new(AtomicBool::new(true)),
            alive: Arc::clone(&alive),
            bus: DataBus::new(),
            source: "serial:GUARD_TEST".to_owned(),
            repaint_waker: None,
        };
        assert!(
            alive.load(Ordering::Acquire),
            "装配前提：worker 还没退出，alive 必须是 true"
        );

        // 直接在当前线程调用：guard 的生效点是 `run` 返回时的栈析构，与它跑在哪个线程
        // 无关 —— 于是这条断言里没有任何等待、超时或调度假设。
        worker.run();

        assert!(
            !alive.load(Ordering::Acquire),
            "`NativeWorker::run`（Windows 上唯一的生产 worker）返回后 alive 必须为 false"
        );
    }

    /// Windows 生产路径的这一半：`report_completion` 按值搬错误，等待方
    /// （`crate::wait_for_completion`）拿到的 kind 必须与 worker 侧一致，
    /// `translate_error` 才给得出第 41 轮那句可执行提示。
    ///
    /// 旧实现发的是 `ToString` 文案、等待方再包 `Error::other`，这一格改前只会得到
    /// `IO 错误：拒绝访问。 (os error 5)`。`drain_commands` 的三个臂都只经由
    /// `report_completion` 回填，故这里不需要真句柄（写失败那一臂发的是
    /// `completion_copy` 的副本，另有用例钉住它与原件同 kind 同文案）。
    #[test]
    fn report_completion_keeps_the_error_kind_for_the_waiting_caller() {
        let (completion, result) = crossbeam_channel::bounded(1);
        report_completion(
            Some(completion),
            Err(stdio::Error::new(
                stdio::ErrorKind::PermissionDenied,
                "拒绝访问。 (os error 5)",
            )),
        );
        let error =
            crate::wait_for_completion(result, std::time::Duration::from_secs(5), "串口写入超时")
                .expect_err("worker 侧的失败必须以错误回到等待方");
        assert!(
            matches!(&error, crate::TransportError::Io(io) if io.kind() == stdio::ErrorKind::PermissionDenied),
            "完成通道又把 kind 抹掉了，实际: {error:?}"
        );
        let words = crate::translate_error(&error);
        assert!(
            words.contains("串口被占用或无权限访问") && words.contains("拒绝访问。 (os error 5)"),
            "权限失败又被当成通用 IO 错误了，实际: {words}"
        );
    }

    /// 写失败那一臂交给通道的是副本（原件要跟着 `result?` 交给 `NativeWorker::run`，
    /// 它读 `raw_os_error()` 来抑制"关闭中被取消"的噪声日志）：kind 与 `Display`
    /// 必须逐字一致，否则用户看到的框架句又会跑偏。用真的 `from_raw_os_error(5)`
    /// （本机中文 Windows 的「拒绝访问。 (os error 5)」）来量这件事。
    #[test]
    fn completion_copy_keeps_kind_and_display_of_the_original_error() {
        let original = stdio::Error::from_raw_os_error(5);
        let copy = completion_copy(&original);
        assert_eq!(copy.kind(), original.kind());
        assert_eq!(copy.to_string(), original.to_string());
    }
}
