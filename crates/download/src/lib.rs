//! 共享下载基础设施：代理/TLS、域白名单、流式 SHA256 下载、zip 安全解压与可选 Ed25519 验签。
//!
//! 供 `tool-updater` 与 `tool-marketplace` 共用，避免市场模块反向依赖更新器或重复引入
//! `reqwest` / `tokio` / `zip` / `sha2` / `ring` 等依赖。

pub mod archive;
pub mod download;
pub mod network;
pub mod signing;

pub use archive::{extract_zip, extract_zip_filtered, is_unsafe_resource_extension};
pub use download::{
    DOWNLOAD_CANCELLED, download_to_file, download_to_file_verified,
    download_to_file_with_network_settings, is_pinned_sha256, sha256_file, verify_stream_sha256,
};
pub use network::{
    NetworkDiagnostics, NetworkResponse, NetworkSettings, describe_reqwest_error,
    send_update_get_with_network_settings, validate_download_url,
};
pub use signing::{
    ed25519_public_key_hex_from_seed, sign_ed25519_hex, verify_ed25519_hex,
    verify_optional_manifest_signature,
};
