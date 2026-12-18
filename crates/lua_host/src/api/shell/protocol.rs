use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_transport::{SerialConfig, TransportManager, serial_topics};

use super::{MAX_BANNER_BYTES, MAX_OUTPUT_BYTES, MAX_RAW_BYTES, ShellSession};

/// 读侧累积器：既保留完整文本（用于匹配不带换行的 `login:`），也拆出完整行
/// （用于哨兵匹配）。
#[derive(Debug, Default)]
pub(super) struct RxAccumulator {
    raw: String,
    lines: VecDeque<String>,
    text: String,
}

impl RxAccumulator {
    pub(super) fn feed(&mut self, chunk: &str) {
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

    pub(super) fn clear(&mut self) {
        self.raw.clear();
        self.lines.clear();
        self.text.clear();
    }

    pub(super) fn clean_text(&self) -> String {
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
pub(super) fn strip_ansi(input: &str) -> String {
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

pub(super) fn has_shell_prompt(text: &str) -> bool {
    let line = last_nonempty_line(text).trim_end();
    line.ends_with('#') || line.ends_with('$')
}

pub(super) fn truncated_text(text: &str, limit: usize) -> String {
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

pub(super) fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) fn validate_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("路径为空".to_owned());
    }
    if path.contains('\n') || path.contains('\r') || path.contains('\0') {
        return Err("路径不能包含换行或 NUL".to_owned());
    }
    Ok(())
}

pub(super) fn decode_hex_lines(lines: &[String]) -> Result<Vec<u8>, String> {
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

fn send_console(transport: &TransportManager, port: &str, text: &str) -> Result<(), String> {
    transport
        .send_text_to(port, text)
        .map_err(|error| tool_transport::translate_error(&error))
}

fn command_payload(command: &str, sentinel: &str) -> String {
    let mut payload = String::new();
    if !command.is_empty() {
        payload.push_str(command);
        payload.push('\n');
    }
    payload.push_str(&format!("echo {sentinel}$?\n"));
    payload
}

#[derive(Default)]
struct CommandCapture {
    outputs: Vec<String>,
    exit_code: Option<i32>,
    output_bytes: usize,
    found: bool,
    overflow: bool,
}

enum CommandLineOutcome {
    Continue,
    Complete,
    Overflow,
}

fn absorb_command_line(
    line: String,
    sentinel: &str,
    echo_marker: &str,
    capture: &mut CommandCapture,
) -> CommandLineOutcome {
    if line.contains(echo_marker) {
        return CommandLineOutcome::Continue;
    }
    if let Some(pos) = line.find(sentinel) {
        let rest = line[pos + sentinel.len()..].trim();
        // 控制台会回显 `echo <sentinel>$?`；如果回显被终端的宽度/缓冲区
        // 切成了半行，它仍包含 `$?`，不能当成命令结果。
        if rest.contains("$?") {
            return CommandLineOutcome::Continue;
        }
        let code = rest
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<i32>().ok());
        return match code {
            Some(_) => {
                capture.exit_code = code;
                CommandLineOutcome::Complete
            }
            None => CommandLineOutcome::Continue,
        };
    }
    capture.output_bytes += line.len() + 1;
    if capture.output_bytes > MAX_OUTPUT_BYTES {
        return CommandLineOutcome::Overflow;
    }
    capture.outputs.push(line);
    CommandLineOutcome::Continue
}

fn pump_command_output(
    subscription: &Subscription,
    port: &str,
    stop: &Option<Arc<AtomicBool>>,
    deadline: Instant,
    acc: &mut RxAccumulator,
    sentinel: &str,
) -> (bool, CommandCapture) {
    let echo_marker = format!("echo {sentinel}");
    let mut capture = CommandCapture::default();
    let matched = pump(subscription, port, stop, deadline, acc, |acc| {
        while let Some(line) = acc.lines.pop_front() {
            match absorb_command_line(line, sentinel, &echo_marker, &mut capture) {
                CommandLineOutcome::Continue => {}
                CommandLineOutcome::Complete => {
                    capture.found = true;
                    return true;
                }
                CommandLineOutcome::Overflow => {
                    capture.overflow = true;
                    return true;
                }
            }
        }
        false
    });
    (matched, capture)
}

pub(super) fn run_command(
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
    let command = command.trim_end_matches(['\n', '\r']);
    let payload = command_payload(command, sentinel);
    send_console(transport, port, &payload)?;

    let start = Instant::now();
    let deadline = start + timeout;
    let mut acc = RxAccumulator::default();
    let (matched, capture) =
        pump_command_output(&subscription, port, stop, deadline, &mut acc, sentinel);

    if capture.overflow {
        return Err(format!("命令输出超过 {} 字节，已中止", MAX_OUTPUT_BYTES));
    }
    if matched && capture.found {
        // 吃掉命令结束后 shell 打出的下一个提示符，避免它和下一条命令的
        // 回显粘在同一行（`... # ls ...`），污染下一次解析。
        let drain_deadline = Instant::now() + Duration::from_millis(50);
        let _ = pump(&subscription, port, stop, drain_deadline, &mut acc, |acc| {
            has_shell_prompt(&acc.clean_text())
        });
    }
    let CommandCapture {
        mut outputs,
        exit_code,
        found,
        ..
    } = capture;
    if !matched || !found {
        // 超时后命令可能还占着控制台（例如 cat 等待输入）。发一个 Ctrl+C 尽力把
        // 提示符要回来；失败也不改变本函数的错误结果。
        let _ = send_console(transport, port, "\u{3}");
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

pub(super) struct OpenRequest<'a> {
    pub(super) port: &'a str,
    pub(super) baud_rate: u32,
    pub(super) user: Option<&'a str>,
    pub(super) password: Option<&'a str>,
    pub(super) login_timeout: Duration,
}

pub(super) fn open_session(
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

pub(super) fn login_rejected(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("login incorrect")
        || lower.contains("login failed")
        || lower.contains("authentication failure")
}

enum LoginStage {
    Login,
    Password,
}

fn detect_login_stage(acc: &mut RxAccumulator, stage: &mut Option<LoginStage>) -> bool {
    let text = acc.clean_text();
    let lower = text.to_lowercase();
    if lower.contains("login:") || lower.contains("username:") {
        *stage = Some(LoginStage::Login);
        return true;
    }
    if lower.contains("password:") {
        *stage = Some(LoginStage::Password);
        return true;
    }
    has_shell_prompt(&text)
}

enum PasswordOutcome {
    Rejected,
    Prompt,
    Timeout,
}

fn wait_after_password(
    subscription: &Subscription,
    port: &str,
    stop: &Option<Arc<AtomicBool>>,
    acc: &mut RxAccumulator,
    login_timeout: Duration,
) -> PasswordOutcome {
    let deadline = Instant::now() + login_timeout;
    let mut rejected = false;
    let matched = pump(subscription, port, stop, deadline, acc, |acc| {
        let text = acc.clean_text();
        if login_rejected(&text) {
            rejected = true;
            return true;
        }
        has_shell_prompt(&text)
    });
    if rejected {
        PasswordOutcome::Rejected
    } else if matched {
        PasswordOutcome::Prompt
    } else {
        PasswordOutcome::Timeout
    }
}

fn login_password_direct(
    transport: &TransportManager,
    subscription: &Subscription,
    port: &str,
    stop: &Option<Arc<AtomicBool>>,
    acc: &mut RxAccumulator,
    request: &OpenRequest<'_>,
) -> Result<(), String> {
    let password = request
        .password
        .ok_or_else(|| "控制台要求密码，但未提供 password".to_owned())?;
    send_console(transport, port, &format!("{password}\n"))?;
    match wait_after_password(subscription, port, stop, acc, request.login_timeout) {
        PasswordOutcome::Rejected => Err(format!(
            "登录失败：控制台返回 Login incorrect（用户名或密码错误，{port}）。"
        )),
        PasswordOutcome::Timeout => {
            Err(format!("密码已发送，但未等到 shell 提示符（{port}）。"))
        }
        PasswordOutcome::Prompt => {
            acc.clear();
            Ok(())
        }
    }
}

fn login_with_username(
    transport: &TransportManager,
    subscription: &Subscription,
    port: &str,
    stop: &Option<Arc<AtomicBool>>,
    acc: &mut RxAccumulator,
    request: &OpenRequest<'_>,
) -> Result<(), String> {
    let user = request.user.unwrap_or("root");
    send_console(transport, port, &format!("{user}\n"))?;
    let deadline = Instant::now() + request.login_timeout;
    if !pump(subscription, port, stop, deadline, acc, |acc| {
        acc.clean_text().to_lowercase().contains("password:")
    }) {
        return Err(format!("已发送用户名，但未等到 Password 提示（{port}）。"));
    }
    acc.clear();
    let password = request
        .password
        .ok_or_else(|| "控制台要求密码，但未提供 password".to_owned())?;
    send_console(transport, port, &format!("{password}\n"))?;
    match wait_after_password(subscription, port, stop, acc, request.login_timeout) {
        PasswordOutcome::Rejected => Err(format!(
            "登录失败：控制台返回 Login incorrect（用户名或密码错误，{port}）。"
        )),
        PasswordOutcome::Timeout => Err(format!(
            "用户名/密码已发送，但未等到 shell 提示符（{port}）。"
        )),
        PasswordOutcome::Prompt => {
            acc.clear();
            Ok(())
        }
    }
}

fn probe_shell_prompt(
    transport: &TransportManager,
    subscription: &Subscription,
    port: &str,
    stop: &Option<Arc<AtomicBool>>,
    acc: &mut RxAccumulator,
    request: &OpenRequest<'_>,
) -> Result<String, String> {
    // 登录成功后必须再发一条无副作用命令确认 shell 真的在执行，而不是把登录横幅
    // 里恰好以 #/$ 结尾的一行当成提示符。
    let deadline = Instant::now() + request.login_timeout;
    let sentinel = format!("__HW_SHELL_READY_{}__", tool_core::now_timestamp_ms());
    send_console(transport, port, &format!("echo {sentinel}\n"))?;
    let mut ready = false;
    pump(subscription, port, stop, deadline, acc, |acc| {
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
    let _ = pump(subscription, port, stop, prompt_deadline, acc, |acc| {
        has_shell_prompt(&acc.clean_text())
    });
    Ok(last_nonempty_line(&acc.clean_text()).trim_end().to_owned())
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

    send_console(transport, port, "\n")?;

    let mut stage = None;
    let deadline = Instant::now() + login_timeout;
    let matched = pump(&subscription, port, stop, deadline, &mut acc, |acc| {
        detect_login_stage(acc, &mut stage)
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

    match stage {
        Some(LoginStage::Password) => {
            login_password_direct(transport, &subscription, port, stop, &mut acc, request)?;
        }
        Some(LoginStage::Login) => {
            login_with_username(transport, &subscription, port, stop, &mut acc, request)?;
        }
        None => {}
    }

    let prompt = probe_shell_prompt(transport, &subscription, port, stop, &mut acc, request)?;
    Ok((prompt, banner))
}
