//! File export: the single worker entry point for writing exported content.
//!
//! Presentation prepares owned snapshots, the workbench worker renders and
//! writes, so no large file IO happens in an egui callback.

use tool_platform::storage::{FileBlob, FileHandle, native::NativeFileService};

use super::{Workbench, pending};
use crate::command::CommandOutcome;
use crate::error::AppError;
use crate::task::TaskResult;

impl Workbench {
    /// 供 Presentation 层提交已经准备好数据的文件导出任务。
    ///
    /// Presentation 只把拥有所有权的快照捕获进闭包；格式化和文件 IO 仍由
    /// Workbench 的统一 worker 执行，因此不会在 egui 事件回调里写大文件。
    pub fn spawn_file_export<F>(
        &mut self,
        kind: impl Into<String>,
        format: String,
        file: FileHandle,
        render: F,
    ) -> Result<CommandOutcome, AppError>
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        let file_service = self.file_service.clone();
        let path = file
            .native_path()
            .ok_or_else(|| AppError::Storage("Native 导出需要路径型文件句柄".to_owned()))?
            .to_path_buf();
        let task_id = self.tasks.spawn(kind, move |_context| {
            let content = render()?;
            write_exported_content(&file_service, &path, &file, &format, content)?;
            Ok(TaskResult::FileExported { file })
        });
        Ok(pending(task_id, "正在导出文件"))
    }
}

/// 导出内容落盘的唯一一处：CSV 前置 UTF-8 BOM（Excel 兼容），其余格式原样写出。
///
/// 调用方只剩 `spawn_file_export`：presentation 自己准备好内容交进来，BOM 与文件
/// 服务的接触都留在这里，也就是 worker 闭包内，不会在 egui 回调里写大文件。
/// 失败文本在这里就翻译成中文：返回的 `String` 会被 worker 闭包原样抛给任务模型，
/// 也就是 `TaskSnapshot::message`（状态栏就是它），所以不能再是 `StorageError` 的
/// 英文 `Display`。
fn write_exported_content(
    file_service: &NativeFileService,
    path: &std::path::Path,
    file: &FileHandle,
    format: &str,
    content: String,
) -> Result<(), String> {
    let mut bytes = content.into_bytes();
    if format == "csv" {
        let mut csv_bytes = b"\xEF\xBB\xBF".to_vec();
        csv_bytes.append(&mut bytes);
        bytes = csv_bytes;
    }
    file_service
        .block_on_write_path(
            path.to_path_buf(),
            FileBlob {
                name: file.name().to_owned(),
                mime: "application/octet-stream".to_owned(),
                bytes,
            },
        )
        .map_err(|error| tool_platform::storage::translate_error(&error))
}
