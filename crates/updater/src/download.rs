//! 更新包下载入口：在 `tool-download` 流式校验之上固定更新包路径、取消与白名单校验。

use crate::install::update_dir;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tool_download::{NetworkSettings, download_to_file_verified, validate_download_url};

pub use tool_download::{
    DOWNLOAD_CANCELLED, download_to_file, download_to_file_with_network_settings, sha256_file,
    verify_stream_sha256,
};

/// 返回下载的 zip 文件路径。
pub fn downloaded_zip_path() -> PathBuf {
    update_dir().join("hardware-workbench-app.zip")
}

pub async fn download_update(
    url: &str,
    on_progress: impl Fn(u64, u64),
    expected_sha256: &str,
) -> Result<String, String> {
    download_update_with_network_settings(
        url,
        &NetworkSettings::default(),
        on_progress,
        expected_sha256,
    )
    .await
}

/// 下载更新包，并与 `update.json` 里的外置 pinned 摘要比对。
pub async fn download_update_with_network_settings(
    url: &str,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
    expected_sha256: &str,
) -> Result<String, String> {
    download_update_with_network_settings_and_cancel(
        url,
        network,
        on_progress,
        expected_sha256,
        None,
    )
    .await
}

/// 可取消的更新下载：取消时清理 `.part`，不会留下半截包。
pub async fn download_update_with_network_settings_and_cancel(
    url: &str,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
    expected_sha256: &str,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    validate_download_url(url)?;
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(DOWNLOAD_CANCELLED.to_owned());
    }

    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;

    let zip_path = downloaded_zip_path();
    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_file(zip_path.with_extension("zip.part"));

    download_verified_update_package_cancellable(
        url,
        &zip_path,
        network,
        on_progress,
        expected_sha256,
        cancel,
    )
    .await
}

async fn download_verified_update_package_cancellable(
    url: &str,
    dest_path: &Path,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
    expected_sha256: &str,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    download_to_file_verified(
        url,
        dest_path,
        network,
        on_progress,
        Some(expected_sha256),
        cancel,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::time::{Duration, Instant};

    const UPDATE_PAYLOAD: &[u8] = b"pinned-update-payload-for-wiring-regression-test";
    const UPDATE_PAYLOAD_SHA256: &str =
        "e9dff2af24a338fe8b1d29cdd4e9b7eb88188603806951d73f4708b8e144d790";

    struct LocalPayloadServer {
        url: String,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        worker: Option<std::thread::JoinHandle<()>>,
    }

    impl LocalPayloadServer {
        fn start() -> Self {
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").expect("绑定一次性本地 HTTP 端口");
            let port = listener.local_addr().expect("读回分配的端口").port();
            listener
                .set_nonblocking(true)
                .expect("本地监听套接字设为非阻塞");
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_stop = stop.clone();
            let worker = std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(10);
                while !worker_stop.load(std::sync::atomic::Ordering::Relaxed)
                    && Instant::now() < deadline
                {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let half_second = Some(Duration::from_millis(500));
                            let _ = stream.set_read_timeout(half_second);
                            let _ = stream.set_write_timeout(half_second);
                            let mut request = [0u8; 1024];
                            let mut filled = 0usize;
                            while filled < request.len() && Instant::now() < deadline {
                                match stream.read(&mut request[filled..]) {
                                    Ok(0) => break,
                                    Ok(read) => {
                                        filled += read;
                                        if request[..filled].windows(4).any(|w| w == b"\r\n\r\n") {
                                            break;
                                        }
                                    }
                                    Err(_) => break,
                                }
                            }
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                UPDATE_PAYLOAD.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(UPDATE_PAYLOAD);
                            let _ = stream.flush();
                            let _ = stream.shutdown(std::net::Shutdown::Write);
                        }
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) =>
                        {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                url: format!("http://127.0.0.1:{port}/payload.zip"),
                stop,
                worker: Some(worker),
            }
        }
    }

    impl Drop for LocalPayloadServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    fn update_test_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("构建下载测试用的 tokio runtime")
    }

    #[test]
    fn update_download_rejects_mismatch_before_renaming_part() {
        let dir = tempfile::tempdir().expect("临时下载目录");
        let dest = dir.path().join("payload.zip");
        let part = dest.with_extension("zip.part");
        let server = LocalPayloadServer::start();
        let wrong_pin = "0".repeat(64);

        let error = update_test_runtime()
            .block_on(download_verified_update_package_cancellable(
                &server.url,
                &dest,
                &NetworkSettings::default(),
                |_, _| {},
                &wrong_pin,
                None,
            ))
            .expect_err("下载内容与 pinned 摘要不一致时必须失败");

        assert!(error.contains("不匹配"), "实际：{error}");
        assert!(!dest.exists(), "校验未通过不得落盘：{dest:?}");
        assert!(!part.exists(), "校验失败后不得残留 .part：{part:?}");
    }

    #[test]
    fn update_download_renames_part_only_after_pinned_match() {
        let dir = tempfile::tempdir().expect("临时下载目录");
        let dest = dir.path().join("payload.zip");
        let part = dest.with_extension("zip.part");
        let server = LocalPayloadServer::start();

        let hash = update_test_runtime()
            .block_on(download_verified_update_package_cancellable(
                &server.url,
                &dest,
                &NetworkSettings::default(),
                |_, _| {},
                UPDATE_PAYLOAD_SHA256,
                None,
            ))
            .expect("流式哈希与 pinned 摘要一致时下载应当成功");

        assert_eq!(hash, UPDATE_PAYLOAD_SHA256);
        assert!(!part.exists());
        assert_eq!(std::fs::read(&dest).unwrap(), UPDATE_PAYLOAD);
    }

    #[test]
    fn cancelled_download_leaves_no_part_or_final_file() {
        let dir = tempfile::tempdir().expect("临时下载目录");
        let dest = dir.path().join("payload.zip");
        let part = dest.with_extension("zip.part");
        let server = LocalPayloadServer::start();
        let cancel = AtomicBool::new(true);

        let error = update_test_runtime()
            .block_on(download_verified_update_package_cancellable(
                &server.url,
                &dest,
                &NetworkSettings::default(),
                |_, _| {},
                UPDATE_PAYLOAD_SHA256,
                Some(&cancel),
            ))
            .expect_err("已取消的下载必须失败");
        assert!(error.contains("取消"), "取消错误应明确可识别：{error}");
        assert!(!dest.exists(), "取消后不得留下最终更新包");
        assert!(!part.exists(), "取消后不得留下半截 .part");
    }
}
