//! 流式下载：写 `.part`、同步计算 SHA256、可选取消、pinned 校验与原子落盘。
//!
//! 输入：目标 URL、本地落盘路径、网络设置、可选外置 SHA256 pin、可选取消标志。
//! 输出：下载内容的 SHA256；`Some(pin)` 路径只在校验通过后才把 `.part` rename 成目标文件。
//! 不变量：绝不让未通过 pinned 校验的包获得最终文件名；失败或取消必须清掉半截 `.part`。

use crate::network::{
    NetworkSettings, describe_reqwest_error, send_update_get_with_network_settings,
};
use sha2::{Digest, Sha256};
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// 用户取消下载时返回的错误前缀。
pub const DOWNLOAD_CANCELLED: &str = "已取消更新下载";

/// 是否为可信的 SHA256 固定值：恰好 64 个十六进制字符。
pub fn is_pinned_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn cleanup_partial_download(part_path: &Path) {
    let _ = std::fs::remove_file(part_path);
}

pub async fn download_to_file(
    url: &str,
    dest_path: &Path,
    on_progress: impl Fn(u64, u64),
) -> Result<String, String> {
    download_to_file_with_network_settings(url, dest_path, &NetworkSettings::default(), on_progress)
        .await
}

pub async fn download_to_file_with_network_settings(
    url: &str,
    dest_path: &Path,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
) -> Result<String, String> {
    download_to_file_verified(url, dest_path, network, on_progress, None, None).await
}

fn download_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

async fn open_download_stream(
    url: &str,
    network: &NetworkSettings,
) -> Result<reqwest::Response, String> {
    let resp = send_update_get_with_network_settings(url, network)
        .await
        .map_err(|e| format!("下载失败：{e}"))?
        .response;
    if !resp.status().is_success() {
        return Err(format!("下载返回状态码 {}", resp.status()));
    }
    Ok(resp)
}

async fn stream_chunks_to_part(
    mut resp: reqwest::Response,
    part_file: &mut std::fs::File,
    on_progress: impl Fn(u64, u64),
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    let total = resp.content_length().unwrap_or(0);
    let mut downloaded: u64 = 0;
    let mut hasher = Sha256::new();
    let mut last_reported: u64 = 0;
    loop {
        if download_cancelled(cancel) {
            return Err(DOWNLOAD_CANCELLED.to_owned());
        }
        let chunk = match resp.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => return Err(format!("下载读取数据失败：{}", describe_reqwest_error(&e))),
        };
        part_file
            .write_all(&chunk)
            .map_err(|e| format!("写入下载数据失败：{e}"))?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        let pct = (downloaded * 100).checked_div(total).unwrap_or(0);
        if pct > last_reported || downloaded.saturating_sub(last_reported) > 100_000 {
            on_progress(downloaded, total);
            last_reported = pct;
        }
    }
    on_progress(downloaded, total);
    if download_cancelled(cancel) {
        return Err(DOWNLOAD_CANCELLED.to_owned());
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// `expected_sha256 = Some(pin)` 时，流式哈希必须在 `.part → dest_path` 的 rename
/// **之前**与该外置固定值一致：不匹配就删掉半截文件并报错，绝不留下未通过校验的产物。
pub async fn download_to_file_verified(
    url: &str,
    dest_path: &Path,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
    expected_sha256: Option<&str>,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    if download_cancelled(cancel) {
        return Err(DOWNLOAD_CANCELLED.to_owned());
    }
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建下载目录失败：{e}"))?;
    }

    let part_path = dest_path.with_extension("zip.part");
    let _ = std::fs::remove_file(&part_path);
    let resp = open_download_stream(url, network).await?;
    let mut part_file =
        std::fs::File::create(&part_path).map_err(|e| format!("创建临时下载文件失败：{e}"))?;

    let stream_result = stream_chunks_to_part(resp, &mut part_file, on_progress, cancel).await;
    drop(part_file);
    let hash = match stream_result {
        Ok(hash) => hash,
        Err(error) => {
            cleanup_partial_download(&part_path);
            return Err(error);
        }
    };

    if let Some(expected) = expected_sha256
        && let Err(e) = verify_stream_sha256(&hash, expected)
    {
        cleanup_partial_download(&part_path);
        return Err(e);
    }

    if let Err(e) = std::fs::rename(&part_path, dest_path) {
        cleanup_partial_download(&part_path);
        return Err(format!("重命名下载文件失败：{e}"));
    }
    Ok(hash)
}

/// 下载流哈希与外置 pinned 值的唯一比对点。
pub fn verify_stream_sha256(actual: &str, expected: &str) -> Result<(), String> {
    if !is_pinned_sha256(expected) {
        return Err(format!(
            "拒绝校验：更新清单的 sha256 不合法（{expected:?}）"
        ));
    }
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(format!(
            "更新包校验失败：SHA256 不匹配（清单声明 {expected}，实际下载 {actual}）"
        ));
    }
    Ok(())
}

/// 计算文件的 SHA256 哈希值。
pub fn sha256_file(path: &Path) -> Result<String, io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_file_computes_hash() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, b"hello world").unwrap();
        let hash = sha256_file(&file_path).unwrap();
        assert_eq!(
            hash,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }

    #[test]
    fn verify_stream_sha256_rejects_mismatch_and_malformed_pin() {
        let pin = "a".repeat(64);
        assert!(verify_stream_sha256(&pin, &pin).is_ok());
        assert!(verify_stream_sha256(&"b".repeat(64), &pin).is_err());
        assert!(verify_stream_sha256(&pin, &pin.to_uppercase()).is_ok());
        assert!(verify_stream_sha256(&pin, "").is_err());
        assert!(verify_stream_sha256(&pin, "deadbeef").is_err());
    }

    #[test]
    fn is_pinned_sha256_validates_hex_length() {
        for bad in ["", "deadbeef", &"a".repeat(63), &"g".repeat(64)] {
            assert!(!is_pinned_sha256(bad));
        }
        assert!(is_pinned_sha256(&"a".repeat(64)));
        assert!(is_pinned_sha256(
            &("0123456789ABCDEF".to_owned() + &"f".repeat(48))
        ));
    }
}
