//! Dedicated interactive SSH terminal session backed by a real local PTY,
//! system OpenSSH, and a `vt100` terminal emulator in the UI window.
//!
//! The SSH window owns the process; resizing the embedded terminal propagates
//! `TIOCSWINSZ`/ConPTY size to the local PTY and remote PTY. Passwords are
//! supplied through the hidden `SSH_ASKPASS` entrypoint only for process
//! startup and are never included in argv.

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use tool_core::SshSerialConfig;

pub const ASKPASS_MODE_ENV: &str = "HARDWARE_WORKBENCH_SSH_ASKPASS";
pub const ASKPASS_PASSWORD_ENV: &str = "HARDWARE_WORKBENCH_SSH_PASSWORD";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshTerminalEvent {
    Connected,
    Output(Vec<u8>),
    Closed { detail: String, success: bool },
}

pub struct SshTerminalSession {
    output_rx: std::sync::mpsc::Receiver<SshTerminalEvent>,
    writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
    child: Option<Arc<Mutex<Box<dyn portable_pty::Child + Send + Sync>>>>,
    master: Option<Box<dyn MasterPty + Send>>,
    stop: Arc<AtomicBool>,
    joins: Vec<JoinHandle<()>>,
    serial: bool,
}

struct SerialWriter(Box<dyn serialport::SerialPort>);

impl Write for SerialWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl SshTerminalSession {
    pub fn spawn(config: &SshSerialConfig, rows: u16, cols: u16) -> Result<Self, String> {
        Self::spawn_with_wake(config, rows, cols, None)
    }

    pub fn spawn_with_wake(
        config: &SshSerialConfig,
        rows: u16,
        cols: u16,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        config.validate()?;
        if config.is_serial() {
            return Self::spawn_serial_console(config, wake);
        }
        Self::spawn_with_program(config, default_ssh_program(), Vec::new(), rows, cols, wake)
    }

    fn spawn_serial_console(
        config: &SshSerialConfig,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        let port_name = config.serial_port.trim();
        let mut port = serialport::new(port_name, config.serial_baud_rate)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .timeout(Duration::from_millis(20))
            .open()
            .map_err(|error| format!("打开串口控制台 {port_name} 失败：{error}"))?;
        let reader = port
            .try_clone()
            .map_err(|error| format!("克隆串口控制台 {port_name} 失败：{error}"))?;
        let _ = port.write_all(b"\r");
        let _ = port.flush();
        let (output_tx, output_rx) = std::sync::mpsc::channel();
        let _ = output_tx.send(SshTerminalEvent::Connected);
        notify_wake(&wake);
        let stop = Arc::new(AtomicBool::new(false));
        let reader_join = spawn_serial_reader(reader, Arc::clone(&stop), output_tx, wake);
        Ok(Self {
            output_rx,
            writer: Arc::new(Mutex::new(Some(Box::new(SerialWriter(port))))),
            child: None,
            master: None,
            stop,
            joins: vec![reader_join],
            serial: true,
        })
    }

    pub(crate) fn spawn_with_program(
        config: &SshSerialConfig,
        program: OsString,
        base_args: Vec<OsString>,
        rows: u16,
        cols: u16,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, String> {
        config.validate()?;
        let (master, child, reader, writer) = spawn_pty(program, base_args, config, rows, cols)?;
        let (output_tx, output_rx) = std::sync::mpsc::channel();
        let child = Arc::new(Mutex::new(child));
        let stop = Arc::new(AtomicBool::new(false));
        let reader_join = spawn_reader(reader, output_tx.clone(), wake.clone());
        let waiter_join = spawn_waiter(Arc::clone(&child), Arc::clone(&stop), output_tx, wake);
        Ok(Self {
            output_rx,
            writer: Arc::new(Mutex::new(Some(writer))),
            child: Some(child),
            master: Some(master),
            stop,
            joins: vec![reader_join, waiter_join],
            serial: false,
        })
    }

    pub fn try_event(&self) -> Option<SshTerminalEvent> {
        self.output_rx.try_recv().ok()
    }

    pub fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let mut guard = self
            .writer
            .lock()
            .map_err(|_| "SSH 终端写入锁定失败".to_owned())?;
        let writer = guard.as_mut().ok_or_else(|| "SSH 终端已关闭".to_owned())?;
        writer
            .write_all(bytes)
            .and_then(|()| writer.flush())
            .map_err(|error| format!("SSH 写入失败：{error}"))
    }

    /// Propagate the embedded terminal viewport size to the local PTY and the
    /// remote SSH session (OpenSSH sends `window-change` on SIGWINCH).
    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<(), String> {
        if self.serial {
            return Ok(());
        }
        let Some(master) = self.master.as_ref() else {
            return Err("SSH 终端已关闭".to_owned());
        };
        master
            .resize(pty_size(rows, cols))
            .map_err(|error| format!("调整 SSH 终端大小失败：{error}"))
    }
}

impl Drop for SshTerminalSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(child) = self.child.as_ref()
            && let Ok(mut child) = child.lock()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.writer.lock().ok().map(|mut writer| writer.take());
        self.master.take();
        for join in self.joins.drain(..) {
            let _ = join.join();
        }
    }
}

type PtyMaster = Box<dyn MasterPty + Send>;
type PtyChild = Box<dyn portable_pty::Child + Send + Sync>;
type PtyParts = (
    PtyMaster,
    PtyChild,
    Box<dyn Read + Send>,
    Box<dyn Write + Send>,
);

fn pty_size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows: rows.max(2),
        cols: cols.max(20),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn spawn_pty(
    program: OsString,
    base_args: Vec<OsString>,
    config: &SshSerialConfig,
    rows: u16,
    cols: u16,
) -> Result<PtyParts, String> {
    let pair = native_pty_system()
        .openpty(pty_size(rows, cols))
        .map_err(|error| format!("创建 SSH 终端失败：{error}"))?;
    let mut command = CommandBuilder::new(&program);
    command.args(base_args);
    command.args(ssh_arguments(config));
    apply_askpass_env(&mut command, config)?;
    let child = pair
        .slave
        .spawn_command(command)
        .map_err(|error| format!("SSH 启动失败：{error}"))?;
    drop(pair.slave);
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| format!("无法读取 SSH 终端：{error}"))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|error| format!("无法写入 SSH 终端：{error}"))?;
    Ok((pair.master, child, reader, writer))
}

fn notify_wake(wake: &Option<Arc<dyn Fn() + Send + Sync>>) {
    if let Some(wake) = wake.as_ref() {
        wake();
    }
}

fn spawn_serial_reader(
    mut reader: Box<dyn serialport::SerialPort>,
    stop: Arc<AtomicBool>,
    output_tx: std::sync::mpsc::Sender<SshTerminalEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = [0_u8; 4096];
        loop {
            if stop.load(Ordering::Acquire) {
                break;
            }
            match reader.read(&mut buffer) {
                Ok(0) => thread::sleep(Duration::from_millis(10)),
                Ok(size) => {
                    if output_tx
                        .send(SshTerminalEvent::Output(buffer[..size].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                    notify_wake(&wake);
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(error) => {
                    let _ = output_tx.send(SshTerminalEvent::Closed {
                        detail: format!("串口读取失败：{error}"),
                        success: false,
                    });
                    notify_wake(&wake);
                    break;
                }
            }
        }
    })
}

fn spawn_reader(
    mut reader: Box<dyn Read + Send>,
    output_tx: std::sync::mpsc::Sender<SshTerminalEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(size) => {
                    if output_tx
                        .send(SshTerminalEvent::Output(buffer[..size].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                    notify_wake(&wake);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        notify_wake(&wake);
    })
}

fn spawn_waiter(
    child: Arc<Mutex<Box<dyn portable_pty::Child + Send + Sync>>>,
    stop: Arc<AtomicBool>,
    output_tx: std::sync::mpsc::Sender<SshTerminalEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let started = Instant::now();
        let mut announced = false;
        loop {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let status = child
                .lock()
                .ok()
                .and_then(|mut child| child.try_wait().ok().flatten());
            if let Some(status) = status {
                let detail = match status.signal() {
                    Some(signal) => format!("信号 {signal}"),
                    None => format!("退出码 {}", status.exit_code()),
                };
                let _ = output_tx.send(SshTerminalEvent::Closed {
                    detail,
                    success: status.success(),
                });
                notify_wake(&wake);
                break;
            }
            if !announced && started.elapsed() >= Duration::from_millis(250) {
                announced = true;
                let _ = output_tx.send(SshTerminalEvent::Connected);
                notify_wake(&wake);
            }
            thread::sleep(Duration::from_millis(20));
        }
    })
}

fn default_ssh_program() -> OsString {
    std::env::var_os("HARDWARE_WORKBENCH_SSH_BIN")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OsString::from("ssh"))
}

fn apply_askpass_env(command: &mut CommandBuilder, config: &SshSerialConfig) -> Result<(), String> {
    let Some(password) = config
        .password
        .as_deref()
        .filter(|password| !password.is_empty())
    else {
        command.env_remove("SSH_ASKPASS");
        command.env("SSH_ASKPASS_REQUIRE", "never");
        return Ok(());
    };
    let askpass =
        std::env::current_exe().map_err(|error| format!("无法定位 SSH askpass 程序：{error}"))?;
    let exe = askpass.to_string_lossy().into_owned();
    command.env("SSH_ASKPASS", exe);
    command.env("SSH_ASKPASS_REQUIRE", "force");
    command.env("DISPLAY", ":0");
    command.env(ASKPASS_MODE_ENV, "1");
    command.env(ASKPASS_PASSWORD_ENV, password);
    Ok(())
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
    let password_auth = config
        .password
        .as_deref()
        .is_some_and(|password| !password.is_empty());
    for arg in ["-tt", "-e", "none", "-o"] {
        args.push(OsString::from(arg));
    }
    if password_auth {
        for arg in [
            "BatchMode=no",
            "-o",
            "PubkeyAuthentication=no",
            "-o",
            "PreferredAuthentications=password,keyboard-interactive",
            "-o",
            "NumberOfPasswordPrompts=1",
            "-o",
        ] {
            args.push(OsString::from(arg));
        }
    } else {
        // 无保存密码时保持交互认证：密钥/Agent 失败后由 OpenSSH 在 PTY 内
        // 提示用户手动输入密码或密钥口令。
        args.push(OsString::from("BatchMode=no"));
        args.push(OsString::from("-o"));
    }
    for arg in [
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
            password: None,
            ..SshSerialConfig::default()
        }
    }

    #[test]
    fn ssh_arguments_build_interactive_session_flags() {
        let args: Vec<String> = ssh_arguments(&config())
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"-tt".to_owned()));
        assert!(args.contains(&"BatchMode=no".to_owned()));
        assert!(!args.contains(&"PubkeyAuthentication=no".to_owned()));
        assert!(
            !args.contains(&"PreferredAuthentications=password,keyboard-interactive".to_owned())
        );
        assert!(!args.iter().any(|arg| arg == "NumberOfPasswordPrompts=1"));
        assert!(!args.contains(&"-v".to_owned()));
        assert!(args.contains(&"-i".to_owned()));
        assert!(args.contains(&"StrictHostKeyChecking=accept-new".to_owned()));
        assert!(args.contains(&"ConnectTimeout=10".to_owned()));
        assert_eq!(args[args.len() - 2], "pi@192.168.1.20");
        assert_eq!(args[args.len() - 1], "picocom -b 115200 /dev/ttyUSB0");
        assert!(args.contains(&"-p".to_owned()));
    }

    #[test]
    fn serial_console_spawn_dispatches_without_opening_ssh() {
        let config = SshSerialConfig {
            transport: tool_core::SshTransport::Serial,
            serial_port: "COM_DOES_NOT_EXIST_9876".into(),
            serial_baud_rate: 115_200,
            ..SshSerialConfig::default()
        };
        let error = match SshTerminalSession::spawn(&config, 24, 80) {
            Ok(_) => panic!("missing serial port must not spawn successfully"),
            Err(error) => error,
        };
        assert!(error.contains("打开串口控制台"), "{error}");
    }

    #[test]
    fn askpass_env_forces_saved_password_and_keeps_terminal_prompt_when_empty() {
        use std::ffi::OsStr;

        let mut command = CommandBuilder::new("ssh");
        apply_askpass_env(&mut command, &config()).unwrap();
        assert_eq!(
            command.get_env("SSH_ASKPASS_REQUIRE"),
            Some(OsStr::new("never"))
        );
        assert!(command.get_env("SSH_ASKPASS").is_none());

        let mut command = CommandBuilder::new("ssh");
        let mut saved = config();
        saved.password = Some("s3cret".into());
        apply_askpass_env(&mut command, &saved).unwrap();
        assert_eq!(
            command.get_env("SSH_ASKPASS_REQUIRE"),
            Some(OsStr::new("force"))
        );
        assert!(command.get_env("SSH_ASKPASS").is_some());
        assert_eq!(
            command.get_env(ASKPASS_PASSWORD_ENV),
            Some(OsStr::new("s3cret"))
        );
    }

    #[test]
    fn password_auth_disables_batch_mode_and_keeps_secret_out_of_arguments() {
        let mut config = config();
        config.password = Some("s3cret".into());
        let args: Vec<String> = ssh_arguments(&config)
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"BatchMode=no".to_owned()));
        assert!(args.contains(&"PubkeyAuthentication=no".to_owned()));
        assert!(
            args.contains(&"PreferredAuthentications=password,keyboard-interactive".to_owned())
        );
        assert!(!args.iter().any(|arg| arg.contains("s3cret")));
    }

    #[cfg(unix)]
    #[test]
    fn pty_session_bridges_io_resizes_and_reports_exit() {
        let config = SshSerialConfig {
            host: "interactive".into(),
            ..SshSerialConfig::default()
        };
        let mut session = SshTerminalSession::spawn_with_program(
            &config,
            OsString::from("/bin/sh"),
            vec![
                OsString::from("-c"),
                OsString::from("printf 'hello\\n'; read line; echo \"$line\"; printf 'bye\\n'"),
            ],
            24,
            80,
            None,
        )
        .unwrap();
        session.resize(30, 100).unwrap();
        session.write(b"ping\n").unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut output = Vec::new();
        let mut closed = None;
        while closed.is_none() && Instant::now() < deadline {
            while let Some(event) = session.try_event() {
                match event {
                    SshTerminalEvent::Output(bytes) => output.extend_from_slice(&bytes),
                    SshTerminalEvent::Closed { detail, success } => {
                        closed = Some((detail, success));
                    }
                    SshTerminalEvent::Connected => {}
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        let text = String::from_utf8_lossy(&output).into_owned();
        assert!(text.contains("hello"), "output was {text:?}");
        assert!(text.contains("bye"), "output was {text:?}");
        assert!(closed.is_some_and(|(_, success)| success));
    }
}
