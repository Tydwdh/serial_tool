//! 自动更新核心逻辑：检查、下载、校验、替换。
//!
//! 工作流程：
//! 1. 启动时调用 `apply_pending_update`：兼容旧版待更新包
//! 2. 运行时后台请求远端 update.json，发现新版本后下载到 update 目录
//! 3. 下载完成后用户点击"更新并重启"，写入标记并启动临时 helper
//! 4. helper 等主程序退出后替换 exe/resources 并重启主程序
//!
//! 模块职责：
//! - `network`：代理判定、HTTP 客户端缓存、下载域白名单
//! - `check`：update.json 地址与 24 小时检查缓存
//! - `download`：流式下载、SHA256 校验与原子落盘
//! - `install`：zip 解压、资源复制、更新目录清理
//! - `helper`：提权 helper 的启动与替换循环
//! - `pending`：待更新标记与启动时替换
//!
//! 公共项继续经本模块重导出，保持 `tool_updater::*` 路径不变。

pub mod update_info;

mod check;
mod download;
mod helper;
mod install;
mod network;
mod pending;

pub use check::{
    CheckCache, UPDATE_JSON_URL, check_cache_path, is_cache_valid, read_check_cache,
    write_check_cache,
};
pub use download::{
    DOWNLOAD_CANCELLED, download_to_file, download_to_file_with_network_settings, download_update,
    download_update_with_network_settings, download_update_with_network_settings_and_cancel,
    downloaded_zip_path, sha256_file, verify_stream_sha256,
};
pub use helper::{
    launch_update_helper, run_update_helper, update_helper_dir, update_helper_log_path,
};
pub use install::{APP_EXE_NAME, extract_zip, extract_zip_filtered, update_dir};
pub use network::{
    NetworkDiagnostics, NetworkResponse, NetworkSettings, send_update_get_with_network_settings,
    validate_download_url,
};
pub use pending::{
    UpdateManifest, apply_pending_update, update_manifest_path, write_update_manifest,
};

pub(crate) use network::describe_reqwest_error;

/// 当前 Unix 时间的毫秒数；系统时钟异常（早于 epoch）时取 0，与各调用点原写法一致。
///
/// 检查缓存的时间基准、待更新标记的下载时间与 helper 启动名共用这一个时钟。
pub(crate) fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
