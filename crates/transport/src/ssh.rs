//! 交互式 SSH 串口：把本机 OpenSSH 客户端作为端口 worker 的子进程，
//! 把 stdin/stdout 当作双向串口，终端/发送器/插件与真实串口使用同一套事件。
//!
//! 认证完全交给 OpenSSH：SSH Agent、默认密钥、`~/.ssh/config` 或显式私钥路径。
//! 使用 `BatchMode=yes` 避免在无 TTY 的桌面进程中挂起等待密码提示；认证失败时
//! OpenSSH 会立即退出并把原因写入 stderr，宿主将其转成可读错误日志。

use crate::{
    AliveGuard, RepaintWaker, SerialCommand, TransportResult, serial_rx_event, serial_tx_event,
};
use crossbeam_channel::Receiver;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tool_core::{Event, LogLevel};
use tool_databus::DataBus;

pub use tool_core::SshSerialConfig;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

fn publish_ssh_error(bus: &DataBus, port_name: &str, detail: impl std::fmt::Display) {
    bus.publish(Event::system_log(
        LogLevel::Error,
        "transport.ssh",
        format!("{port_name} {detail}"),
    ));
}

pub(crate) struct SshWorkerContext {
    pub(crate) config: SshSerialConfig,
    pub(crate) command_rx: Receiver<SerialCommand>,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) alive: Arc<AtomicBool>,
    pub(crate) connecting: Arc<AtomicBool>,
    pub(crate) bus: DataBus,
    pub(crate) source: String,
    pub(crate) waker: Option<Arc<dyn RepaintWaker>>,
    /// OpenSSH 可执行文件；默认 `ssh`，可通过环境变量或测试替换。
    pub(crate) program: OsString,
    /// 测试注入的前置参数（生产为空）。
    pub(crate) base_args: Vec<OsString>,
}

pub(crate) fn default_ssh_program() -> OsString {
    std::env::var_os("HARDWARE_WORKBENCH_SSH_BIN")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OsString::from("ssh"))
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}

fn ssh_arguments(config: &SshSerialConfig) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    for arg in [
        "-tt",
        "-v",
        "-e",
        "none",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        "-p",
    ] {
        args.push(OsString::from(arg));
    }
    args.push(OsString::from(config.port.to_string()));
    if !config.key_path.trim().is_empty() {
        args.push(OsString::from("-i"));
        args.push(expand_tilde(config.key_path.trim()).into_os_string());
    }
    args.push(OsString::from(config.target()));
    let remote_command = config.remote_command.trim();
    if !remote_command.is_empty() {
        args.push(OsString::from(remote_command));
    }
    args
}

/// OpenSSH `-v` 输出中确认认证/会话已建立的标记（大小写不敏感的英文原文）。
fn is_authenticated_line(line: &str) -> bool {
    line.contains("Authenticated to") || line.contains("Entering interactive session")
}

/// `-v` 的大量调试输出和已知的主机密钥提示不进入系统日志。
fn should_publish_stderr(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains("debug1:")
        || trimmed.contains("debug2:")
        || trimmed.contains("debug3:")
        || trimmed.starts_with("OpenSSH_")
        || trimmed.starts_with("OpenSSH_for_")
        || trimmed.contains("Permanently added")
        || (trimmed.starts_with("Connection to ") && trimmed.contains("closed."))
    {
        return false;
    }
    true
}

pub(crate) fn spawn_ssh_worker(context: SshWorkerContext) -> TransportResult<JoinHandle<()>> {
    Ok(thread::spawn(move || ssh_worker_loop(context)))
}

struct SshRuntime {
    command_rx: Receiver<SerialCommand>,
    stop: Arc<AtomicBool>,
    connecting: Arc<AtomicBool>,
    bus: DataBus,
    source: String,
    port_name: String,
    waker: Option<Arc<dyn RepaintWaker>>,
    stderr_rx: Receiver<String>,
}

struct SshPumps {
    stdout: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
}

struct SshDriveOutcome {
    exit_status: Option<std::process::ExitStatus>,
    had_stderr_error: bool,
    write_failed: bool,
    timed_out: bool,
}

fn spawn_ssh_process(
    program: OsString,
    base_args: Vec<OsString>,
    config: &SshSerialConfig,
) -> std::io::Result<std::process::Child> {
    let mut command = Command::new(program);
    command.args(base_args);
    command.args(ssh_arguments(config));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn spawn_ssh_pumps(
    stdout: Option<std::process::ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
    bus: &DataBus,
    source: &str,
    connecting: &Arc<AtomicBool>,
    stop: &Arc<AtomicBool>,
    waker: &Option<Arc<dyn RepaintWaker>>,
) -> (SshPumps, Receiver<String>) {
    let stdout = stdout.map(|stdout| {
        let bus = bus.clone();
        let source = source.to_owned();
        let connecting = Arc::clone(connecting);
        let stop = Arc::clone(stop);
        let waker = waker.clone();
        thread::spawn(move || pump_stdout(stdout, &bus, &source, &connecting, &stop, &waker))
    });
    let (stderr_tx, stderr_rx) = crossbeam_channel::unbounded::<String>();
    let stderr = stderr.map(|stderr| {
        thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut buffer = Vec::new();
            loop {
                buffer.clear();
                match reader.read_until(b'\n', &mut buffer) {
                    Ok(0) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buffer)
                            .trim_end_matches(['\r', '\n'])
                            .to_owned();
                        if stderr_tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        })
    });
    (SshPumps { stdout, stderr }, stderr_rx)
}

fn ssh_worker_loop(context: SshWorkerContext) {
    let SshWorkerContext {
        config,
        command_rx,
        stop,
        alive,
        connecting,
        bus,
        source,
        waker,
        program,
        base_args,
    } = context;
    let _alive_guard = AliveGuard(Arc::clone(&alive));
    let port_name = crate::extract_port(&source);

    if let Err(detail) = config.validate() {
        publish_ssh_error(&bus, &port_name, format_args!("SSH 配置无效：{detail}"));
        return;
    }
    let mut child = match spawn_ssh_process(program, base_args, &config) {
        Ok(child) => child,
        Err(error) => {
            publish_ssh_error(&bus, &port_name, format_args!("SSH 启动失败：{error}"));
            return;
        }
    };
    let mut stdin = child.stdin.take();
    let (pumps, stderr_rx) = spawn_ssh_pumps(
        child.stdout.take(),
        child.stderr.take(),
        &bus,
        &source,
        &connecting,
        &stop,
        &waker,
    );
    let runtime = SshRuntime {
        command_rx,
        stop,
        connecting,
        bus,
        source,
        port_name,
        waker,
        stderr_rx,
    };
    let outcome = drive_ssh_child(&runtime, &mut child, &mut stdin, Instant::now());
    drop(stdin);
    if runtime.stop.load(Ordering::Acquire)
        || outcome.timed_out
        || outcome.write_failed
        || outcome.exit_status.is_none()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(join) = pumps.stdout {
        let _ = join.join();
    }
    if let Some(join) = pumps.stderr {
        let _ = join.join();
    }
    let mut had_stderr_error = outcome.had_stderr_error;
    drain_stderr_lines(
        &runtime.stderr_rx,
        &runtime.connecting,
        &runtime.bus,
        &runtime.port_name,
        &mut had_stderr_error,
    );
    finish_ssh_session(&runtime, &outcome, had_stderr_error);
}

fn drive_ssh_child(
    runtime: &SshRuntime,
    child: &mut std::process::Child,
    stdin: &mut Option<ChildStdin>,
    started: Instant,
) -> SshDriveOutcome {
    let mut outcome = SshDriveOutcome {
        exit_status: None,
        had_stderr_error: false,
        write_failed: false,
        timed_out: false,
    };
    loop {
        drain_stderr_lines(
            &runtime.stderr_rx,
            &runtime.connecting,
            &runtime.bus,
            &runtime.port_name,
            &mut outcome.had_stderr_error,
        );
        while let Ok(command) = runtime.command_rx.try_recv() {
            if !execute_ssh_command(
                command,
                stdin,
                &runtime.bus,
                &runtime.source,
                &runtime.port_name,
                &runtime.waker,
                &mut outcome.write_failed,
            ) {
                break;
            }
        }
        if outcome.write_failed || runtime.stop.load(Ordering::Acquire) {
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                outcome.exit_status = Some(status);
                break;
            }
            Ok(None) => {}
            Err(error) => {
                publish_ssh_error(
                    &runtime.bus,
                    &runtime.port_name,
                    format_args!("等待 SSH 进程失败：{error}"),
                );
                break;
            }
        }
        if runtime.connecting.load(Ordering::Acquire) && started.elapsed() >= CONNECT_TIMEOUT {
            outcome.timed_out = true;
            publish_ssh_error(&runtime.bus, &runtime.port_name, "SSH 连接超时（15 秒）");
            break;
        }
        thread::sleep(Duration::from_millis(3));
    }
    outcome
}

fn finish_ssh_session(runtime: &SshRuntime, outcome: &SshDriveOutcome, had_stderr_error: bool) {
    if runtime.stop.load(Ordering::Acquire) || outcome.write_failed || outcome.timed_out {
        return;
    }
    let status = outcome
        .exit_status
        .map(|status| status.to_string())
        .unwrap_or_else(|| "未知状态".to_owned());
    if runtime.connecting.load(Ordering::Acquire) {
        if !had_stderr_error {
            publish_ssh_error(
                &runtime.bus,
                &runtime.port_name,
                format_args!("SSH 连接失败：{status}"),
            );
        }
    } else {
        publish_ssh_error(
            &runtime.bus,
            &runtime.port_name,
            format_args!("SSH 会话断开：{status}"),
        );
    }
}

fn drain_stderr_lines(
    stderr_rx: &Receiver<String>,
    connecting: &AtomicBool,
    bus: &DataBus,
    port_name: &str,
    had_stderr_error: &mut bool,
) {
    while let Ok(line) = stderr_rx.try_recv() {
        if is_authenticated_line(&line) {
            connecting.store(false, Ordering::Release);
        } else if should_publish_stderr(&line) {
            *had_stderr_error = true;
            publish_ssh_error(bus, port_name, format_args!("{line}"));
        }
    }
}

/// 执行一条命令；返回 `false` 表示写入失败且 worker 必须退出。
fn execute_ssh_command(
    command: SerialCommand,
    stdin: &mut Option<ChildStdin>,
    bus: &DataBus,
    source: &str,
    port_name: &str,
    waker: &Option<Arc<dyn RepaintWaker>>,
    write_failed: &mut bool,
) -> bool {
    match command {
        SerialCommand::Write { bytes, completion } => {
            let result = match stdin.as_mut() {
                Some(stdin) => stdin.write_all(&bytes).and_then(|()| stdin.flush()),
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "SSH stdin 已关闭",
                )),
            };
            match result {
                Ok(()) => {
                    bus.publish(serial_tx_event(source.to_owned(), bytes));
                    if let Some(waker) = waker {
                        waker.wake();
                    }
                    if let Some(completion) = completion {
                        let _ = completion.send(Ok(()));
                    }
                    true
                }
                Err(error) => {
                    publish_ssh_error(bus, port_name, format_args!("写入失败：{error}"));
                    if let Some(completion) = completion {
                        let _ = completion.send(Err(error));
                    }
                    *write_failed = true;
                    false
                }
            }
        }
        SerialCommand::SetDtr { completion, .. } | SerialCommand::SetRts { completion, .. } => {
            if let Some(completion) = completion {
                let _ = completion.send(Err(std::io::Error::other("SSH 端口不支持 DTR/RTS")));
            }
            true
        }
    }
}

fn pump_stdout(
    stdout: impl Read,
    bus: &DataBus,
    source: &str,
    connecting: &AtomicBool,
    stop: &AtomicBool,
    waker: &Option<Arc<dyn RepaintWaker>>,
) {
    let mut reader = BufReader::new(stdout);
    let mut buffer = [0_u8; 4096];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(size) => {
                connecting.store(false, Ordering::Release);
                bus.publish(serial_rx_event(source.to_owned(), buffer[..size].to_vec()));
                if let Some(waker) = waker {
                    waker.wake();
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> SshSerialConfig {
        SshSerialConfig {
            name: "板端串口".into(),
            host: "192.168.1.20".into(),
            port: 2222,
            username: "pi".into(),
            key_path: "~/.ssh/id_ed25519".into(),
            remote_command: "picocom -b 115200 /dev/ttyUSB0".into(),
        }
    }

    #[test]
    fn ssh_arguments_build_interactive_session_flags() {
        let args: Vec<String> = ssh_arguments(&config())
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"-tt".to_owned()));
        assert!(args.contains(&"BatchMode=yes".to_owned()));
        assert!(args.contains(&"StrictHostKeyChecking=accept-new".to_owned()));
        assert!(args.contains(&"ConnectTimeout=10".to_owned()));
        assert_eq!(args[args.len() - 2], "pi@192.168.1.20");
        assert_eq!(args[args.len() - 1], "picocom -b 115200 /dev/ttyUSB0");
        assert!(args.contains(&"-p".to_owned()));
        assert!(args.contains(&"-i".to_owned()));
    }

    #[test]
    fn authentication_marker_and_stderr_filtering_are_stable() {
        assert!(is_authenticated_line(
            "debug1: Authenticated to host (via loopback)."
        ));
        assert!(is_authenticated_line(
            "debug1: Entering interactive session."
        ));
        assert!(!is_authenticated_line("Permission denied (publickey)."));
        assert!(!should_publish_stderr("debug1: Authenticated to host"));
        assert!(!should_publish_stderr(
            "Warning: Permanently added 'host' to the list of known hosts."
        ));
        assert!(should_publish_stderr("Permission denied (publickey)."));
        assert!(should_publish_stderr(
            "ssh: connect to host 10.0.0.2 port 22: Connection refused"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn worker_bridges_stdin_stdout_and_connection_state() {
        use crate::serial_topics;
        use tool_core::Payload;
        use tool_databus::{DataBus, TopicFilter};

        let bus = DataBus::new();
        let rx = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_RX));
        let tx = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_TX));
        let (writer, command_rx) = crossbeam_channel::bounded(16);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let connecting = Arc::new(AtomicBool::new(true));
        let context = SshWorkerContext {
            config: SshSerialConfig {
                name: "echo".into(),
                host: "interactive".into(),
                ..SshSerialConfig::default()
            },
            command_rx,
            stop: Arc::clone(&stop),
            alive: Arc::clone(&alive),
            connecting: Arc::clone(&connecting),
            bus,
            source: "serial:echo".into(),
            waker: None,
            program: OsString::from("/bin/sh"),
            base_args: vec![
                OsString::from("-c"),
                OsString::from("printf 'debug1: Entering interactive session.\\n' >&2; cat"),
            ],
        };
        let join = spawn_ssh_worker(context).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while connecting.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !connecting.load(Ordering::Acquire),
            "stderr 认证标记应清除 connecting"
        );

        let (done_tx, done_rx) = crossbeam_channel::bounded(1);
        writer
            .send(SerialCommand::Write {
                bytes: b"hello\n".to_vec(),
                completion: Some(done_tx),
            })
            .unwrap();
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .unwrap();
        let event = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        match event.payload {
            Payload::Bytes(bytes) => assert_eq!(bytes, b"hello\n"),
            other => panic!("unexpected RX payload: {other:?}"),
        }
        let event = tx.recv_timeout(Duration::from_secs(2)).unwrap();
        match event.payload {
            Payload::Bytes(bytes) => assert_eq!(bytes, b"hello\n"),
            other => panic!("unexpected TX payload: {other:?}"),
        }

        stop.store(true, Ordering::Release);
        let _ = writer.send(SerialCommand::Write {
            bytes: Vec::new(),
            completion: None,
        });
        join.join().unwrap();
        assert!(!alive.load(Ordering::Acquire));
    }
}
