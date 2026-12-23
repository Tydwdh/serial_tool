//! 文件 logger：GUI 进程无控制台，诊断行写入 data 目录的 `logs/workbench.log`。
//! 单文件 4 MiB 轮转，环境变量 `HARDWARE_WORKBENCH_LOG` 控制级别。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Local};
use log::{Level, LevelFilter, Log, Metadata, Record};

const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;
const LEVEL_ENV: &str = "HARDWARE_WORKBENCH_LOG";
const LOG_FILE_NAME: &str = "workbench.log";

pub(crate) fn install() {
    let level = configured_level(std::env::var(LEVEL_ENV).ok().as_deref());
    let Some(path) = pick_path() else {
        eprintln!("log: 找不到可写的日志目录，诊断行将被丢弃");
        return;
    };
    let Some(logger) = FileLogger::open(&path, MAX_LOG_BYTES) else {
        return;
    };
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

fn pick_path() -> Option<PathBuf> {
    candidate_dirs()
        .into_iter()
        .map(|dir| dir.join(LOG_FILE_NAME))
        .find(|path| probe_writable(path))
}

fn probe_writable(path: &Path) -> bool {
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .is_ok()
}

fn configured_level(value: Option<&str>) -> LevelFilter {
    value.and_then(parse_level).unwrap_or(LevelFilter::Info)
}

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

fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![crate::config::app_data_dir().join("logs")];
    if let Some(config) = dirs_next::config_dir() {
        dirs.push(config.join("HardwareWorkbench").join("logs"));
    }
    dirs.push(std::env::temp_dir().join("HardwareWorkbench").join("logs"));
    dirs
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(LOG_FILE_NAME);
    path.with_file_name(format!("{name}.1"))
}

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
    file: Option<File>,
    written: u64,
}

impl FileLogger {
    fn open(path: &Path, max_bytes: u64) -> Option<Self> {
        let parent = path.parent()?;
        std::fs::create_dir_all(parent).ok()?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        let written = file.metadata().ok()?.len();
        Some(Self {
            state: Mutex::new(LogFile {
                path: path.to_path_buf(),
                file: Some(file),
                written,
            }),
            max_bytes,
        })
    }

    fn write_line(&self, line: &str) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bytes = line.len() as u64;
        if state.written + bytes > self.max_bytes {
            rotate(&mut state);
        }
        if let Some(file) = state.file.as_mut()
            && file.write_all(line.as_bytes()).is_ok()
        {
            state.written += bytes;
        }
    }
}

fn rotate(state: &mut LogFile) {
    state.file = None;
    let backup = backup_path(&state.path);
    if std::fs::rename(&state.path, &backup).is_err() {
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::rename(&state.path, &backup);
    }
    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(&state.path)
    {
        Ok(file) => {
            state.file = Some(file);
            state.written = 0;
        }
        Err(_) => state.written = 0,
    }
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_record(
            Local::now(),
            record.level(),
            record.target(),
            &record.args().to_string(),
        );
        self.write_line(&line);
    }

    fn flush(&self) {}
}
