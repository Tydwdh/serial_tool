//! `ctx.shell.*` — 串口 Linux 控制台之上的最小 shell 会话。
//!
//! 用途：通过 USB-UART 登录打印机/主机的 Linux 控制台，执行命令、读写文件、
//! 读取日志。它**不是**第二个串口实现：写入仍走 [`TransportManager`]，读侧用
//! 独立的 DataBus 订阅，因此不依赖插件事件循环是否正在处理别的回调。
//!
//! 安装条件与 `ctx.serial` 相同（`serial` 权限）。`ctx.shell` 只存在于 native
//! 运行时；浏览器端的 Web Serial 没有同名 API，插件应检查 `ctx.shell == nil`。
//!
//! 边界说明：能登录串口控制台就意味着能以该用户身份执行任意命令；本 API 只是
//! 把 "发一行、等提示符/哨兵" 的机械动作收拢，**不扩大**已有 `ctx.serial`
//! 的权限面（后者本来就能发送同样的字节）。

use mlua::{Lua, Table};
use tool_databus::DataBus;
use tool_transport::TransportManager;

use crate::host_services::LuaHostServices;

mod api;
mod files;
mod protocol;

pub use files::{FileEntry, FileRead};
pub use protocol::CommandOutput;

/// 单次命令默认超时。
const DEFAULT_EXEC_TIMEOUT_MS: u64 = 15_000;
/// 登录（等 login:/Password:/提示符）默认超时。
const DEFAULT_LOGIN_TIMEOUT_MS: u64 = 12_000;
/// 文件读取默认上限：hex 传输会膨胀一倍，256KB 在 230400 波特率下约 22 秒。
const DEFAULT_READ_LIMIT: u64 = 256 * 1024;
/// 单次写入上限，避免插件把串口占住十几分钟。
const MAX_WRITE_BYTES: usize = 512 * 1024;
/// 命令输出上限，防止 `yes` 之类的命令把内存吃光。
const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
/// 行缓冲上限（登录提示符不一定以换行结尾，raw 文本需要单独设上限）。
/// 目录列表的 JSON 是单行，500 个长文件名可能超过 64KB，因此留 256KB。
const MAX_RAW_BYTES: usize = 256 * 1024;
/// banner/错误消息里保留的文本上限。
const MAX_BANNER_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone)]
struct ShellSession {
    port: String,
    opened_by_us: bool,
    prompt: String,
}

/// `ctx.shell` 的安装入口。仅在 native 运行时且插件拥有 `serial` 权限时调用。
pub(crate) fn create_shell_api(
    lua: &Lua,
    bus: DataBus,
    transport: TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<Table> {
    api::create_shell_api(lua, bus, transport, host_services)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::protocol::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tool_databus::TopicFilter;
    use tool_transport::serial_topics;

    #[test]
    fn strip_ansi_removes_csi_and_osc() {
        assert_eq!(strip_ansi("\x1b[1;32mready\x1b[0m"), "ready");
        assert_eq!(strip_ansi("\x1b]0;title\x07ok"), "ok");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn prompt_detection_uses_last_nonempty_line() {
        assert!(has_shell_prompt("banner # not a prompt\nroot@host:~# "));
        assert!(has_shell_prompt("\r\n$ "));
        assert!(!has_shell_prompt("login: "));
        assert!(!has_shell_prompt("ok\nstart"));
    }

    #[test]
    fn detects_rejected_login_banner() {
        assert!(login_rejected("Login incorrect"));
        assert!(login_rejected("login incorrect\n"));
        assert!(login_rejected("AUTHENTICATION FAILURE"));
        assert!(!login_rejected("Password: "));
        assert!(!login_rejected("Welcome, login correct"));
    }

    #[test]
    fn accumulator_handles_partial_login_prompt() {
        let mut acc = RxAccumulator::default();
        acc.feed("K2PRO login");
        acc.feed(": ");
        assert!(acc.clean_text().to_lowercase().contains("login:"));
    }

    #[test]
    fn shell_login_exec_read_list_write_over_virtual_serial() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let port = transport
            .open_virtual_serial("SHELL")
            .expect("打开虚拟串口");
        let tx = bus.subscribe_lossless(TopicFilter::exact(serial_topics::SERIAL_TX));
        let responder = port.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut logged_in = false;
            while !stop_thread.load(Ordering::Relaxed) && Instant::now() < deadline {
                let Ok(event) = tx.recv_timeout(Duration::from_millis(50)) else {
                    continue;
                };
                let text = event.payload.text_lossy();
                for line in text.split('\n') {
                    let line = line.trim_end_matches('\r');
                    if !logged_in {
                        if line == "root" {
                            responder.inject_rx(b"Password: ");
                        } else if line == "secret" {
                            logged_in = true;
                            responder.inject_rx(b"\r\n# ");
                        } else {
                            responder.inject_rx(b"K2PRO-6E74 login: ");
                        }
                        continue;
                    }
                    if let Some(rest) = line.strip_prefix("echo ") {
                        if let Some(sentinel) = rest.strip_suffix("$?") {
                            responder.inject_rx(format!("{sentinel}0\r\n# ").into_bytes());
                        } else {
                            responder.inject_rx(format!("{rest}\r\n# ").into_bytes());
                        }
                    } else if line.starts_with("wc -c ") {
                        responder.inject_rx(b"5\r\n# ");
                    } else if line.starts_with("xxd -p ") {
                        responder.inject_rx(b"68656c6c6f\r\n# ");
                    } else if line.starts_with("ls -la ") {
                        responder
                            .inject_rx(b"-rw-r--r-- 1 root root 12 Jan  1 00:00 printer.cfg\r\n# ");
                    }
                }
            }
        });

        let script = r#"
local s = ctx.shell.open({ port = "SHELL", baud_rate = 115200, user = "root", password = "secret" })
assert(s and s.id, "open failed")
local r = ctx.shell.exec(s.id, "echo hello", 3000)
assert(r.exit_code == 0, tostring(r.exit_code))
assert(r.output:find("hello", 1, true), "exec output: " .. tostring(r.output))
local f = ctx.shell.read_file(s.id, "/tmp/x", 1024, 5000, true)
assert(f.text == "hello", "read text: " .. tostring(f.text))
local d = ctx.shell.list_dir(s.id, "/tmp")
assert(#d.entries == 1 and d.entries[1].name == "printer.cfg", "list entries")
local w = ctx.shell.write_file(s.id, "/tmp/y", "abc")
assert(w.ok, "write failed")
ctx.shell.close(s.id)
"#;
        crate::run_script_for_test(script, bus, transport).expect("shell 脚本");
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }
}

#[cfg(test)]
mod real_hardware_tests {
    use super::*;
    use super::files::*;
    use super::protocol::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::Duration;

    /// 可选的真实控制台冒烟测试。只在显式设置环境变量并加 `--ignored` 时运行：
    /// `OMP_SHELL_PORT=COM4 OMP_SHELL_BAUD=3000000 OMP_SHELL_USER=root OMP_SHELL_PASS=...`
    /// 只执行只读命令并写一个 `/tmp` 临时文件；不会碰打印机配置或启动打印。
    #[test]
    #[ignore = "requires a real serial console and OMP_SHELL_PORT/USER/PASS"]
    fn real_console_smoke_from_env() {
        let Ok(port) = std::env::var("OMP_SHELL_PORT") else {
            return;
        };
        let baud = std::env::var("OMP_SHELL_BAUD")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(3_000_000);
        let user = std::env::var("OMP_SHELL_USER").ok();
        let password = std::env::var("OMP_SHELL_PASS").ok();

        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let stop: Option<Arc<AtomicBool>> = None;
        let session = open_session(
            &transport,
            &bus,
            &stop,
            OpenRequest {
                port: &port,
                baud_rate: baud,
                user: user.as_deref(),
                password: password.as_deref(),
                login_timeout: Duration::from_secs(30),
            },
        )
        .unwrap_or_else(|error| panic!("登录失败：{error}"));

        println!("prompt={:?}", session.prompt);
        let mut sequence = 0u64;
        let commands = [
            "uname -a",
            "id",
            "echo \"SHELL=$SHELL PWD=$(pwd)\"",
            "ls -la /usr/data/printer_data/config",
        ];
        for command in commands {
            sequence += 1;
            let sentinel = format!("__HW_REAL_{}_{}__", tool_core::now_timestamp_ms(), sequence);
            match run_command(
                &transport,
                &bus,
                &stop,
                &session.port,
                command,
                Duration::from_secs(15),
                &sentinel,
            ) {
                Ok(output) => println!(
                    "$ {command}\n{}\n(exit={:?}, {}ms)",
                    output.output, output.exit_code, output.elapsed_ms
                ),
                Err(error) => println!("$ {command}\nERROR: {error}"),
            }
        }

        match shell_list_dir(
            ShellIo {
                transport: &transport,
                bus: &bus,
                stop: &stop,
                port: &session.port,
            },
            "/usr/data/printer_data/config",
            Duration::from_secs(10),
        ) {
            Ok(entries) => {
                println!("list_dir entries={}", entries.len());
                for entry in entries.iter().take(10) {
                    println!(
                        "  {} dir={} size={} modified={}",
                        entry.name, entry.dir, entry.size, entry.modified
                    );
                }
            }
            Err(error) => println!("list_dir ERROR: {error}"),
        }

        match shell_read_file(
            ShellIo {
                transport: &transport,
                bus: &bus,
                stop: &stop,
                port: &session.port,
            },
            "/usr/data/printer_data/config/printer.cfg",
            4096,
            false,
            Duration::from_secs(10),
        ) {
            Ok(file) => println!(
                "read_file size={} bytes={} truncated={} head={:?}",
                file.size,
                file.bytes,
                file.truncated,
                truncated_text(&file.text, 120)
            ),
            Err(error) => println!("read_file ERROR: {error}"),
        }

        let probe = b"hello\n\0world\n";
        match shell_write_file(
            ShellIo {
                transport: &transport,
                bus: &bus,
                stop: &stop,
                port: &session.port,
            },
            "/tmp/omp_shell_test.txt",
            probe,
            Duration::from_secs(15),
        ) {
            Ok(()) => println!("write_file ok"),
            Err(error) => println!("write_file ERROR: {error}"),
        }
        match shell_read_file(
            ShellIo {
                transport: &transport,
                bus: &bus,
                stop: &stop,
                port: &session.port,
            },
            "/tmp/omp_shell_test.txt",
            1024,
            false,
            Duration::from_secs(10),
        ) {
            Ok(file) => println!(
                "read_back bytes={} size={} text={:?}",
                file.bytes, file.size, file.text
            ),
            Err(error) => println!("read_back ERROR: {error}"),
        }
        let _ = run_command(
            &transport,
            &bus,
            &stop,
            &session.port,
            "rm -f /tmp/omp_shell_test.txt",
            Duration::from_secs(10),
            &format!("__HW_CLEAN_{}__", tool_core::now_timestamp_ms()),
        );

        if session.opened_by_us {
            transport.close_port(&session.port);
        }
    }
}
