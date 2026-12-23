//! 自动更新核心逻辑：检查、下载、校验、替换。
//!
//! 通用 HTTP/代理、域白名单、流式下载、zip 安全解压与验签基础设施已抽取到
//! `tool-download`；本模块保留更新专用流程与 `tool_updater::*` 兼容重导出。

pub mod update_info;

mod check;
mod download;
mod helper;
mod install;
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
pub use pending::{
    UpdateManifest, apply_pending_update, update_manifest_path, write_update_manifest,
};
pub use tool_download::{
    NetworkDiagnostics, NetworkResponse, NetworkSettings, send_update_get_with_network_settings,
    validate_download_url,
};

pub(crate) use tool_download::describe_reqwest_error;

/// 当前 Unix 时间的毫秒数；系统时钟异常（早于 epoch）时取 0，与各调用点原写法一致。
///
/// 检查缓存的时间基准、待更新标记的下载时间与 helper 启动名共用这一个时钟。
pub(crate) fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
