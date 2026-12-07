//! 最小文件 logger：给 `log` 宏一个可落盘的 sink。
//!
//! 桌面端在 Windows 上是 GUI 子系统，没有控制台；此前 `log::info!` 这类诊断
//! 调用（含 `perf.rs` 每 5 秒一条的运行时诊断行）没有安装 logger，全部被丢弃。
//! 本模块在 `main` 启动时安装一个按大小轮转的文件 logger：
//!
//! - 路径：用户数据目录的 `logs/workbench.log`；目录不可写时依次回退到系统
//!   配置目录与临时目录。
//! - 轮转：单文件上限 4 MiB，超过后把旧文件改名为 `workbench.log.1`，只保留
//!   一份备份。
//! - 级别：环境变量 `HARDWARE_WORKBENCH_LOG`（`off`/`error`/`warn`/`info`/
//!   `debug`/`trace`，也接受 `0`–`5`），默认 `info`；非法值回退默认值。
//!
//! 写日志失败不会 panic，也不会向上传播：logger 是诊断设施，不能成为新的
//! 崩溃源。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Local};
use log::{Level, LevelFilter, Log, Metadata, Record};

/// 单个日志文件的大小上限。超过后轮转为 `<name>.1`，只保留一份备份。
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
/// 控制日志级别的环境变量。
const LEVEL_ENV: &str = "HARDWARE_WORKBENCH_LOG";
/// 文件与备份的基名。
const LOG_FILE_NAME: &str = "workbench.log";
const DEFAULT_LEVEL: LevelFilter = LevelFilter::Info;

/// 在进程启动时安装文件 logger。重复调用时第二次及以后静默返回。
pub(crate) fn install() {
    let level = configured_level(std::env::var(LEVEL_ENV).ok().as_deref());
    let Some(logger) = open_default() else {
        eprintln!("log: 找不到可写的日志目录，诊断行将被丢弃");
        return;
    };
    let path = logger.path();
    if log::set_boxed_logger(Box::new(logger)).is_err() {
        return;
    }
    log::set_max_level(level);
    log::info!(
        "hardware-workbench {} 启动，日志写入 {}",
        env!("CARGO_PKG_VERSION"),
        path.display()
    );
}

/// 解析 `HARDWARE_WORKBENCH_LOG`；缺失或非法时回退到 `info`。
fn configured_level(value: Option<&str>) -> LevelFilter {
    value.and_then(parse_level).unwrap_or(DEFAULT_LEVEL)
}

/// 只接受明确写出的级别名/数字，避免拼写错误静默改变日志量。
fn parse_level(value: &str) -> Option<LevelFilter> {
    match value.trim().to_ascii_lowercase().as_str() {
        "off" | "0" => Some(LevelFilter::Off),
        "error" | "1" => Some(LevelFilter::Error),
        "warn" | "warning" | "2" => Some(LevelFilter::Warn),
        "info" | "3" => Some(LevelFilter::Info),
        "debug" | "4" => Some(LevelFilter::Debug),
        "trace" | "5" => Some(LevelFilter::Trace),
        _ => None,
    }
}

/// 按优先级尝试候选目录，返回第一个能真正打开日志文件的 logger。
fn open_default() -> Option<FileLogger> {
    log_directories()
        .into_iter()
        .find_map(|dir| FileLogger::open(&dir.join(LOG_FILE_NAME), MAX_LOG_BYTES).ok())
}

/// 日志目录候选：用户数据目录 → 系统配置目录 → 临时目录。
fn log_directories() -> Vec<PathBuf> {
    let mut candidates = vec![crate::bootstrap::user_data_dir().join("logs")];
    if let Some(config_dir) = dirs_next::config_dir() {
        candidates.push(config_dir.join("HardwareWorkbench").join("logs"));
    }
    candidates.push(std::env::temp_dir().join("HardwareWorkbench").join("logs"));
    candidates
}

/// 轮转后的备份路径：`workbench.log` → `workbench.log.1`。
fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(LOG_FILE_NAME);
    path.with_file_name(format!("{name}.1"))
}

/// 一行日志的稳定形状：本地时间、级别、目标、消息。
///
/// 多行消息（插件错误串偶尔带换行）逐行缩进，保证“一条记录一行开头”，
/// 便于用 grep 按时间/级别筛选。
fn format_record(now: DateTime<Local>, level: Level, target: &str, message: &str) -> String {
    let timestamp = now.format("%Y-%m-%d %H:%M:%S%.3f");
    let message = message.replace('\n', "\n    ");
    format!("{timestamp} [{level:<5}] {target}: {message}\n")
}

struct FileLogger {
    state: Mutex<LogFile>,
    max_bytes: u64,
}

struct LogFile {
    path: PathBuf,
    /// `None` 只在轮转过程中短暂出现；写入侧把缺失句柄视为 no-op。
    file: Option<File>,
    written: u64,
}

impl FileLogger {
    fn open(path: &Path, max_bytes: u64) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let written = file.metadata()?.len();
        Ok(Self {
            state: Mutex::new(LogFile {
                path: path.to_path_buf(),
                file: Some(file),
                written,
            }),
            max_bytes,
        })
    }

    fn path(&self) -> PathBuf {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.path.clone()
    }
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        // `log` 宏在调用前已经按 `max_level` 过滤；这里不再重复判定，否则
        // 直接调用 `Log::log` 的测试与嵌入式用法会被全局默认的 `Off` 静默吞掉。
        let line = format_record(
            Local::now(),
            record.level(),
            record.target(),
            &record.args().to_string(),
        );
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bytes = line.as_bytes();
        // 空文件不轮转：一行超过上限时仍写进空文件，避免无限轮转。
        if state.written > 0
            && state.written + bytes.len() as u64 > self.max_bytes
            && let Err(error) = state.rotate()
        {
            eprintln!("log: 轮转日志失败：{error}");
        }
        let _ = state.write(bytes);
    }

    fn flush(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(file) = state.file.as_mut() {
            let _ = file.flush();
        }
    }
}

impl LogFile {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        file.write_all(bytes)?;
        file.flush()?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn rotate(&mut self) -> std::io::Result<()> {
        // Windows 不允许重命名仍被打开的句柄，先关掉再改名。
        self.file = None;
        let backup = backup_path(&self.path);
        let _ = std::fs::remove_file(&backup);
        let renamed = if self.path.exists() {
            std::fs::rename(&self.path, &backup)
        } else {
            Ok(())
        };
        // 无论改名是否成功都重新打开原路径：失败时继续追加旧文件，
        // 而不是让 logger 永久静默。
        let reopened = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|file| {
                let len = file.metadata()?.len();
                Ok((file, len))
            });
        match reopened {
            Ok((file, len)) => {
                self.file = Some(file);
                self.written = len;
            }
            Err(error) => return Err(error),
        }
        renamed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn fixed_time() -> DateTime<Local> {
        chrono::Utc
            .timestamp_opt(1_700_000_000, 0)
            .single()
            .expect("构造固定时间")
            .with_timezone(&Local)
    }

    #[test]
    fn level_env_is_case_insensitive_and_falls_back_to_info() {
        assert_eq!(configured_level(None), LevelFilter::Info);
        assert_eq!(configured_level(Some("DEBUG")), LevelFilter::Debug);
        assert_eq!(configured_level(Some(" warn ")), LevelFilter::Warn);
        assert_eq!(configured_level(Some("trace")), LevelFilter::Trace);
        assert_eq!(configured_level(Some("4")), LevelFilter::Debug);
        assert_eq!(
            configured_level(Some("verbose")),
            LevelFilter::Info,
            "无法识别的级别不能静默放大量级"
        );
    }

    #[test]
    fn record_shape_keeps_one_leading_line_per_entry() {
        let line = format_record(
            fixed_time(),
            Level::Warn,
            "tool_transport",
            "第一行\n第二行",
        );
        assert!(line.contains("[WARN ]"), "{line}");
        assert!(line.contains("tool_transport: 第一行"), "{line}");
        assert!(
            line.contains("\n    第二行\n"),
            "续行必须缩进且不产生第二个条目开头：{line:?}"
        );
        assert_eq!(
            line.matches('\n').count(),
            2,
            "一条记录只应有一个结尾换行: {line:?}"
        );
    }

    #[test]
    fn rotation_keeps_exactly_one_backup() {
        let dir = tempfile::tempdir().expect("创建临时目录");
        let path = dir.path().join(LOG_FILE_NAME);
        let logger = FileLogger::open(&path, 120).expect("打开日志文件");
        for index in 0..20 {
            log::Log::log(
                &logger,
                &Record::builder()
                    .args(format_args!("rotation probe {index}"))
                    .level(Level::Info)
                    .target("logging-test")
                    .build(),
            );
        }
        log::Log::flush(&logger);

        let backup = backup_path(&path);
        assert!(path.exists(), "当前日志文件必须存在");
        assert!(backup.exists(), "超过上限后必须产生 .1 备份");
        let current = std::fs::read_to_string(&path).expect("读取当前日志");
        let previous = std::fs::read_to_string(&backup).expect("读取备份日志");
        assert!(
            current.len() as u64 <= 120 + 80,
            "轮转后当前文件不应继续无界增长：{} 字节",
            current.len()
        );
        assert!(!previous.is_empty(), "备份必须保留轮转前的记录");
        assert!(
            current.contains("rotation probe 19"),
            "最新记录应落在当前文件"
        );
    }
}
