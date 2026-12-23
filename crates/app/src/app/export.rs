//! 终端与日志导出格式（TXT / CSV / JSON）。

use std::path::PathBuf;

use serde_json::Value;
use tool_core::Direction;

use crate::WorkbenchApp;
use crate::app::helpers::{
    format_raw_visible, format_terminal_text, level_label, strip_terminal_line_ending,
};
use crate::app::types::TerminalMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Txt,
    Csv,
    Json,
}

impl ExportFormat {
    pub const ALL: [Self; 3] = [Self::Txt, Self::Csv, Self::Json];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Txt => "TXT",
            Self::Csv => "CSV",
            Self::Json => "JSON",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

pub struct TerminalExportRow {
    pub time: String,
    pub port: String,
    pub direction: &'static str,
    pub text: String,
    pub hex: String,
}

pub struct LogExportRow {
    pub time: String,
    pub level: &'static str,
    pub source: String,
    pub message: String,
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

fn terminal_content(row: &TerminalExportRow, mode: TerminalMode) -> String {
    match mode {
        TerminalMode::Hex => row.hex.clone(),
        TerminalMode::Raw => format_raw_visible(&row.text),
        TerminalMode::Text => format_terminal_text(strip_terminal_line_ending(&row.text)),
    }
}

pub fn export_terminal(
    rows: &[TerminalExportRow],
    format: ExportFormat,
    mode: TerminalMode,
) -> String {
    let key = mode.column_name();
    match format {
        ExportFormat::Txt => {
            let mut out = String::new();
            for row in rows {
                out.push_str(&terminal_content(row, mode));
                out.push('\n');
            }
            out
        }
        ExportFormat::Csv => {
            let mut out = format!("time,port,direction,{key}\n");
            for row in rows {
                let content = terminal_content(row, mode);
                out.push_str(
                    &[
                        csv_cell(&row.time),
                        csv_cell(&row.port),
                        csv_cell(row.direction),
                        csv_cell(&content),
                    ]
                    .join(","),
                );
                out.push('\n');
            }
            out
        }
        ExportFormat::Json => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                let content = terminal_content(row, mode);
                let mut object = serde_json::Map::new();
                object.insert("time".into(), Value::String(row.time.clone()));
                object.insert("port".into(), Value::String(row.port.clone()));
                object.insert("direction".into(), Value::String(row.direction.to_owned()));
                object.insert(key.into(), Value::String(content));
                items.push(Value::Object(object));
            }
            serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_owned())
        }
    }
}

pub fn export_logs(rows: &[LogExportRow], format: ExportFormat) -> String {
    match format {
        ExportFormat::Txt => {
            let mut out = String::new();
            for row in rows {
                out.push_str(&format!(
                    "{} {:<5} {:<18} {}\n",
                    row.time, row.level, row.source, row.message
                ));
            }
            out
        }
        ExportFormat::Csv => {
            let mut out = String::from("time,level,source,message\n");
            for row in rows {
                out.push_str(
                    &[
                        csv_cell(&row.time),
                        csv_cell(row.level),
                        csv_cell(&row.source),
                        csv_cell(&row.message),
                    ]
                    .join(","),
                );
                out.push('\n');
            }
            out
        }
        ExportFormat::Json => {
            let items: Vec<Value> = rows
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "time": row.time,
                        "level": row.level,
                        "source": row.source,
                        "message": row.message,
                    })
                })
                .collect();
            serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_owned())
        }
    }
}

/// 打开「另存为」对话框并确保文件扩展名与所选格式一致。
pub fn pick_export_path(
    title_prefix: &str,
    name_prefix: &str,
    format: ExportFormat,
) -> Option<PathBuf> {
    let default_name = format!(
        "{name_prefix}-{}.{}",
        tool_core::now_timestamp_ms(),
        format.extension()
    );
    let mut path = rfd::FileDialog::new()
        .set_title(format!("{title_prefix} {}", format.label()))
        .add_filter(format.label(), &[format.extension()])
        .set_file_name(default_name)
        .save_file()?;
    if !path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(format.extension()))
    {
        path.set_extension(format.extension());
    }
    Some(path)
}

impl WorkbenchApp {
    pub(crate) fn spawn_export(
        &self,
        title: &'static str,
        name_prefix: &'static str,
        format: ExportFormat,
        content: String,
        count: usize,
    ) {
        let tx = self.export_tx.clone();
        let wake = self.wake.hook();
        std::thread::spawn(move || {
            let Some(path) = pick_export_path(title, name_prefix, format) else {
                let _ = tx.send(Ok("已取消导出".to_owned()));
                wake();
                return;
            };
            let result = match std::fs::write(&path, content) {
                Ok(()) => Ok(format!("已导出 {count} 条到 {}", path.display())),
                Err(error) => Err(format!("导出失败：{error}")),
            };
            let _ = tx.send(result);
            wake();
        });
    }

    pub(crate) fn export_terminal(&mut self, format: ExportFormat) {
        let rows: Vec<TerminalExportRow> = self
            .terminal
            .visible
            .iter()
            .filter_map(|index| self.terminal.rows.get(*index))
            .map(|row| TerminalExportRow {
                time: row.timestamp.clone(),
                port: row.port.clone(),
                direction: match row.direction {
                    Direction::Rx => "RX",
                    Direction::Tx => "TX",
                    Direction::Internal => "SYS",
                },
                text: row.text.clone(),
                hex: row.hex.clone(),
            })
            .collect();
        let content = export_terminal(&rows, format, self.terminal.view_mode);
        self.spawn_export(
            "导出接收数据为",
            "serial-export",
            format,
            content,
            rows.len(),
        );
        self.status_message = "正在选择导出位置…".to_owned();
    }

    pub(crate) fn export_logs(&mut self, format: ExportFormat) {
        let rows: Vec<LogExportRow> = self
            .logs
            .visible
            .iter()
            .filter_map(|index| self.logs.rows.get(*index))
            .map(|row| LogExportRow {
                time: row.timestamp.clone(),
                level: level_label(row.level),
                source: row.source.clone(),
                message: row.message.clone(),
            })
            .collect();
        let content = export_logs(&rows, format);
        self.spawn_export("导出日志为", "log-export", format, content, rows.len());
        self.status_message = "正在选择导出位置…".to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal_rows() -> Vec<TerminalExportRow> {
        vec![
            TerminalExportRow {
                time: "10:00:00.001".into(),
                port: "COM2".into(),
                direction: "RX",
                text: "hello".into(),
                hex: "68 65 6C 6C 6F".into(),
            },
            TerminalExportRow {
                time: "10:00:01.000".into(),
                port: "COM2".into(),
                direction: "TX",
                text: "a,b".into(),
                hex: "61 2C 62".into(),
            },
        ]
    }

    #[test]
    fn terminal_txt_and_hex_selection() {
        let rows = terminal_rows();
        assert_eq!(
            export_terminal(&rows, ExportFormat::Txt, TerminalMode::Text),
            "hello\na,b\n"
        );
        assert_eq!(
            export_terminal(&rows, ExportFormat::Txt, TerminalMode::Hex),
            "68 65 6C 6C 6F\n61 2C 62\n"
        );
    }

    #[test]
    fn terminal_csv_quotes_and_json_key_follow_mode() {
        let rows = terminal_rows();
        let csv = export_terminal(&rows, ExportFormat::Csv, TerminalMode::Text);
        assert_eq!(
            csv,
            "time,port,direction,text\n\"10:00:00.001\",\"COM2\",\"RX\",\"hello\"\n\"10:00:01.000\",\"COM2\",\"TX\",\"a,b\"\n"
        );
        let json = export_terminal(&rows, ExportFormat::Json, TerminalMode::Hex);
        let parsed: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed[0]["hex"], "68 65 6C 6C 6F");
        assert!(parsed[0].get("text").is_none());
    }

    #[test]
    fn logs_export_formats() {
        let rows = vec![LogExportRow {
            time: "10:00:00.001".into(),
            level: "INFO",
            source: "transport.serial".into(),
            message: "opened, \"COM2\"".into(),
        }];
        assert_eq!(
            export_logs(&rows, ExportFormat::Txt),
            "10:00:00.001 INFO  transport.serial   opened, \"COM2\"\n"
        );
        assert_eq!(
            export_logs(&rows, ExportFormat::Csv),
            "time,level,source,message\n\"10:00:00.001\",\"INFO\",\"transport.serial\",\"opened, \"\"COM2\"\"\"\n"
        );
        let parsed: Value = serde_json::from_str(&export_logs(&rows, ExportFormat::Json)).unwrap();
        assert_eq!(parsed[0]["message"], "opened, \"COM2\"");
    }
}
