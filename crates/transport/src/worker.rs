//! 端口 worker 的命令协议与共享实现。
//!
//! `SerialCommand` 是唯一进入 worker 的 FIFO 消息；`wait_for_completion` 是等待侧
//! 的唯一消费端。非 Windows 的真实串口与测试共用 `serial_worker_loop_impl`；
//! `AliveGuard` 定义在 `manager`，两条 cfg 路径都复用它。

use crossbeam_channel::Sender;
#[cfg(any(not(windows), test))]
use serialport as sp;
#[cfg(any(not(windows), test))]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
#[cfg(any(not(windows), test))]
use tool_core::{Event, LogLevel};
#[cfg(any(not(windows), test))]
use tool_databus::DataBus;

#[cfg(any(not(windows), test))]
use crate::AliveGuard;
#[cfg(any(not(windows), test))]
use crate::RepaintWaker;
use crate::error::{TransportError, TransportResult};
#[cfg(any(not(windows), test))]
use crate::events::{extract_port, serial_rx_event, serial_tx_event};

/// A command executed by exactly one port worker.
///
/// Keeping data and modem-control operations in the same FIFO is important:
/// `Write(A); SetDtr(false); Write(B)` must reach the device in that order.
/// The optional completion channel is used by the platform backend when its
/// async operation must mean "the worker has completed the command", rather
/// than merely "the command was accepted into a queue".
///
/// 载荷是 `io::Result<()>` —— **错误本体，不是它的 `Display`**。通道另一头的
/// `wait_for_completion` 把结果原样包成 `TransportError::Io`，而 `translate_error`
/// 按 `kind()` 决定给用户哪句可执行提示（第 41 轮）；这里一旦降级成字符串，
/// kind 就在通道上被抹掉，等待方只能重新造一条 `ErrorKind::Other`。
/// `SerialCommand` 是 `pub(crate)`，这个载荷类型不出 crate。
pub(crate) enum SerialCommand {
    Write {
        bytes: Vec<u8>,
        completion: Option<Sender<std::io::Result<()>>>,
    },
    SetDtr {
        value: bool,
        completion: Option<Sender<std::io::Result<()>>>,
    },
    SetRts {
        value: bool,
        completion: Option<Sender<std::io::Result<()>>>,
    },
}

/// 等待 worker 回投的完成通知（"命令已被执行"，而非"命令已入队"）。
/// 超时与断连各映射到固定错误变体；`timed_out_message` 只是区分写入/控制信号
/// 两类超时的中文文案，不改变错误类型。
///
/// 通道里那条 `io::Error` **原样进 `TransportError::Io`**：不再 `Error::other(文本)`
/// 重新包装（第 42 轮）。旧写法把 worker 侧的 kind 一律抹成 `ErrorKind::Other`，
/// `translate_error` 按 kind 分派的那几臂（这条通道实际喂到的是 `PermissionDenied`
/// 与 `TimedOut`）对走过这条通道的失败因此全部不可达 —— 也就是第 41 轮记录的那处
/// 收窄的根因。`pub(crate)` 只为让 Windows worker 模块的用例能驱动同一个消费端。
pub(crate) fn wait_for_completion(
    result: crossbeam_channel::Receiver<std::io::Result<()>>,
    timeout: Duration,
    timed_out_message: &str,
) -> TransportResult<()> {
    result
        .recv_timeout(timeout)
        .map_err(|error| match error {
            crossbeam_channel::RecvTimeoutError::Timeout => TransportError::Io(
                std::io::Error::new(std::io::ErrorKind::TimedOut, timed_out_message),
            ),
            crossbeam_channel::RecvTimeoutError::Disconnected => TransportError::WorkerClosed,
        })?
        .map_err(TransportError::Io)
}

// ── 串口 I/O trait ──

/// 串口读写抽象，使 `serial_worker_loop_impl` 可测试。
/// 生产实现：`Box<dyn sp::SerialPort>`（通过 blanket impl 自动满足）。
/// 测试实现：`MockSerialPort`。
#[cfg(any(not(windows), test))]
pub(crate) trait SerialIo {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize>;
    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()>;
    fn write_data_terminal_ready(&mut self, value: bool) -> std::io::Result<()>;
    fn write_request_to_send(&mut self, value: bool) -> std::io::Result<()>;
}

#[cfg(any(not(windows), test))]
impl SerialIo for Box<dyn sp::SerialPort> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        (**self).read(buf)
    }
    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        (**self).write_all(buf)
    }
    fn write_data_terminal_ready(&mut self, value: bool) -> std::io::Result<()> {
        (**self)
            .write_data_terminal_ready(value)
            .map_err(|e| e.into())
    }
    fn write_request_to_send(&mut self, value: bool) -> std::io::Result<()> {
        (**self).write_request_to_send(value).map_err(|e| e.into())
    }
}

// ── 串口工作线程 ──

// 入参即串口线程的全部运行环境（端口、命令通道、停止/存活标志、总线、waker），
// 且与 `network.rs` 的 worker loop 签名刻意保持一致；包一层上下文结构体只会把
// 同一批值换个类型再搬一次。7 个参数正好在 clippy 的阈值上，因此这里**不需要**豁免；
// 将来若再加参数，请改签名而不是把 `too_many_arguments` 豁免加回模块级。
#[cfg(any(not(windows), test))]
pub(crate) fn serial_worker_loop_impl(
    mut port: impl SerialIo,
    command_rx: crossbeam_channel::Receiver<SerialCommand>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    bus: DataBus,
    source: String,
    waker: Option<Arc<dyn RepaintWaker>>,
) {
    // 线程退出（含 panic 展开）时清 alive；函数内不再有任何显式 store。
    let _alive_guard = AliveGuard(Arc::clone(&alive));
    let mut buffer = [0_u8; 4096];
    // 日志用干净端口名（去掉 "serial:" 前缀）。
    let port_name = extract_port(&source);
    let wake = || {
        if let Some(w) = &waker {
            w.wake();
        }
    };

    while !stop.load(Ordering::Acquire) {
        while let Ok(command) = command_rx.try_recv() {
            let keep_running =
                execute_serial_command(&mut port, command, &bus, &source, &port_name, &wake);
            if !keep_running {
                return;
            }
        }

        match port.read(&mut buffer) {
            Ok(0) => {}
            Ok(size) => {
                let mut data = buffer[..size].to_vec();
                // 内层 read loop 加预算：防止连续高速 RX 饿死写入/关闭
                let started = std::time::Instant::now();
                const MAX_EXTRA_READS: usize = 8;
                const MAX_EXTRA_READ_DURATION_MS: u64 = 5;
                let mut extra_reads = 0usize;
                loop {
                    if stop.load(Ordering::Relaxed)
                        || extra_reads >= MAX_EXTRA_READS
                        || started.elapsed() > Duration::from_millis(MAX_EXTRA_READ_DURATION_MS)
                    {
                        break;
                    }
                    match port.read(&mut buffer) {
                        Ok(more) if more > 0 => {
                            data.extend_from_slice(&buffer[..more]);
                            extra_reads += 1;
                        }
                        _ => break,
                    }
                }
                bus.publish(serial_rx_event(source.clone(), data));
                wake();
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => {
                bus.publish(Event::system_log(
                    LogLevel::Error,
                    "transport.serial",
                    format!("{port_name} 读取失败：{error}"),
                ));
                return;
            }
        }
    }
}

/// 把 worker 侧的执行结果回填给等待方：**错误按值搬进通道**，kind 与原始码都跟着走。
/// `io::Error` 不是 `Clone`，所以调用点此后不能再用它。
#[cfg(any(not(windows), test))]
fn complete_command(completion: Option<Sender<std::io::Result<()>>>, result: std::io::Result<()>) {
    if let Some(completion) = completion {
        let _ = completion.send(result);
    }
}

/// 收尾一条 DTR/RTS 命令：失败只记日志，不让 worker 退出（与写入不同）。
/// 顺序是"先记日志、后交给通道"—— `io::Error` 不是 `Clone`，反过来就没有原件可发了。
#[cfg(any(not(windows), test))]
fn finish_signal_command(
    bus: &DataBus,
    port_name: &str,
    label: &str,
    result: std::io::Result<()>,
    completion: Option<Sender<std::io::Result<()>>>,
) {
    if let Err(error) = &result {
        bus.publish(Event::system_log(
            LogLevel::Error,
            "transport.serial",
            format!("{port_name} 设置 {label} 失败：{error}"),
        ));
    }
    complete_command(completion, result);
}

/// 执行一条命令，返回 **worker 是否继续运行**：只有写失败会终止 worker。
/// 这里不用 `io::Result<()>`：那条错误的两个消费者（系统日志、完成通道）都在本函数
/// 内用掉它了（`io::Error` 不是 `Clone`），循环要的只是"该不该退出"这一个事实。
#[cfg(any(not(windows), test))]
fn execute_serial_command(
    port: &mut impl SerialIo,
    command: SerialCommand,
    bus: &DataBus,
    source: &str,
    port_name: &str,
    wake: &impl Fn(),
) -> bool {
    match command {
        SerialCommand::Write { bytes, completion } => match port.write_all(&bytes) {
            Ok(()) => {
                complete_command(completion, Ok(()));
                bus.publish(serial_tx_event(source.to_owned(), bytes));
                wake();
                true
            }
            Err(error) => {
                // 与完成通道同理：日志先借用错误出，错误本体最后交给等待方。
                bus.publish(Event::system_log(
                    LogLevel::Error,
                    "transport.serial",
                    format!("{port_name} 写入失败：{error}"),
                ));
                complete_command(completion, Err(error));
                false
            }
        },
        // 与写入不同：信号线设置失败只记日志，不让 worker 退出。
        SerialCommand::SetDtr { value, completion } => {
            finish_signal_command(
                bus,
                port_name,
                "DTR",
                port.write_data_terminal_ready(value),
                completion,
            );
            true
        }
        SerialCommand::SetRts { value, completion } => {
            finish_signal_command(
                bus,
                port_name,
                "RTS",
                port.write_request_to_send(value),
                completion,
            );
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{assert_permission_advice, translate_error};
    use crossbeam_channel::bounded;
    use std::sync::Mutex as StdMutex;
    use tool_databus::TopicFilter;

    // ── MockSerialPort + worker loop 测试 ──

    struct MockSerialPort {
        read_data: StdMutex<Vec<Vec<u8>>>,
        written: StdMutex<Vec<u8>>,
        dtr: StdMutex<bool>,
        rts: StdMutex<bool>,
        operations: Arc<StdMutex<Vec<String>>>,
    }

    impl MockSerialPort {
        fn new() -> Self {
            Self {
                read_data: StdMutex::new(Vec::new()),
                written: StdMutex::new(Vec::new()),
                dtr: StdMutex::new(false),
                rts: StdMutex::new(false),
                operations: Arc::new(StdMutex::new(Vec::new())),
            }
        }

        fn push_read(&self, data: Vec<u8>) {
            self.read_data.lock().unwrap().push(data);
        }
    }

    impl SerialIo for MockSerialPort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let mut data = self.read_data.lock().unwrap();
            if data.is_empty() {
                Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"))
            } else {
                let bytes = data.remove(0);
                let len = bytes.len().min(buf.len());
                buf[..len].copy_from_slice(&bytes[..len]);
                Ok(len)
            }
        }

        fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
            self.written.lock().unwrap().extend_from_slice(buf);
            self.operations
                .lock()
                .unwrap()
                .push(format!("write:{}", String::from_utf8_lossy(buf)));
            Ok(())
        }

        fn write_data_terminal_ready(&mut self, value: bool) -> std::io::Result<()> {
            *self.dtr.lock().unwrap() = value;
            self.operations.lock().unwrap().push(format!("dtr:{value}"));
            Ok(())
        }

        fn write_request_to_send(&mut self, value: bool) -> std::io::Result<()> {
            *self.rts.lock().unwrap() = value;
            self.operations.lock().unwrap().push(format!("rts:{value}"));
            Ok(())
        }
    }

    /// `MockSerialPort` 的 panic 版本：`read` 一被调用就把 worker 掀掉。
    struct PanickingPort;

    impl SerialIo for PanickingPort {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            panic!("模拟串口读路径 panic（预期：跳过所有显式 alive.store）");
        }
        fn write_all(&mut self, _buf: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn write_data_terminal_ready(&mut self, _value: bool) -> std::io::Result<()> {
            Ok(())
        }
        fn write_request_to_send(&mut self, _value: bool) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 现场复现 C4：worker panic 时 `serial_worker_loop_impl` 内所有显式
    /// `alive.store(false)` 都被展开跳过，端口既不被回收也不能重开。
    ///
    /// 注意适用范围：`serial_worker_loop_impl` 是 `#[cfg(any(not(windows), test))]`
    /// 的共享实现，Windows 生产路径走 `NativeWorker::run`；本测试证明的是"共享实现 +
    /// guard"协同生效。Windows 侧另有两条证据：`alive_guard_*`（guard 类型本身）与
    /// `windows_native.rs` 里直接调用 `NativeWorker::run` 的那条（站点本身）。
    #[test]
    fn panicked_worker_clears_alive_flag() {
        let alive = Arc::new(AtomicBool::new(true));
        let thread_alive = Arc::clone(&alive);
        let (writer, command_rx) = bounded::<SerialCommand>(4);
        let stop = Arc::new(AtomicBool::new(false));
        let join = std::thread::spawn(move || {
            serial_worker_loop_impl(
                PanickingPort,
                command_rx,
                stop,
                thread_alive,
                DataBus::new(),
                "serial:PANIC_TEST".to_owned(),
                None,
            )
        });
        assert!(
            join.join().is_err(),
            "mock 端口必须让 worker panic，否则本测试什么都没测到"
        );
        assert!(
            !alive.load(Ordering::Acquire),
            "worker panic 后 alive 必须为 false，否则端口成为不可恢复的僵尸"
        );
        drop(writer);
    }

    #[test]
    fn worker_loop_publishes_rx_and_tx() {
        let bus = DataBus::new();
        let rx_sub = bus.subscribe_lossless(TopicFilter::exact(tool_core::topics::SERIAL_RX));
        let tx_sub = bus.subscribe_lossless(TopicFilter::exact(tool_core::topics::SERIAL_TX));

        let mock = MockSerialPort::new();
        mock.push_read(b"hello".to_vec());

        let (command_tx, command_rx) = bounded::<SerialCommand>(16);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));

        // 在另一个线程中运行 worker loop
        let thread_stop = stop.clone();
        let thread_alive = alive.clone();
        let thread_bus = bus.clone();
        let handle = std::thread::spawn(move || {
            serial_worker_loop_impl(
                mock,
                command_rx,
                thread_stop,
                thread_alive,
                thread_bus,
                "serial:COM1".to_owned(),
                None,
            );
        });

        // 等待 RX 事件
        let rx_event = rx_sub.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(rx_event.topic, tool_core::topics::SERIAL_RX);
        assert_eq!(rx_event.payload.text_lossy(), "hello");

        // 发送数据
        command_tx
            .send(SerialCommand::Write {
                bytes: b"world".to_vec(),
                completion: None,
            })
            .unwrap();
        let tx_event = tx_sub.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(tx_event.topic, tool_core::topics::SERIAL_TX);
        assert_eq!(tx_event.payload.text_lossy(), "world");

        // 停止 worker
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }

    #[test]
    fn worker_loop_sets_dtr_rts() {
        let bus = DataBus::new();
        let mock = MockSerialPort::new();

        let (command_tx, command_rx) = bounded::<SerialCommand>(16);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));

        // 发送 DTR 命令
        command_tx
            .send(SerialCommand::SetDtr {
                value: true,
                completion: None,
            })
            .unwrap();
        command_tx
            .send(SerialCommand::SetRts {
                value: true,
                completion: None,
            })
            .unwrap();

        let thread_stop = stop.clone();
        let thread_alive = alive.clone();
        let thread_bus = bus.clone();
        let handle = std::thread::spawn(move || {
            serial_worker_loop_impl(
                mock,
                command_rx,
                thread_stop,
                thread_alive,
                thread_bus,
                "serial:COM1".to_owned(),
                None,
            );
        });

        std::thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();

        // DTR/RTS 应在 worker loop 中被处理
        // 注意：mock 在 worker loop 中被 move 了，无法直接检查
        // 此测试主要验证 DTR/RTS 命令不会导致 panic
    }

    #[test]
    fn worker_loop_preserves_write_and_signal_fifo() {
        let bus = DataBus::new();
        let mock = MockSerialPort::new();
        let operations = Arc::clone(&mock.operations);
        let (command_tx, command_rx) = bounded::<SerialCommand>(8);
        let (a_tx, a_rx) = bounded(1);
        let (dtr_tx, dtr_rx) = bounded(1);
        let (b_tx, b_rx) = bounded(1);
        command_tx
            .send(SerialCommand::Write {
                bytes: b"A".to_vec(),
                completion: Some(a_tx),
            })
            .unwrap();
        command_tx
            .send(SerialCommand::SetDtr {
                value: false,
                completion: Some(dtr_tx),
            })
            .unwrap();
        command_tx
            .send(SerialCommand::Write {
                bytes: b"B".to_vec(),
                completion: Some(b_tx),
            })
            .unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let thread_stop = Arc::clone(&stop);
        let thread_alive = Arc::clone(&alive);
        let handle = std::thread::spawn(move || {
            serial_worker_loop_impl(
                mock,
                command_rx,
                thread_stop,
                thread_alive,
                bus,
                "serial:COM1".to_owned(),
                None,
            );
        });

        expect_completed(
            a_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            "write:A",
        );
        expect_completed(
            dtr_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            "dtr:false",
        );
        expect_completed(
            b_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            "write:B",
        );
        stop.store(true, Ordering::Release);
        handle.join().unwrap();

        assert_eq!(
            *operations.lock().unwrap(),
            vec!["write:A", "dtr:false", "write:B"]
        );
    }

    /// 完成通知的"成功"侧断言。载荷换成 `io::Result<()>` 之后 `assert_eq!` 用不上了
    /// （`io::Error` 没有 `PartialEq`），失败时把 kind 与文案都打出来，一眼看出是哪条命令。
    fn expect_completed(received: std::io::Result<()>, what: &str) {
        if let Err(error) = received {
            panic!(
                "{what} 的完成通知应为 Ok，实际 kind={:?} 文案={error}",
                error.kind()
            );
        }
    }

    // ── 第 42 轮：worker 侧的 `io::Error` 走完成通道回来时，kind 必须还在 ──
    //
    // portable 路径上 `complete_command` 只有一个调用者 `execute_serial_command`
    // （Windows 的对应物是 `windows_native::drain_commands`，它另有用例），等待方是
    // `wait_for_completion` —— 两个都是本 crate 的私有项，所以这几条用例把
    // 「假端口造错 → 完成通道 → 等待方 → `translate_error`」整段跑完，
    // 不需要线程，用例里也没有任何等待或调度假设。
    // 改前的共同症状：通道发的是 `ToString` 文案，等待方再包成 `ErrorKind::Other`，
    // 于是第 41 轮那几臂按 kind 的分派对走过通道的失败全部不可达。

    /// 每条 I/O 都返回同一条错误的假端口。`io::Error` 不是 `Clone`，故存 kind + 文案，
    /// 每次调用现造一条同形状的 —— 等价于生产里 OS 每次都吐同一条错误。
    struct AlwaysFailingPort {
        kind: std::io::ErrorKind,
        detail: &'static str,
    }

    impl AlwaysFailingPort {
        fn error(&self) -> std::io::Error {
            std::io::Error::new(self.kind, self.detail)
        }
    }

    impl SerialIo for AlwaysFailingPort {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(self.error())
        }
        fn write_all(&mut self, _buf: &[u8]) -> std::io::Result<()> {
            Err(self.error())
        }
        fn write_data_terminal_ready(&mut self, _value: bool) -> std::io::Result<()> {
            Err(self.error())
        }
        fn write_request_to_send(&mut self, _value: bool) -> std::io::Result<()> {
            Err(self.error())
        }
    }

    /// 让 worker 执行一条必然失败的**写入**命令，站在等待方的位置取回错误 ——
    /// 与 `send_to_blocking` 走同一对生产者/消费者。
    fn write_failure_from_worker(kind: std::io::ErrorKind, detail: &'static str) -> TransportError {
        let (completion, result) = bounded(1);
        let mut port = AlwaysFailingPort { kind, detail };
        let keep_running = execute_serial_command(
            &mut port,
            SerialCommand::Write {
                bytes: b"abc".to_vec(),
                completion: Some(completion),
            },
            &DataBus::new(),
            "serial:FAIL42",
            "FAIL42",
            &|| {},
        );
        assert!(
            !keep_running,
            "装配前提：写失败的命令必须让 worker 退出，否则本用例没在测那条路径"
        );
        wait_for_completion(result, Duration::from_secs(5), "串口写入超时")
            .expect_err("worker 侧的写失败必须以错误回到等待方")
    }

    /// 同上，但命令是 **DTR** —— portable 路径上信号线那一格的生产者
    /// `finish_signal_command`（本轮改成"先记日志、后交给通道"）。信号线失败不终止 worker。
    fn signal_failure_from_worker(
        kind: std::io::ErrorKind,
        detail: &'static str,
    ) -> TransportError {
        let (completion, result) = bounded(1);
        let mut port = AlwaysFailingPort { kind, detail };
        let keep_running = execute_serial_command(
            &mut port,
            SerialCommand::SetDtr {
                value: true,
                completion: Some(completion),
            },
            &DataBus::new(),
            "serial:FAIL42",
            "FAIL42",
            &|| {},
        );
        assert!(
            keep_running,
            "装配前提：信号线失败只记日志，worker 必须继续运行"
        );
        wait_for_completion(result, Duration::from_secs(5), "串口控制信号超时")
            .expect_err("worker 侧的信号线失败必须以错误回到等待方")
    }

    /// 中文 Windows 上权限失败的 Display 原话，从端口写路径出来后仍要拿到
    /// 第 41 轮那句可执行提示，而不是通用的 `IO 错误：`。
    #[test]
    fn worker_side_permission_failure_reaches_the_advice_through_the_channel() {
        let error = write_failure_from_worker(
            std::io::ErrorKind::PermissionDenied,
            "拒绝访问。 (os error 5)",
        );
        assert!(
            matches!(&error, TransportError::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied),
            "完成通道又把 kind 抹掉了，实际: {error:?}"
        );
        assert_permission_advice(&translate_error(&error), "拒绝访问。 (os error 5)");
    }

    /// 第二种 kind 也要成立（不能只把一格调通）：`TimedOut` 必须拿到 `操作超时：`
    /// 框架。真实来源就在本 crate —— `windows_native::wait_overlapped_timeout` 的写超时
    /// 给的正是 `io::Error::new(TimedOut, "serial write timed out")`，旧通道到等待方
    /// 只剩 `IO 错误：serial write timed out`。
    #[test]
    fn worker_side_write_timeout_keeps_the_timeout_frame_through_the_channel() {
        let error =
            write_failure_from_worker(std::io::ErrorKind::TimedOut, "serial write timed out");
        assert_eq!(translate_error(&error), "操作超时：serial write timed out");
    }

    /// 第二个生产者也要成立（不是只把写臂调通）：DTR 走的是 `finish_signal_command` ——
    /// 本轮按"先记日志、后交给通道"重排过的那一处 portable 生产者。kind 选
    /// `PermissionDenied` 有真实出处：Windows 的 `EscapeCommFunction`、POSIX 的
    /// `TIOCMBIS` 都会给 EACCES。改前这一格同样只剩 `IO 错误：`。
    #[test]
    fn worker_side_signal_failure_keeps_its_kind_through_the_channel() {
        let error = signal_failure_from_worker(
            std::io::ErrorKind::PermissionDenied,
            "拒绝访问。 (os error 5)",
        );
        assert!(
            matches!(&error, TransportError::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied),
            "完成通道又把 kind 抹掉了，实际: {error:?}"
        );
        assert_permission_advice(&translate_error(&error), "拒绝访问。 (os error 5)");
    }

    /// 本轮只换载荷，没碰"发送方先消失"那一侧：worker 在回填前退出 ⇒ 发送句柄被
    /// drop ⇒ 等待方拿 `WorkerClosed`（既不是超时，也不是 `Io`）。**改前就是绿的**，
    /// 记在这里是钉住它改后仍绿。
    #[test]
    fn a_dropped_completion_sender_still_reports_worker_closed() {
        let (completion, result) = bounded(1);
        drop(completion);
        let error = wait_for_completion(result, Duration::from_secs(5), "串口写入超时")
            .expect_err("通道已断开，等待方不得当作成功");
        assert!(
            matches!(error, TransportError::WorkerClosed),
            "断连的定性变了，实际: {error:?}"
        );
    }
}
