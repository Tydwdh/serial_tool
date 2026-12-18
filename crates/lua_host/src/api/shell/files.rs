use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use tool_databus::DataBus;
use tool_transport::TransportManager;

use super::MAX_WRITE_BYTES;
use super::protocol::{
    decode_hex_lines, run_command, sh_quote, truncated_text, validate_path,
};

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

pub(super) struct ShellIo<'a> {
    pub(super) transport: &'a TransportManager,
    pub(super) bus: &'a DataBus,
    pub(super) stop: &'a Option<Arc<AtomicBool>>,
    pub(super) port: &'a str,
}

pub(super) fn shell_read_file(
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

pub(super) fn shell_write_file(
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

pub(super) fn shell_list_dir(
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
