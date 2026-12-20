//! `TransportManager` 外观：端口表、打开路径、发送/状态查询与 worker 句柄。
//!
//! 关闭路径在 `close`；worker 协议与共享循环在 `worker`。所有公共方法签名保持
//! 拆分前不变。端口表里的句柄只有在 `port_is_dead` 两个信号都为假时才算活着。

use crossbeam_channel::{Sender, bounded};
use parking_lot::Mutex;
use serialport as sp;
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tool_core::{Direction, Event, LogLevel, Payload};
use tool_databus::DataBus;

use crate::RepaintWaker;
use crate::close::ClosingHandle;
use crate::config::SerialConfig;
use crate::descriptor::{
    SerialPortDescriptor, TransportStatus, from_serialport_type, natural_sort_key,
};
use crate::error::{TransportError, TransportResult};
use crate::network::{self, NetworkSerialConfig};
use crate::ssh::{self, SshSerialConfig};
use crate::virtual_port::{VirtualSerialPort, execute_virtual_command};
use crate::wait_for_completion;
#[cfg(windows)]
use crate::windows_native;
use crate::worker::SerialCommand;
#[cfg(not(windows))]
use crate::worker::serial_worker_loop_impl;

/// 串口生命周期管理器。
///
/// # Safety / 所有权
///
/// `TransportManager` **不实现** `Drop`（有意为之）。因为 `Clone` 被
/// `LuaPluginRuntime`、`PluginManager` 多处持有，任意一个 clone 被 drop
/// 会误关所有串口。关闭串口的**唯一安全调用点**是 `WorkbenchApp::drop()`
/// 中调用的 `close_serial()`。
///
/// 如果外部代码意外 drop 了一个 `TransportManager` clone，串口 worker 线程
/// 将继续运行（`Arc` 中的 `PortHandle` 仍存活），线程不会泄漏。
#[derive(Clone)]
pub struct TransportManager {
    pub(crate) bus: DataBus,
    pub(crate) ports: Arc<Mutex<HashMap<String, PortHandle>>>,
    pub(crate) closing: Arc<Mutex<Vec<ClosingHandle>>>,
    /// 上次 reap_closing 的时间戳，用于节流。
    pub(crate) last_reap_time: Arc<AtomicU64>,
    /// UI 重绘唤醒器，app 层注入。worker publish 串口事件后调用以立即重绘。
    /// `Arc<Mutex<Option<...>>>` 让所有 TransportManager clone 共享同一 waker（仅 app 启动时设一次）。
    pub(crate) repaint_waker: Arc<Mutex<Option<Arc<dyn RepaintWaker>>>>,
}

pub(crate) struct PortHandle {
    pub(crate) config: SerialConfig,
    /// 网络模拟串口连接中标记：worker 真正连上之前为 true，连接失败时保持 true，
    /// 供 `reap_dead_ports` 区分首次连接失败与连接后掉线。真实串口连接是同步的，恒为 false。
    pub(crate) connecting: Arc<AtomicBool>,
    pub(crate) writer: Sender<SerialCommand>,
    #[cfg(windows)]
    pub(crate) wake: Option<Arc<windows_native::WakeEvent>>,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) alive: Arc<AtomicBool>,
    pub(crate) join: Option<JoinHandle<()>>,
}

impl PortHandle {
    /// 请求 worker 退出并取走它的 `JoinHandle`。
    ///
    /// 三步顺序固定：先以 Release 置 `stop`，再唤醒 Windows 上阻塞等待的 worker，
    /// 最后 `take` 走 join。`close_port` / `close_port_blocking` / `reap_dead_ports`
    /// 三条关闭路径共用这一份实现，顺序也因此只有一处需要审。
    pub(crate) fn request_stop(&mut self) -> Option<JoinHandle<()>> {
        self.stop.store(true, Ordering::Release);
        #[cfg(windows)]
        if let Some(wake) = &self.wake {
            wake.set();
        }
        self.join.take()
    }
}

/// worker 线程退出（正常返回 **或 panic 展开**）时把 `alive` 置 false。
///
/// 显式 `alive.store(false)` 只写在 `return` 路径上，panic 展开会全部跳过，
/// 于是 `reap_dead_ports` 匹配不到、同名重开复用死句柄 —— 端口成为不可恢复
/// 的僵尸。改由 `Drop` 承担后展开路径同样生效。
///
/// Release 与各调用方（`open_serial` / `enqueue_command` / `reap_dead_ports`）的
/// Acquire load 配对，确保弱内存模型（ARM/AArch64）上"worker 已死"可见。
///
/// 本类型服务于两条 cfg 路径（非 Windows 的 `serial_worker_loop_impl`、Windows
/// 的 `NativeWorker::run`），因此**不得**置于任何 `cfg` 之下。
pub(crate) struct AliveGuard(pub(crate) Arc<AtomicBool>);

impl Drop for AliveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// 端口句柄是否已死亡。两个互相独立的信号，任一成立即判定死亡：
///
/// - `alive`：worker 主动置位，或由 [`AliveGuard`] 在退出/展开时置位；
/// - `join.is_finished()`：线程已结束 —— 含 panic 展开，完全不依赖 worker
///   自己有没有记得写标志位。
///
/// 只信前者时，任何一个遗漏的置位点都会留下用户连"关掉重开"都做不到的僵尸端口。
pub(crate) fn port_is_dead(handle: &PortHandle) -> bool {
    !handle.alive.load(Ordering::Acquire)
        || handle.join.as_ref().is_some_and(|join| join.is_finished())
}

/// 单个句柄的状态快照：已死亡的句柄一律报 closed（不把僵尸端口显示为已打开），
/// 网络模拟串口在 `connecting` 期间同样 `open = false` —— 只有真实连上服务器
/// 之后才算打开，UI 据此区分"连接中"与"已断开"。
fn status_for(handle: &PortHandle) -> TransportStatus {
    if port_is_dead(handle) {
        return TransportStatus::closed();
    }
    let connecting = handle.connecting.load(Ordering::Relaxed);
    TransportStatus {
        open: !connecting,
        port_name: Some(handle.config.port_name.clone()),
        baud_rate: Some(handle.config.baud_rate),
        connecting,
    }
}

/// `send_control_blocking` 只接受 DTR/RTS 两种控制命令。
///
/// 刻意不直接收 `SerialCommand`：后者将来新增变体时，需要配 `completion` 的
/// 位置由**构造侧**（`send_control_blocking` 里的 match）穷尽覆盖，
/// 而不是靠一个运行期 `unreachable!()` 兜着。
enum BlockingControl {
    SetDtr { value: bool },
    SetRts { value: bool },
}

/// 大小写不敏感匹配系统端口列表，返回系统给出的规范名；未匹配时保留输入。
fn resolve_available_port_name(port_name: &str) -> String {
    sp::available_ports()
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.port_name.eq_ignore_ascii_case(port_name))
        .map_or_else(|| port_name.to_owned(), |p| p.port_name)
}

/// `spawn_serial_worker` 的产物：命令通道与 worker 生命周期信号。
struct SpawnedWorker {
    writer: Sender<SerialCommand>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    join: JoinHandle<()>,
    #[cfg(windows)]
    wake: Option<Arc<windows_native::WakeEvent>>,
}

/// 把 worker 产物装成端口表里的句柄；真实串口句柄恒为“已连接”。
fn worker_port_handle(config: &SerialConfig, worker: SpawnedWorker) -> PortHandle {
    PortHandle {
        config: config.clone(),
        connecting: Arc::new(AtomicBool::new(false)),
        writer: worker.writer,
        #[cfg(windows)]
        wake: worker.wake,
        stop: worker.stop,
        alive: worker.alive,
        join: Some(worker.join),
    }
}

impl TransportManager {
    pub fn new(bus: DataBus) -> Self {
        Self {
            bus,
            ports: Arc::new(Mutex::new(HashMap::new())),
            closing: Arc::new(Mutex::new(Vec::new())),
            last_reap_time: Arc::new(AtomicU64::new(0)),
            repaint_waker: Arc::new(Mutex::new(None)),
        }
    }

    /// 注入 UI 重绘唤醒器。app 层在启动时调用一次，传入捕获 `Weak<egui::Context>` 的闭包。
    pub fn set_repaint_waker(&self, waker: Arc<dyn RepaintWaker>) {
        *self.repaint_waker.lock() = Some(waker);
    }

    /// 大小写不敏感解析已打开端口名。先在 HashMap 精确查找，再大小写宽松匹配。
    pub(crate) fn resolve_open_port_name_locked(
        ports: &HashMap<String, PortHandle>,
        requested: &str,
    ) -> Option<String> {
        if ports.contains_key(requested) {
            return Some(requested.to_owned());
        }
        ports
            .keys()
            .find(|name| name.eq_ignore_ascii_case(requested))
            .cloned()
    }

    /// 公开版本：返回已打开端口的规范名称，供 Lua API 等调用。
    pub fn canonical_open_port_name(&self, requested: &str) -> Option<String> {
        let guard = self.ports.lock();
        Self::resolve_open_port_name_locked(&guard, requested)
    }

    pub fn list_serial_ports(&self) -> TransportResult<Vec<SerialPortDescriptor>> {
        self.reap_closing();
        self.reap_dead_ports();
        let mut ports: Vec<SerialPortDescriptor> = sp::available_ports()?
            .into_iter()
            .map(|info| SerialPortDescriptor {
                port_name: info.port_name,
                port_type: from_serialport_type(info.port_type),
            })
            .collect();
        ports.sort_by_key(|port| natural_sort_key(&port.port_name));
        Ok(ports)
    }

    // ── 打开端口 ──
    pub fn open_serial(&self, mut config: SerialConfig) -> TransportResult<()> {
        // 大小写不敏感端口名解析（用户可能输入 "com3" 而实际是 "COM3"）
        config.port_name = resolve_available_port_name(&config.port_name);
        // 先收割已完成关闭的旧 worker
        self.reap_closing();

        // 同配置重复打开：直接成功。必须是**活着**的同配置句柄才算成功——
        // 只看 alive 时，worker 忘记置位（或 guard 之前的一切版本）会把死句柄
        // 复用成 Ok，用户连"关掉重开"都做不到。
        if self.has_live_handle_with_config(&config) {
            return Ok(());
        }

        // 同名端口正在关闭中，返回错误
        self.ensure_port_not_closing(&config.port_name)?;

        // 配置变化时：同步等待旧 worker 退出再打开
        self.close_port_blocking(&config.port_name, Duration::from_millis(100))?;

        let source = format!("serial:{}", config.port_name);
        let worker = self.spawn_serial_worker(&config, &source)?;
        self.insert_port(&config.port_name, worker_port_handle(&config, worker));
        self.publish_serial_opened(&config, source);
        Ok(())
    }

    fn has_live_handle_with_config(&self, config: &SerialConfig) -> bool {
        let guard = self.ports.lock();
        guard
            .get(&config.port_name)
            .is_some_and(|existing| !port_is_dead(existing) && existing.config == *config)
    }

    fn ensure_port_not_closing(&self, port_name: &str) -> TransportResult<()> {
        let closing = self.closing.lock();
        if closing.iter().any(|h| h.port_name == port_name) {
            return Err(TransportError::Io(std::io::Error::new(
                std::io::ErrorKind::WouldBlock,
                format!("{port_name} 正在关闭中，请稍后重试"),
            )));
        }
        Ok(())
    }

    fn insert_port(&self, port_name: &str, handle: PortHandle) {
        self.ports.lock().insert(port_name.to_owned(), handle);
    }

    fn publish_serial_opened(&self, config: &SerialConfig, source: String) {
        self.bus.publish(Event::system_log(
            LogLevel::Info,
            "transport.serial",
            format!("已打开 {} @ {}", config.port_name, config.baud_rate),
        ));

        // 发布结构化生命周期事件，供插件监听
        self.bus.publish(Event::new(
            tool_core::topics::SERIAL_OPENED,
            source,
            Direction::Internal,
            Payload::Json(serde_json::json!({
                "port": config.port_name,
                "baud_rate": config.baud_rate,
            })),
        ));
    }

    /// 按平台启动端口 worker；失败时先发系统日志，再返回原错误。
    fn spawn_serial_worker(
        &self,
        config: &SerialConfig,
        source: &str,
    ) -> TransportResult<SpawnedWorker> {
        let (writer, command_rx) = bounded::<SerialCommand>(1024);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let thread_stop = Arc::clone(&stop);
        let thread_alive = Arc::clone(&alive);
        let thread_bus = self.bus.clone();
        let thread_source = source.to_owned();
        // 取 UI 重绘唤醒器（app 层注入），传给 worker 在 publish 后调用。
        let thread_waker = self.repaint_waker.lock().clone();

        #[cfg(windows)]
        let (join, wake) = match windows_native::spawn_native_serial_worker(
            config,
            command_rx,
            thread_stop,
            thread_alive,
            thread_bus,
            thread_source,
            thread_waker,
        ) {
            Ok((join, wake)) => (join, Some(wake)),
            Err(error) => {
                self.publish_open_failure(config, &error);
                return Err(error);
            }
        };

        #[cfg(not(windows))]
        let join = {
            let builder = sp::new(&config.port_name, config.baud_rate)
                .data_bits(config.data_bits.into())
                .stop_bits(config.stop_bits.into())
                .parity(config.parity.into())
                .timeout(Duration::from_millis(1));

            let port = builder.open().map_err(|error| {
                self.publish_open_failure(config, &error);
                TransportError::from(error)
            })?;

            thread::spawn(move || {
                serial_worker_loop_impl(
                    port,
                    command_rx,
                    thread_stop,
                    thread_alive,
                    thread_bus,
                    thread_source,
                    thread_waker,
                );
            })
        };

        Ok(SpawnedWorker {
            writer,
            stop,
            alive,
            join,
            #[cfg(windows)]
            wake,
        })
    }

    fn publish_open_failure(&self, config: &SerialConfig, error: &impl std::fmt::Display) {
        self.bus.publish(Event::system_log(
            LogLevel::Error,
            "transport.serial",
            format!(
                "打开 {} @ {} 失败：{error}",
                config.port_name, config.baud_rate
            ),
        ));
    }

    /// 打开不访问硬件的内存串口，供插件场景测试和 CI 使用。
    pub fn open_virtual_serial(
        &self,
        port_name: impl Into<String>,
    ) -> TransportResult<VirtualSerialPort> {
        let port_name = port_name.into();
        if port_name.trim().is_empty() {
            return Err(TransportError::PortNotOpen(port_name));
        }
        self.close_port_blocking(&port_name, Duration::from_millis(100))?;

        let config = SerialConfig {
            port_name: port_name.clone(),
            ..SerialConfig::default()
        };
        let (writer, command_rx) = bounded::<SerialCommand>(1024);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let thread_stop = Arc::clone(&stop);
        let thread_alive = Arc::clone(&alive);
        let thread_bus = self.bus.clone();
        let source = format!("serial:{port_name}");
        let thread_source = source.clone();
        let join = thread::spawn(move || {
            // `execute_virtual_command` 若 panic，展开会跳过函数尾的显式 store，
            // 虚拟端口同样会变成不可重开的僵尸；统一交给 AliveGuard 收尾。
            let _alive_guard = AliveGuard(thread_alive);
            while !thread_stop.load(Ordering::Acquire) {
                match command_rx.recv_timeout(Duration::from_millis(5)) {
                    Ok(command) => {
                        execute_virtual_command(&thread_bus, &thread_source, command);
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        self.ports.lock().insert(
            port_name.clone(),
            PortHandle {
                config: config.clone(),
                connecting: Arc::new(AtomicBool::new(false)),
                writer,
                #[cfg(windows)]
                wake: None,
                stop,
                alive,
                join: Some(join),
            },
        );
        self.bus.publish(Event::new(
            tool_core::topics::SERIAL_OPENED,
            source,
            Direction::Internal,
            Payload::Json(serde_json::json!({
                "port": port_name,
                "baud_rate": config.baud_rate,
                "virtual": true,
            })),
        ));
        Ok(VirtualSerialPort::new(self.bus.clone(), port_name))
    }

    // ── 网络模拟串口（WebSocket + JSON-RPC gcode 桥）──

    /// 打开一个网络模拟串口：通过 WebSocket 连接 Nexus Prime（Klipper/Moonraker 系）
    /// 服务器，发送内容作为 `printer.gcode.script` 执行，`notify_gcode_response`
    /// 推送作为 RX 字节流发布。端口名使用 `host:port`，如 `192.168.1.100:7125`。
    ///
    /// 打开成功后与真实串口完全一致地接入 DataBus（TX/RX 事件、生命周期事件），
    /// 终端 / 发送器 / 设备列表无需任何改动即可复用。
    pub fn open_network_serial(&self, config: NetworkSerialConfig) -> TransportResult<String> {
        self.reap_closing();
        let port_name = config.display_name();

        // 同名已在打开：直接成功（同样要求句柄真的还活着，见 open_serial 的说明）
        {
            let guard = self.ports.lock();
            if let Some(existing) = guard.get(&port_name)
                && !port_is_dead(existing)
            {
                return Ok(port_name);
            }
        }

        // 配置变化时：同步等待旧 worker 退出再打开
        self.close_port_blocking(&port_name, Duration::from_millis(100))?;

        let (writer, command_rx) = bounded::<SerialCommand>(1024);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let connecting = Arc::new(AtomicBool::new(true));
        let source = format!("serial:{port_name}");

        // worker 拿走的是同一批 Arc 的副本：`stop` / `alive` / `connecting` 之后还要
        // 装进 `PortHandle`，`source` 还要发生命周期事件，所以这里逐个 clone。
        // 取 UI 重绘唤醒器（app 层注入），传给 worker 在 publish 后调用；先落进局部
        // 变量再构造上下文，是为了让锁在语句结束就释放，不要横跨 `thread::spawn`。
        let waker = self.repaint_waker.lock().clone();
        let join = network::spawn_network_worker(network::NetworkWorkerContext {
            config: config.clone(),
            command_rx,
            stop: Arc::clone(&stop),
            alive: Arc::clone(&alive),
            connecting: Arc::clone(&connecting),
            bus: self.bus.clone(),
            source: source.clone(),
            waker,
        })?;

        self.ports.lock().insert(
            port_name.clone(),
            PortHandle {
                // 网络端口把“波特率”位置复用作服务器端口，供日志显示。
                config: SerialConfig {
                    port_name: port_name.clone(),
                    baud_rate: config.port as u32,
                    ..SerialConfig::default()
                },
                connecting,
                writer,
                #[cfg(windows)]
                wake: None,
                stop,
                alive,
                join: Some(join),
            },
        );

        self.bus.publish(Event::system_log(
            LogLevel::Info,
            "transport.network",
            format!("正在连接 {port_name}"),
        ));

        // 发布结构化生命周期事件，供插件监听
        self.bus.publish(Event::new(
            tool_core::topics::SERIAL_OPENED,
            source,
            Direction::Internal,
            Payload::Json(serde_json::json!({
                "port": port_name,
                "network": true,
            })),
        ));

        Ok(port_name)
    }

    // ── 交互式 SSH 串口（系统 OpenSSH 透传）──

    /// 打开一个交互式 SSH 串口会话。端口名使用 `SshSerialConfig::display_name()`，
    /// 认证由本机 OpenSSH（Agent/默认密钥/`ssh -i`）完成；stdin/stdout 作为
    /// 双向串口接入与真实串口相同的 DataBus 事件。
    pub fn open_ssh_serial(&self, config: SshSerialConfig) -> TransportResult<String> {
        self.reap_closing();
        let port_name = config.display_name();

        {
            let guard = self.ports.lock();
            if let Some(existing) = guard.get(&port_name)
                && !port_is_dead(existing)
            {
                return Ok(port_name);
            }
        }

        self.close_port_blocking(&port_name, Duration::from_millis(100))?;

        let (writer, command_rx) = bounded::<SerialCommand>(1024);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let connecting = Arc::new(AtomicBool::new(true));
        let source = format!("serial:{port_name}");
        let waker = self.repaint_waker.lock().clone();
        let join = ssh::spawn_ssh_worker(ssh::SshWorkerContext {
            config: config.clone(),
            command_rx,
            stop: Arc::clone(&stop),
            alive: Arc::clone(&alive),
            connecting: Arc::clone(&connecting),
            bus: self.bus.clone(),
            source: source.clone(),
            waker,
            program: ssh::default_ssh_program(),
            base_args: Vec::new(),
        })?;

        self.ports.lock().insert(
            port_name.clone(),
            PortHandle {
                config: SerialConfig {
                    port_name: port_name.clone(),
                    baud_rate: config.port as u32,
                    ..SerialConfig::default()
                },
                connecting,
                writer,
                #[cfg(windows)]
                wake: None,
                stop,
                alive,
                join: Some(join),
            },
        );

        self.bus.publish(Event::system_log(
            LogLevel::Info,
            "transport.ssh",
            format!("正在连接 {port_name}（SSH）"),
        ));
        self.bus.publish(Event::new(
            tool_core::topics::SERIAL_OPENED,
            source,
            Direction::Internal,
            Payload::Json(serde_json::json!({
                "port": port_name,
                "ssh": true,
            })),
        ));
        Ok(port_name)
    }

    // ── 发送到指定端口 ──
    pub fn send_to(&self, port_name: &str, bytes: Vec<u8>) -> TransportResult<()> {
        self.enqueue_command(
            port_name,
            SerialCommand::Write {
                bytes,
                completion: None,
            },
        )
    }

    /// 入队一次写入并等待唯一的端口 worker 真正执行完毕 —— 这是异步平台后端使用的语义。
    pub fn send_to_blocking(
        &self,
        port_name: &str,
        bytes: Vec<u8>,
        timeout: Duration,
    ) -> TransportResult<()> {
        let (completion, result) = bounded(1);
        self.enqueue_command(
            port_name,
            SerialCommand::Write {
                bytes,
                completion: Some(completion),
            },
        )?;
        wait_for_completion(result, timeout, "串口写入超时")
    }

    fn enqueue_command(&self, port_name: &str, command: SerialCommand) -> TransportResult<()> {
        self.reap_closing();
        let writer = {
            let guard = self.ports.lock();
            let resolved = Self::resolve_open_port_name_locked(&guard, port_name)
                .ok_or_else(|| TransportError::PortNotOpen(port_name.to_owned()))?;
            let worker = guard
                .get(&resolved)
                .ok_or_else(|| TransportError::PortNotOpen(port_name.to_owned()))?;
            // 死亡判定提前于取 writer：这是一处**防御性早退**，不是"UI 一路显示已发"
            // 那个症状的修复。worker 按值持有 `Receiver`（本 crate 内没有 clone，也没有
            // catch_unwind/forget），线程一结束 receiver 就被 drop，旧代码走到底同样在
            // `try_send` 上拿到 `Disconnected` → `WorkerClosed`。换判定真正买到的是：省掉
            // 下面那次为 `wake` 的第二次 `ports.lock()`，以及判死不再依赖单个信号 ——
            // `join` 已被 `take()` 走的句柄由 `alive` 兜住，忘了置位的线程由
            // `is_finished()` 兜住。
            // "卡住却没退出"的 worker（`alive` 为 true、`is_finished()` 为 false）不再靠这里
            // 兜住：Windows worker 现在每秒做一次存活探测（`IDLE_PROBE_MS` /
            // `NativeSerialPort::probe_alive`），设备消失后它会自己退出并发布
            // `transport.serial.closed`（reason = device_lost），本判定照旧只看两个信号。
            if port_is_dead(worker) {
                return Err(TransportError::WorkerClosed);
            }
            worker.writer.clone()
        };
        #[cfg(windows)]
        let wake = {
            let guard = self.ports.lock();
            let resolved = Self::resolve_open_port_name_locked(&guard, port_name)
                .ok_or_else(|| TransportError::PortNotOpen(port_name.to_owned()))?;
            guard.get(&resolved).and_then(|worker| worker.wake.clone())
        };
        writer.try_send(command).map_err(|e| match e {
            crossbeam_channel::TrySendError::Full(_) => TransportError::QueueFull,
            crossbeam_channel::TrySendError::Disconnected(_) => TransportError::WorkerClosed,
        })?;
        #[cfg(windows)]
        if let Some(wake) = wake {
            wake.set();
        }
        Ok(())
    }

    // ── 向后兼容：发送到第一个已打开端口（按端口名排序保证确定性） ──
    pub fn send(&self, bytes: Vec<u8>) -> TransportResult<()> {
        let guard = self.ports.lock();
        let name = guard
            .keys()
            .min() // 按字典序取最小，保证确定性而非 HashMap 随机
            .cloned()
            .ok_or(TransportError::NoOpenPort)?;
        drop(guard);
        self.send_to(&name, bytes)
    }

    pub fn send_text_to(&self, port_name: &str, text: &str) -> TransportResult<()> {
        self.send_to(port_name, text.as_bytes().to_vec())
    }

    pub fn send_hex_to(&self, port_name: &str, input: &str) -> TransportResult<()> {
        // HEX 判定唯一真相在 `tool_core`（native/wasm 共用）；这里只把它返回的裸文案
        // 重建成本 crate 的错误变体，`translate_error` 的中文提示不变。
        let bytes = tool_core::parse_hex(input).map_err(TransportError::InvalidHex)?;
        self.send_to(port_name, bytes)
    }

    // ── 状态 ──
    pub fn status_port(&self, port_name: &str) -> TransportStatus {
        self.reap_closing();
        self.reap_dead_ports();
        let guard = self.ports.lock();
        let key = Self::resolve_open_port_name_locked(&guard, port_name)
            .unwrap_or_else(|| port_name.to_owned());
        match guard.get(&key) {
            Some(handle) => status_for(handle),
            None => TransportStatus::closed(),
        }
    }

    pub fn status_all(&self) -> Vec<TransportStatus> {
        self.reap_closing();
        self.reap_dead_ports();
        self.ports.lock().values().map(status_for).collect()
    }

    pub fn open_ports(&self) -> Vec<String> {
        self.reap_closing();
        self.reap_dead_ports();
        self.ports.lock().keys().cloned().collect()
    }

    pub fn set_dtr(&self, port_name: &str, value: bool) -> TransportResult<()> {
        self.enqueue_command(
            port_name,
            SerialCommand::SetDtr {
                value,
                completion: None,
            },
        )
    }

    pub fn set_rts(&self, port_name: &str, value: bool) -> TransportResult<()> {
        self.enqueue_command(
            port_name,
            SerialCommand::SetRts {
                value,
                completion: None,
            },
        )
    }

    pub fn set_dtr_blocking(
        &self,
        port_name: &str,
        value: bool,
        timeout: Duration,
    ) -> TransportResult<()> {
        self.send_control_blocking(port_name, BlockingControl::SetDtr { value }, timeout)
    }

    pub fn set_rts_blocking(
        &self,
        port_name: &str,
        value: bool,
        timeout: Duration,
    ) -> TransportResult<()> {
        self.send_control_blocking(port_name, BlockingControl::SetRts { value }, timeout)
    }

    fn send_control_blocking(
        &self,
        port_name: &str,
        control: BlockingControl,
        timeout: Duration,
    ) -> TransportResult<()> {
        let (sender, result) = bounded(1);
        let command = match control {
            BlockingControl::SetDtr { value } => SerialCommand::SetDtr {
                value,
                completion: Some(sender),
            },
            BlockingControl::SetRts { value } => SerialCommand::SetRts {
                value,
                completion: Some(sender),
            },
        };
        self.enqueue_command(port_name, command)?;
        wait_for_completion(result, timeout, "串口控制信号超时")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造测试用 PortHandle（无真实 worker 线程，join=None）。
    fn make_test_handle(alive: bool) -> PortHandle {
        PortHandle {
            config: SerialConfig::default(),
            connecting: Arc::new(AtomicBool::new(false)),
            writer: bounded::<SerialCommand>(1).0,
            #[cfg(windows)]
            wake: None,
            stop: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(alive)),
            join: None,
        }
    }

    #[test]
    fn resolve_open_port_name_exact_match() {
        let mut ports = HashMap::new();
        ports.insert("COM3".to_owned(), make_test_handle(true));
        assert_eq!(
            TransportManager::resolve_open_port_name_locked(&ports, "COM3"),
            Some("COM3".to_owned())
        );
    }

    #[test]
    fn resolve_open_port_name_case_insensitive() {
        let mut ports = HashMap::new();
        ports.insert("COM3".to_owned(), make_test_handle(true));
        assert_eq!(
            TransportManager::resolve_open_port_name_locked(&ports, "com3"),
            Some("COM3".to_owned())
        );
    }

    #[test]
    fn resolve_open_port_name_not_found() {
        let ports = HashMap::new();
        assert_eq!(
            TransportManager::resolve_open_port_name_locked(&ports, "COM3"),
            None
        );
    }

    #[test]
    fn transport_manager_new_has_no_open_ports() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        assert!(tm.open_ports().is_empty());
    }

    // `parse_hex_rejects_empty` / `parse_hex_rejects_invalid_chars` 随函数一并迁入
    // `crates/core/src/lib.rs`（断言逐字未改）。这里改为钉住迁移后 transport 仍然负责的
    // 那一环：裸文案必须重建为 `TransportError::InvalidHex`，否则 `translate_error`
    // 的中文提示会退化成未知错误。
    #[test]
    fn send_hex_to_maps_core_parse_error() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        let error = tm
            .send_hex_to("NO-SUCH-PORT", "gg")
            .expect_err("非 HEX 字符必须在投递前被拒绝");
        assert!(
            matches!(&error, TransportError::InvalidHex(message) if message == "'gg' is not hex"),
            "transport 必须把 tool_core 的裸文案包进 InvalidHex，实际: {error:?}"
        );
    }

    // ── #13: TransportManager 并发状态机测试 ──

    /// 自旋等待线程终止。断言对象是"线程已终止"这一事实本身，时限只是防止
    /// 测试永久卡死的兜底，**不是**通过条件（被测线程除了 panic 什么都不做）。
    fn wait_thread_finished(join: &JoinHandle<()>) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !join.is_finished() {
            assert!(
                std::time::Instant::now() < deadline,
                "worker 线程应在合理时间内终止"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn port_is_dead_accepts_finished_join_without_alive_flag() {
        // 线程已终止 = 端口已死亡，与 worker 有没有记得置位无关。
        let mut handle = make_test_handle(true);
        handle.join = Some(thread::spawn(move || {
            panic!("模拟 worker panic 展开：一个 alive.store 都不会执行");
        }));
        wait_thread_finished(handle.join.as_ref().unwrap());
        assert!(
            handle.alive.load(Ordering::Acquire),
            "用例前提：没有任何代码把 alive 置为 false"
        );
        assert!(
            port_is_dead(&handle),
            "线程已退出即视为端口死亡，与 alive 标志无关"
        );
    }

    #[test]
    fn port_is_dead_keeps_healthy_handle_open() {
        // 反向：线程还在跑且 alive=true 时不得判死，否则双信号会把正常端口关掉。
        let (keep_alive_tx, keep_alive_rx) = bounded::<()>(1);
        let mut handle = make_test_handle(true);
        handle.join = Some(thread::spawn(move || {
            let _ = keep_alive_rx.recv();
        }));
        assert!(
            !port_is_dead(&handle),
            "worker 线程仍在运行时不得判定为死亡"
        );
        drop(keep_alive_tx);
        wait_thread_finished(handle.join.as_ref().unwrap());
        assert!(port_is_dead(&handle), "同一句柄在线程终止后必须立刻判死");
    }

    #[test]
    fn enqueue_command_rejects_handle_whose_worker_thread_finished() {
        // **谓词级**单测：锁定 `port_is_dead` 挂在 `enqueue_command` 这道门上，即判死
        // 只看句柄自身的两个信号、与 channel 状态无关。
        //
        // 这里"receiver 还握在测试手里"的通道状态在**生产里不可达**：worker 按值持有
        // Receiver（本 crate 无 clone / catch_unwind / forget），线程一结束 receiver 就
        // 被 drop，旧代码在 `try_send` 上同样得到 `Disconnected` → `WorkerClosed`。所以
        // 本测试不是"UI 一路显示已发"那个症状的复现，它也不声称修好了那个症状（那个洞是
        // 卡住未退出的 worker，见 `enqueue_command` 处的注释）。
        //
        // 留着它的价值有两条：(1) 它是"哪天有人从 worker 里 clone 出一个 Receiver、于是
        // 通道健康而线程已死"这一回归的绊线；(2) 它顺带覆盖了 `join: Some(finished)` 但
        // `alive` 仍为 true 的形状，正是 guard 缺席时的样子。
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        let (writer, reader) = bounded::<SerialCommand>(4);
        let mut handle = make_test_handle(true);
        handle.writer = writer;
        handle.join = Some(thread::spawn(|| {}));
        wait_thread_finished(handle.join.as_ref().unwrap());
        tm.ports.lock().insert("COM3".to_owned(), handle);

        let err = tm.send_to("COM3", vec![0x01]).unwrap_err();
        assert!(matches!(err, TransportError::WorkerClosed), "got {err:?}");
        assert!(
            reader.try_recv().is_err(),
            "死亡句柄的命令通道不得收到任何字节"
        );
    }

    #[test]
    fn send_to_returns_port_not_open_for_unknown_port() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        // 端口表为空，任意端口名应返回 PortNotOpen。
        let err = tm.send_to("COM99", vec![0x01]).unwrap_err();
        assert!(matches!(err, TransportError::PortNotOpen(_)));
    }

    #[test]
    fn send_to_returns_worker_closed_for_dead_handle() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        // 手动塞入一个 dead handle（alive=false），模拟 worker 已退出但 handle 未清理。
        tm.ports
            .lock()
            .insert("COM3".to_owned(), make_test_handle(false));
        let err = tm.send_to("COM3", vec![0x01]).unwrap_err();
        assert!(matches!(err, TransportError::WorkerClosed), "got {err:?}");
    }

    #[test]
    fn send_to_returns_queue_full_when_channel_full() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        // 用 capacity=1 的 writer，塞入一条后下一条应 QueueFull。
        let mut handle = make_test_handle(true);
        let (writer, _rx) = bounded::<SerialCommand>(1);
        handle.writer = writer;
        tm.ports.lock().insert("COM3".to_owned(), handle);
        // 先发一条填满 channel（capacity=1）。
        assert!(tm.send_to("COM3", vec![0x01]).is_ok());
        // 第二条应 QueueFull。
        let err = tm.send_to("COM3", vec![0x02]).unwrap_err();
        assert!(matches!(err, TransportError::QueueFull), "got {err:?}");
    }

    #[test]
    fn close_port_blocking_returns_ok_for_unknown_port() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        // 不存在的端口：close_port_blocking 应返回 Ok（无操作），不 panic。
        let result = tm.close_port_blocking("COM99", Duration::from_millis(10));
        assert!(result.is_ok());
    }

    #[test]
    fn close_port_blocking_sets_stop_and_removes_handle() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        let stop = Arc::new(AtomicBool::new(false));
        let mut handle = make_test_handle(true);
        handle.stop = Arc::clone(&stop);
        tm.ports.lock().insert("COM3".to_owned(), handle);
        // close_port_blocking 无 join（join=None）时直接返回 Ok。
        let result = tm.close_port_blocking("COM3", Duration::from_millis(10));
        assert!(result.is_ok());
        // stop 应被置 true。
        assert!(stop.load(Ordering::Acquire));
        // ports 表中应已移除。
        assert!(tm.ports.lock().get("COM3").is_none());
    }

    #[test]
    fn reap_dead_ports_removes_dead_handles() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        // 塞入一个 alive、一个 dead。
        tm.ports
            .lock()
            .insert("COM3".to_owned(), make_test_handle(true));
        tm.ports
            .lock()
            .insert("COM4".to_owned(), make_test_handle(false));
        tm.reap_dead_ports();
        let ports = tm.ports.lock();
        assert!(ports.contains_key("COM3"), "alive handle 应保留");
        assert!(!ports.contains_key("COM4"), "dead handle 应被 reap 移除");
    }

    #[test]
    fn status_port_returns_closed_for_dead_handle() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        tm.ports
            .lock()
            .insert("COM3".to_owned(), make_test_handle(false));
        let status = tm.status_port("COM3");
        assert!(!status.open, "dead handle 的 status 应为 closed");
    }

    #[test]
    fn status_port_returns_open_for_alive_handle() {
        let bus = DataBus::new();
        let tm = TransportManager::new(bus);
        tm.ports
            .lock()
            .insert("COM3".to_owned(), make_test_handle(true));
        let status = tm.status_port("COM3");
        assert!(status.open);
        assert_eq!(status.port_name.as_deref(), Some(""));
    }

    /// `AliveGuard` 本身：**不需要任何端口**。
    ///
    /// 这条测的是 guard 这个类型的语义 —— 线程 panic 展开时 `Drop` 仍然执行。
    /// 至于"Windows 生产入口 `NativeWorker::run` 身上到底挂没挂这个 guard"，那是
    /// 另一条事实，由 `windows_native.rs` 里的 `native_worker_run_...` 测试覆盖
    /// （无需端口、无需硬件：`stop` 预先置位即可让 `run_impl` 第一句返回）。
    /// 两者合起来才是 Windows 侧的完整证据：类型对 + 站点对。
    #[test]
    fn alive_guard_clears_flag_when_thread_panics() {
        let alive = Arc::new(AtomicBool::new(true));
        let guard_alive = Arc::clone(&alive);
        let join = std::thread::spawn(move || {
            let _guard = AliveGuard(guard_alive);
            panic!("模拟 worker 线程 panic 展开");
        });
        assert!(
            join.join().is_err(),
            "mock 线程必须 panic，否则本测试什么都没测到"
        );
        // join() 返回即意味着展开已完成 ⇒ guard 已经 drop，无需任何等待/超时。
        assert!(
            !alive.load(Ordering::Acquire),
            "worker panic 后 alive 必须为 false，否则端口成为不可恢复的僵尸"
        );
    }

    #[test]
    fn alive_guard_clears_flag_on_normal_exit() {
        // panic 之外的一侧：guard 取代显式 store 后，正常返回同样要清零。
        let alive = Arc::new(AtomicBool::new(true));
        let guard_alive = Arc::clone(&alive);
        let join = std::thread::spawn(move || {
            let _guard = AliveGuard(guard_alive);
        });
        join.join().unwrap();
        assert!(
            !alive.load(Ordering::Acquire),
            "worker 正常退出后 alive 必须为 false"
        );
    }
}
