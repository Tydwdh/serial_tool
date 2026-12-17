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

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mlua::{Lua, Table};
use serde_json::json;
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_transport::{SerialConfig, TransportManager, serial_topics};

use crate::convert::json_to_lua_value;
use crate::host_services::LuaHostServices;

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

/// 读侧累积器：既保留完整文本（用于匹配不带换行的 `login:`），也拆出完整行
/// （用于哨兵匹配）。
#[derive(Debug, Default)]
struct RxAccumulator {
    raw: String,
    lines: VecDeque<String>,
    text: String,
}

impl RxAccumulator {
    fn feed(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.text.push_str(chunk);
        if self.text.len() > MAX_RAW_BYTES {
            let mut cut = self.text.len() - MAX_RAW_BYTES;
            while !self.text.is_char_boundary(cut) {
                cut += 1;
            }
            self.text.drain(..cut);
        }

        self.raw.push_str(chunk);
        while let Some(pos) = self.raw.find('\n') {
            let line: String = self.raw[..pos].trim_end_matches('\r').to_owned();
            self.raw.drain(..=pos);
            self.lines.push_back(strip_ansi(&line));
        }
        if self.raw.len() > MAX_RAW_BYTES {
            let mut cut = self.raw.len() - MAX_RAW_BYTES;
            while !self.raw.is_char_boundary(cut) {
                cut += 1;
            }
            self.raw.drain(..cut);
        }
    }

    fn clear(&mut self) {
        self.raw.clear();
        self.lines.clear();
        self.text.clear();
    }

    fn clean_text(&self) -> String {
        strip_ansi(&self.text)
    }
}

fn same_port(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn event_matches_port(event: &tool_core::Event, port: &str) -> bool {
    let event_port = event
        .metadata
        .get("port")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    same_port(event_port, port)
}

/// 去掉 ANSI CSI/OSC 序列。串口控制台常见的颜色和清屏码会挡住 `login:` 与哨兵。
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('[') => {
                // CSI: ESC [ ... 终止字节 @..~
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            Some(']') => {
                // OSC: ESC ] ... BEL 或 ESC \
                let mut prev = '\0';
                for ch in chars.by_ref() {
                    if ch == '\u{7}' || (prev == '\u{1b}' && ch == '\\') {
                        break;
                    }
                    prev = ch;
                }
            }
            Some('(') | Some(')') => {
                // 字符集选择：ESC ( B
                let _ = chars.next();
            }
            _ => {}
        }
    }
    out
}

fn last_nonempty_line(text: &str) -> &str {
    text.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
}

fn has_shell_prompt(text: &str) -> bool {
    let line = last_nonempty_line(text).trim_end();
    line.ends_with('#') || line.ends_with('$')
}

fn truncated_text(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut cut = limit;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &text[..cut])
}

fn pump<F>(
    subscription: &Subscription,
    port: &str,
    stop: &Option<Arc<AtomicBool>>,
    deadline: Instant,
    acc: &mut RxAccumulator,
    mut predicate: F,
) -> bool
where
    F: FnMut(&mut RxAccumulator) -> bool,
{
    loop {
        if predicate(acc) {
            return true;
        }
        if let Some(stop) = stop
            && stop.load(Ordering::Relaxed)
        {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let wait = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(50));
        match subscription.recv_timeout(wait) {
            Ok(event) => {
                if event.topic == serial_topics::SERIAL_RX && event_matches_port(&event, port) {
                    acc.feed(&event.payload.text_lossy());
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn validate_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("路径为空".to_owned());
    }
    if path.contains('\n') || path.contains('\r') || path.contains('\0') {
        return Err("路径不能包含换行或 NUL".to_owned());
    }
    Ok(())
}

fn decode_hex_lines(lines: &[String]) -> Result<Vec<u8>, String> {
    let joined: String = lines
        .iter()
        .flat_map(|line| line.chars())
        .filter(|ch| !ch.is_whitespace())
        .collect();
    if joined.is_empty() {
        return Ok(Vec::new());
    }
    tool_core::parse_hex(&joined).map_err(|error| format!("HEX 解析失败：{error}"))
}

fn looks_like_prompt_prefix(prefix: &str) -> bool {
    let prefix = prefix.trim_end();
    prefix.len() <= 120 && (prefix.ends_with('#') || prefix.ends_with('$') || prefix.ends_with('>'))
}

fn filter_echoes(lines: &mut Vec<String>, command: &str, sentinel: &str) {
    let command_lines: Vec<&str> = command
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let mut remove = 0;
    while remove < lines.len() && remove < command_lines.len() {
        let line = lines[remove].trim();
        let expected = command_lines[remove];
        if line == expected
            || (line.len() > expected.len()
                && line.ends_with(expected)
                && looks_like_prompt_prefix(&line[..line.len() - expected.len()]))
        {
            remove += 1;
        } else {
            break;
        }
    }
    if remove > 0 {
        lines.drain(..remove);
    }
    lines.retain(|line| !line.contains(&format!("echo {sentinel}")));
    if lines
        .last()
        .is_some_and(|line| line.len() < 120 && has_shell_prompt(line))
    {
        lines.pop();
    }
}

pub struct CommandOutput {
    pub output: String,
    pub exit_code: Option<i32>,
    pub elapsed_ms: u64,
}

fn run_command(
    transport: &TransportManager,
    bus: &DataBus,
    stop: &Option<Arc<AtomicBool>>,
    port: &str,
    command: &str,
    timeout: Duration,
    sentinel: &str,
) -> Result<CommandOutput, String> {
    // 先订阅再发送，避免极快的命令在订阅建立前就把回包丢掉。
    let subscription = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_RX));
    let mut payload = String::new();
    let command = command.trim_end_matches(['\n', '\r']);
    if !command.is_empty() {
        payload.push_str(command);
        payload.push('\n');
    }
    payload.push_str(&format!("echo {sentinel}$?\n"));
    transport
        .send_text_to(port, &payload)
        .map_err(|error| tool_transport::translate_error(&error))?;

    let start = Instant::now();
    let deadline = start + timeout;
    let mut acc = RxAccumulator::default();
    let mut outputs: Vec<String> = Vec::new();
    let mut exit_code = None;
    let mut found = false;
    let echo_marker = format!("echo {sentinel}");
    let mut output_bytes = 0usize;

    let matched = pump(&subscription, port, stop, deadline, &mut acc, |acc| {
        while let Some(line) = acc.lines.pop_front() {
            if line.contains(&echo_marker) {
                continue;
            }
            if let Some(pos) = line.find(sentinel) {
                let rest = line[pos + sentinel.len()..].trim();
                // 控制台会回显 `echo <sentinel>$?`；如果回显被终端的宽度/缓冲区
                // 切成了半行，它仍包含 `$?`，不能当成命令结果。
                if rest.contains("$?") {
                    continue;
                }
                let code = rest
                    .split_whitespace()
                    .next()
                    .and_then(|token| token.parse::<i32>().ok());
                if code.is_none() {
                    continue;
                }
                exit_code = code;
                found = true;
                return true;
            }
            output_bytes += line.len() + 1;
            if output_bytes > MAX_OUTPUT_BYTES {
                found = false;
                return true;
            }
            outputs.push(line);
        }
        false
    });

    if output_bytes > MAX_OUTPUT_BYTES {
        return Err(format!("命令输出超过 {} 字节，已中止", MAX_OUTPUT_BYTES));
    }
    if matched && found {
        // 吃掉命令结束后 shell 打出的下一个提示符，避免它和下一条命令的
        // 回显粘在同一行（`... # ls ...`），污染下一次解析。
        let drain_deadline = Instant::now() + Duration::from_millis(50);
        let _ = pump(&subscription, port, stop, drain_deadline, &mut acc, |acc| {
            has_shell_prompt(&acc.clean_text())
        });
    }
    if !matched || !found {
        // 超时后命令可能还占着控制台（例如 cat 等待输入）。发一个 Ctrl+C 尽力把
        // 提示符要回来；失败也不改变本函数的错误结果。
        let _ = transport.send_text_to(port, "\u{3}");
        filter_echoes(&mut outputs, command, sentinel);
        let partial = truncated_text(&outputs.join("\n"), 1_000);
        return Err(if partial.is_empty() {
            "等待命令完成超时".to_owned()
        } else {
            format!("等待命令完成超时。已收到：\n{partial}")
        });
    }

    filter_echoes(&mut outputs, command, sentinel);
    Ok(CommandOutput {
        output: outputs.join("\n"),
        exit_code,
        elapsed_ms: start.elapsed().as_millis() as u64,
    })
}

struct OpenRequest<'a> {
    port: &'a str,
    baud_rate: u32,
    user: Option<&'a str>,
    password: Option<&'a str>,
    login_timeout: Duration,
}

fn open_session(
    transport: &TransportManager,
    bus: &DataBus,
    stop: &Option<Arc<AtomicBool>>,
    request: OpenRequest<'_>,
) -> Result<ShellSession, String> {
    let status = transport.status_port(request.port);
    let opened_by_us = if status.open {
        false
    } else {
        transport
            .open_serial(SerialConfig {
                port_name: request.port.to_owned(),
                baud_rate: request.baud_rate,
                ..SerialConfig::default()
            })
            .map_err(|error| tool_transport::translate_error(&error))?;
        true
    };

    let result = login_session(transport, bus, stop, &request);
    if result.is_err() && opened_by_us {
        transport.close_port(request.port);
    }
    result.map(|(prompt, _banner)| ShellSession {
        port: request.port.to_owned(),
        opened_by_us,
        prompt,
    })
}

fn login_rejected(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("login incorrect")
        || lower.contains("login failed")
        || lower.contains("authentication failure")
}

fn login_session(
    transport: &TransportManager,
    bus: &DataBus,
    stop: &Option<Arc<AtomicBool>>,
    request: &OpenRequest<'_>,
) -> Result<(String, String), String> {
    let port = request.port;
    let login_timeout = request.login_timeout;
    let subscription = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_RX));
    let mut acc = RxAccumulator::default();

    transport
        .send_text_to(port, "\n")
        .map_err(|error| tool_transport::translate_error(&error))?;

    enum Stage {
        Login,
        Password,
    }

    let mut stage = None;
    let deadline = Instant::now() + login_timeout;
    let matched = pump(&subscription, port, stop, deadline, &mut acc, |acc| {
        let text = acc.clean_text();
        let lower = text.to_lowercase();
        if lower.contains("login:") || lower.contains("username:") {
            stage = Some(Stage::Login);
            return true;
        }
        if lower.contains("password:") {
            stage = Some(Stage::Password);
            return true;
        }
        has_shell_prompt(&text)
    });

    if !matched {
        let banner = truncated_text(&acc.clean_text(), MAX_BANNER_BYTES);
        return Err(format!(
            "未检测到 Linux 登录提示或 shell 提示符（{port}）。首屏：{}",
            if banner.trim().is_empty() {
                "（无输出）".to_owned()
            } else {
                banner
            }
        ));
    }

    // 初始 banner 只保留登录前的文本，避免密码回显（如果 console 没关 echo）进入错误消息。
    let banner = truncated_text(&acc.clean_text(), MAX_BANNER_BYTES);
    acc.clear();

    let mut need_login = matches!(stage, Some(Stage::Login));
    if matches!(stage, Some(Stage::Password)) {
        let password = request
            .password
            .ok_or_else(|| "控制台要求密码，但未提供 password".to_owned())?;
        transport
            .send_text_to(port, &format!("{password}\n"))
            .map_err(|error| tool_transport::translate_error(&error))?;
        need_login = false;
        let deadline = Instant::now() + login_timeout;
        let mut rejected = false;
        let matched = pump(&subscription, port, stop, deadline, &mut acc, |acc| {
            let text = acc.clean_text();
            if login_rejected(&text) {
                rejected = true;
                return true;
            }
            has_shell_prompt(&text)
        });
        if rejected {
            return Err(format!(
                "登录失败：控制台返回 Login incorrect（用户名或密码错误，{port}）。"
            ));
        }
        if !matched {
            return Err(format!("密码已发送，但未等到 shell 提示符（{port}）。"));
        }
        acc.clear();
    }

    if need_login {
        let user = request.user.unwrap_or("root");
        transport
            .send_text_to(port, &format!("{user}\n"))
            .map_err(|error| tool_transport::translate_error(&error))?;
        let deadline = Instant::now() + login_timeout;
        if !pump(&subscription, port, stop, deadline, &mut acc, |acc| {
            acc.clean_text().to_lowercase().contains("password:")
        }) {
            return Err(format!("已发送用户名，但未等到 Password 提示（{port}）。"));
        }
        acc.clear();
        let password = request
            .password
            .ok_or_else(|| "控制台要求密码，但未提供 password".to_owned())?;
        transport
            .send_text_to(port, &format!("{password}\n"))
            .map_err(|error| tool_transport::translate_error(&error))?;
        let deadline = Instant::now() + login_timeout;
        let mut rejected = false;
        let matched = pump(&subscription, port, stop, deadline, &mut acc, |acc| {
            let text = acc.clean_text();
            if login_rejected(&text) {
                rejected = true;
                return true;
            }
            has_shell_prompt(&text)
        });
        if rejected {
            return Err(format!(
                "登录失败：控制台返回 Login incorrect（用户名或密码错误，{port}）。"
            ));
        }
        if !matched {
            return Err(format!(
                "用户名/密码已发送，但未等到 shell 提示符（{port}）。"
            ));
        }
        acc.clear();
    }

    // 登录成功后必须再发一条无副作用命令确认 shell 真的在执行，而不是把登录横幅
    // 里恰好以 #/$ 结尾的一行当成提示符。
    let deadline = Instant::now() + login_timeout;
    let sentinel = format!("__HW_SHELL_READY_{}__", tool_core::now_timestamp_ms());
    transport
        .send_text_to(port, &format!("echo {sentinel}\n"))
        .map_err(|error| tool_transport::translate_error(&error))?;
    let mut ready = false;
    pump(&subscription, port, stop, deadline, &mut acc, |acc| {
        while let Some(line) = acc.lines.pop_front() {
            if line.trim() == sentinel {
                ready = true;
                return true;
            }
        }
        false
    });
    if !ready {
        return Err(format!("shell 未响应测试命令（{port}）。"));
    }
    let prompt_deadline = Instant::now() + Duration::from_millis(50);
    let _ = pump(
        &subscription,
        port,
        stop,
        prompt_deadline,
        &mut acc,
        |acc| has_shell_prompt(&acc.clean_text()),
    );

    let prompt = last_nonempty_line(&acc.clean_text()).trim_end().to_owned();
    Ok((prompt, banner))
}

fn session_port(
    sessions: &Arc<Mutex<HashMap<String, ShellSession>>>,
    id: &str,
) -> Result<String, String> {
    sessions
        .lock()
        .expect("shell session map poisoned")
        .get(id)
        .map(|session| session.port.clone())
        .ok_or_else(|| format!("未知 shell 会话：{id}"))
}

pub struct FileRead {
    pub text: String,
    pub bytes: usize,
    pub size: u64,
    pub truncated: bool,
}

#[derive(Clone)]
pub struct FileEntry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: String,
}

struct ShellIo<'a> {
    transport: &'a TransportManager,
    bus: &'a DataBus,
    stop: &'a Option<Arc<AtomicBool>>,
    port: &'a str,
}

fn shell_read_file(
    io: ShellIo<'_>,
    path: &str,
    max_bytes: usize,
    tail: bool,
    timeout: Duration,
) -> Result<FileRead, String> {
    let ShellIo {
        transport,
        bus,
        stop,
        port,
    } = io;
    validate_path(path)?;
    let limit = max_bytes.clamp(1, 1024 * 1024);
    let size_sentinel = format!("__HW_SIZE_{}__", tool_core::now_timestamp_ms());
    let size_cmd = format!("wc -c < {}", sh_quote(path));
    let size_output = run_command(
        transport,
        bus,
        stop,
        port,
        &size_cmd,
        timeout,
        &size_sentinel,
    )?;
    if size_output.exit_code != Some(0) {
        return Err(format!(
            "读取文件大小失败（exit={:?}）：{}",
            size_output.exit_code,
            truncated_text(&size_output.output, 1_000)
        ));
    }
    let size: u64 = size_output
        .output
        .lines()
        .find_map(|line| line.trim().parse().ok())
        .ok_or_else(|| {
            format!(
                "读取文件大小响应异常：{}",
                truncated_text(&size_output.output, 1_000)
            )
        })?;
    if size == 0 {
        return Ok(FileRead {
            text: String::new(),
            bytes: 0,
            size: 0,
            truncated: false,
        });
    }
    let offset = if tail {
        size.saturating_sub(limit as u64)
    } else {
        0
    };
    let xxd_sentinel = format!("__HW_READ_{}__", tool_core::now_timestamp_ms());
    let xxd_cmd = format!("xxd -p -s {} -l {} {}", offset, limit, sh_quote(path));
    let output = run_command(transport, bus, stop, port, &xxd_cmd, timeout, &xxd_sentinel)?;
    if output.exit_code != Some(0) {
        return Err(format!(
            "读取文件失败（exit={:?}）：{}",
            output.exit_code,
            truncated_text(&output.output, 1_000)
        ));
    }
    let lines: Vec<String> = output.output.lines().map(str::to_owned).collect();
    let bytes = decode_hex_lines(&lines)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(FileRead {
        text,
        bytes: bytes.len(),
        size,
        truncated: size > limit as u64,
    })
}

fn shell_write_file(
    io: ShellIo<'_>,
    path: &str,
    content: &[u8],
    timeout: Duration,
) -> Result<(), String> {
    let ShellIo {
        transport,
        bus,
        stop,
        port,
    } = io;
    validate_path(path)?;
    if content.len() > MAX_WRITE_BYTES {
        return Err(format!("文件超过 {} 字节上限", MAX_WRITE_BYTES));
    }
    if content.is_empty() {
        let sentinel = format!("__HW_WRITE_{}__", tool_core::now_timestamp_ms());
        let output = run_command(
            transport,
            bus,
            stop,
            port,
            &format!(": > {}", sh_quote(path)),
            timeout,
            &sentinel,
        )?;
        if output.exit_code != Some(0) {
            return Err(format!(
                "清空文件失败（exit={:?}）：{}",
                output.exit_code,
                truncated_text(&output.output, 1_000)
            ));
        }
        return Ok(());
    }
    let mut first = true;
    for chunk in content.chunks(512) {
        let mut escaped = String::with_capacity(chunk.len() * 4);
        for byte in chunk {
            escaped.push_str(&format!("\\{byte:03o}"));
        }
        let sentinel = format!(
            "__HW_WRITE_DONE_{}_{}__",
            tool_core::now_timestamp_ms(),
            if first { 1 } else { 2 }
        );
        let command = format!(
            "printf '{}' {} {}",
            escaped,
            if first { ">" } else { ">>" },
            sh_quote(path)
        );
        let output = run_command(transport, bus, stop, port, &command, timeout, &sentinel)?;
        if output.exit_code != Some(0) {
            return Err(format!(
                "写入失败（exit={:?}）：{}",
                output.exit_code,
                truncated_text(&output.output, 1_000)
            ));
        }
        first = false;
    }
    Ok(())
}

fn shell_list_dir(
    io: ShellIo<'_>,
    path: &str,
    timeout: Duration,
) -> Result<Vec<FileEntry>, String> {
    let ShellIo {
        transport,
        bus,
        stop,
        port,
    } = io;
    validate_path(path)?;
    let sentinel = format!("__HW_LIST_{}__", tool_core::now_timestamp_ms());
    let command = format!("ls -la {}", sh_quote(path));
    let output = run_command(transport, bus, stop, port, &command, timeout, &sentinel)?;
    if output.exit_code != Some(0) {
        return Err(format!(
            "列目录失败（exit={:?}）：{}",
            output.exit_code,
            truncated_text(&output.output, 1_000)
        ));
    }
    let mut entries = Vec::new();
    for line in output.output.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 9 || parts[0] == "total" {
            continue;
        }
        let name = parts[8..].join(" ");
        if name == "." || name == ".." {
            continue;
        }
        let Some(size) = parts[4].parse::<u64>().ok() else {
            continue;
        };
        entries.push(FileEntry {
            name,
            dir: parts[0].starts_with('d'),
            size,
            modified: format!("{} {} {}", parts[5], parts[6], parts[7]),
        });
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.cmp(&b.name)));
    Ok(entries)
}

/// `ctx.shell` 的安装入口。仅在 native 运行时且插件拥有 `serial` 权限时调用。
pub(crate) fn create_shell_api(
    lua: &Lua,
    bus: DataBus,
    transport: TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<Table> {
    let shell = lua.create_table()?;
    let sessions: Arc<Mutex<HashMap<String, ShellSession>>> = Arc::new(Mutex::new(HashMap::new()));
    let next_id = Arc::new(AtomicU64::new(1));
    let stop = host_services.stop_flag.clone();

    // ── open ──
    {
        let transport = transport.clone();
        let bus = bus.clone();
        let sessions = sessions.clone();
        let stop = stop.clone();
        let next_id = next_id.clone();
        shell.set(
            "open",
            lua.create_function(move |lua, opts: Table| {
                let port: String = opts.get("port")?;
                let port = transport.canonical_open_port_name(&port).unwrap_or(port);
                let baud_rate: u32 = opts.get("baud_rate").unwrap_or(115_200);
                let user: Option<String> = opts.get("user")?;
                let password: Option<String> = opts.get("password")?;
                if let Some(user) = user.as_deref()
                    && (user.contains('\n') || user.contains('\r'))
                {
                    return Err(mlua::Error::RuntimeError("用户名不能包含换行".to_owned()));
                }
                if let Some(password) = password.as_deref()
                    && (password.contains('\n') || password.contains('\r'))
                {
                    return Err(mlua::Error::RuntimeError("密码不能包含换行".to_owned()));
                }
                let login_timeout = opts
                    .get::<Option<u64>>("login_timeout_ms")?
                    .map(Duration::from_millis)
                    .unwrap_or(Duration::from_millis(DEFAULT_LOGIN_TIMEOUT_MS));

                let session = open_session(
                    &transport,
                    &bus,
                    &stop,
                    OpenRequest {
                        port: &port,
                        baud_rate,
                        user: user.as_deref(),
                        password: password.as_deref(),
                        login_timeout,
                    },
                )
                .map_err(mlua::Error::RuntimeError)?;

                let id = format!("shell-{}", next_id.fetch_add(1, Ordering::Relaxed));
                let prompt = session.prompt.clone();
                sessions
                    .lock()
                    .expect("shell session map poisoned")
                    .insert(id.clone(), session);
                json_to_lua_value(
                    lua,
                    &json!({
                        "id": id,
                        "port": port,
                        "prompt": prompt,
                    }),
                )
            })?,
        )?;
    }

    // ── exec ──
    {
        let transport = transport.clone();
        let bus = bus.clone();
        let sessions = sessions.clone();
        let stop = stop.clone();
        let next_id = next_id.clone();
        shell.set(
            "exec",
            lua.create_function(
                move |lua, (id, command, timeout_ms): (String, String, Option<u64>)| {
                    let port = session_port(&sessions, &id).map_err(mlua::Error::RuntimeError)?;
                    let timeout =
                        Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_EXEC_TIMEOUT_MS));
                    let sentinel = format!(
                        "__HW_DONE_{}_{}__",
                        tool_core::now_timestamp_ms(),
                        next_id.fetch_add(1, Ordering::Relaxed)
                    );
                    let output =
                        run_command(&transport, &bus, &stop, &port, &command, timeout, &sentinel)
                            .map_err(mlua::Error::RuntimeError)?;
                    json_to_lua_value(
                        lua,
                        &json!({
                            "output": output.output,
                            "exit_code": output.exit_code,
                            "elapsed_ms": output.elapsed_ms,
                        }),
                    )
                },
            )?,
        )?;
    }

    // ── read_file ──
    {
        let transport = transport.clone();
        let bus = bus.clone();
        let sessions = sessions.clone();
        let stop = stop.clone();
        shell.set(
            "read_file",
            lua.create_function(
                move |lua,
                      (id, path, max_bytes, timeout_ms, tail): (
                    String,
                    String,
                    Option<u64>,
                    Option<u64>,
                    Option<bool>,
                )| {
                    let port = session_port(&sessions, &id).map_err(mlua::Error::RuntimeError)?;
                    let limit = max_bytes.unwrap_or(DEFAULT_READ_LIMIT) as usize;
                    let tail = tail.unwrap_or(false);
                    let timeout =
                        Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_EXEC_TIMEOUT_MS * 2));
                    let file = shell_read_file(
                        ShellIo {
                            transport: &transport,
                            bus: &bus,
                            stop: &stop,
                            port: &port,
                        },
                        &path,
                        limit,
                        tail,
                        timeout,
                    )
                    .map_err(mlua::Error::RuntimeError)?;
                    json_to_lua_value(
                        lua,
                        &json!({
                            "text": file.text,
                            "bytes": file.bytes,
                            "size": file.size,
                            "truncated": file.truncated,
                        }),
                    )
                },
            )?,
        )?;
    }

    // ── write_file ──
    {
        let transport = transport.clone();
        let bus = bus.clone();
        let sessions = sessions.clone();
        let stop = stop.clone();
        shell.set(
            "write_file",
            lua.create_function(
                move |lua, (id, path, content, timeout_ms): (String, String, String, Option<u64>)| {
                    let port = session_port(&sessions, &id).map_err(mlua::Error::RuntimeError)?;
                    let timeout = Duration::from_millis(timeout_ms.unwrap_or(60_000));
                    shell_write_file(
                        ShellIo {
                            transport: &transport,
                            bus: &bus,
                            stop: &stop,
                            port: &port,
                        },
                        &path,
                        content.as_bytes(),
                        timeout,
                    )
                    .map_err(mlua::Error::RuntimeError)?;
                    json_to_lua_value(
                        lua,
                        &json!({
                            "ok": true,
                            "bytes": content.len(),
                        }),
                    )
                },
            )?,
        )?;
    }

    // ── list_dir ──
    {
        let transport = transport.clone();
        let bus = bus.clone();
        let sessions = sessions.clone();
        let stop = stop.clone();
        shell.set(
            "list_dir",
            lua.create_function(
                move |lua, (id, path, timeout_ms): (String, String, Option<u64>)| {
                    let port = session_port(&sessions, &id).map_err(mlua::Error::RuntimeError)?;
                    let timeout =
                        Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_EXEC_TIMEOUT_MS));
                    let entries = shell_list_dir(
                        ShellIo {
                            transport: &transport,
                            bus: &bus,
                            stop: &stop,
                            port: &port,
                        },
                        &path,
                        timeout,
                    )
                    .map_err(mlua::Error::RuntimeError)?;
                    let entries: Vec<serde_json::Value> = entries
                        .into_iter()
                        .map(|entry| {
                            json!({
                                "name": entry.name,
                                "dir": entry.dir,
                                "size": entry.size,
                                "mtime": 0,
                                "modified": entry.modified,
                            })
                        })
                        .collect();
                    json_to_lua_value(
                        lua,
                        &json!({
                            "path": path,
                            "entries": entries,
                        }),
                    )
                },
            )?,
        )?;
    }

    // ── close / close_all ──
    {
        let transport = transport.clone();
        let sessions = sessions.clone();
        shell.set(
            "close",
            lua.create_function(move |_lua, id: String| {
                let session = sessions
                    .lock()
                    .expect("shell session map poisoned")
                    .remove(&id);
                if let Some(session) = session
                    && session.opened_by_us
                {
                    transport.close_port(&session.port);
                }
                Ok(())
            })?,
        )?;
    }
    {
        let transport = transport.clone();
        let sessions = sessions.clone();
        shell.set(
            "close_all",
            lua.create_function(move |_lua, ()| {
                let drained: Vec<ShellSession> = sessions
                    .lock()
                    .expect("shell session map poisoned")
                    .drain()
                    .map(|(_, session)| session)
                    .collect();
                for session in drained {
                    if session.opened_by_us {
                        transport.close_port(&session.port);
                    }
                }
                Ok(())
            })?,
        )?;
    }

    Ok(shell)
}

#[cfg(test)]
mod tests {
    use super::*;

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
