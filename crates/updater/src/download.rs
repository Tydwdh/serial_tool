//! 流式下载：写 `.part`、同步计算 SHA256、与清单 pinned 摘要比对后再原子落盘。
//!
//! 输入：已通过 [`crate::validate_download_url`] 的 URL、目标路径、网络设置。
//! 输出：下载内容的 SHA256；`Some(pin)` 路径只在校验通过后才把 `.part` rename 成目标文件。
//! 不变量：绝不让未通过 pinned 校验的包获得最终文件名；失败必须清掉半截 `.part`。

use crate::install::update_dir;
use crate::network::{
    NetworkSettings, describe_reqwest_error, send_update_get_with_network_settings,
    validate_download_url,
};
use crate::update_info::is_pinned_sha256;
use sha2::{Digest, Sha256};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// 用户取消下载时返回的错误前缀。
pub const DOWNLOAD_CANCELLED: &str = "已取消更新下载";

/// 返回下载的 zip 文件路径。
pub fn downloaded_zip_path() -> PathBuf {
    update_dir().join("hardware-workbench-app.zip")
}

fn cleanup_partial_download(part_path: &Path) {
    let _ = std::fs::remove_file(part_path);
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
///
/// `expected_sha256` 必须来自更新清单，**不能**来自本次下载：拿下载内容跟下载
/// 内容比只能发现磁盘损坏，不能约束下载到了什么。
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
    // 安全：强制 https 且 host 在白名单，防止被篡改的 update.json 把下载指向任意域。
    validate_download_url(url)?;
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(DOWNLOAD_CANCELLED.to_owned());
    }

    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新目录失败：{e}"))?;

    let zip_path = downloaded_zip_path();

    // 旧版本可能留下已下载 zip 或半截 .part。下载新版本前先清掉，
    // 避免把旧 zip 的 hash 写进新版本 manifest。
    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_file(zip_path.with_extension("zip.part"));

    let hash = match cancel {
        None => {
            download_verified_update_package(url, &zip_path, network, on_progress, expected_sha256)
                .await?
        }
        Some(cancel) => {
            download_verified_update_package_cancellable(
                url,
                &zip_path,
                network,
                on_progress,
                expected_sha256,
                Some(cancel),
            )
            .await?
        }
    };

    // 校验通过后才做 .part → zip_path 原子 rename。
    Ok(hash)
}

/// 更新包专用入口：把清单的 pinned 摘要交给共用的下载实现。
///
/// 参数刻意是**非 Option** 的 `&str`：[`download_to_file_verified`] 的
/// `Option<&str>` 是给无固定值的调用方（marketplace）留的口子，而更新路径一旦在
/// 这里传 `None`，校验就静默消失，且旧行为（"拿下载内容跟下载内容比"）会带着全绿
/// 的测试回来。收窄成 `&str` 后，这个决定只可能显式写在下面这次调用里，而它由
/// `tests::update_download_*` 用真实 HTTP 响应直接覆盖。
async fn download_verified_update_package(
    url: &str,
    dest_path: &Path,
    network: &NetworkSettings,
    on_progress: impl Fn(u64, u64),
    expected_sha256: &str,
) -> Result<String, String> {
    download_verified_update_package_cancellable(
        url,
        dest_path,
        network,
        on_progress,
        expected_sha256,
        None,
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

/// 通用下载：把 URL 内容下载到 `dest_path`，流式写入并同步计算 SHA256，返回哈希值。
///
/// - 安全：调用前应自行调用 `validate_download_url`（本函数不重复校验，供已校验场景复用）。
/// - 原子性：先写 `dest_path + ".part"`，完成后 rename 到 `dest_path`。
/// - 进度：`on_progress(downloaded, total)`，total 为 0 时表示未知长度。
///
/// 本函数只是"用默认网络设置"的便捷壳，**本工作区当前没有调用者**。真正被共用的
/// 是它下面的 `download_to_file_verified`，两条路径各自传不传固定值：
/// marketplace 走 `download_to_file_with_network_settings`（`expected_sha256 = None`，
/// 它拿 registry 里的 `sha256` 自行比对），更新包走 `download_verified_update_package`
/// （`Some(pin)`，比对发生在 rename 之前，不匹配就不留下产物）。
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

/// 取消标志是否已经置位。
fn download_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// 下载失败时关闭临时文件、删除半截 `.part` 并返回错误。
fn abort_download(
    part_file: std::fs::File,
    part_path: &Path,
    error: String,
) -> Result<String, String> {
    drop(part_file);
    cleanup_partial_download(part_path);
    Err(error)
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

/// `expected_sha256 = Some(pin)` 时，流式哈希必须在 `.part → dest_path` 的 rename
/// **之前**与该外置固定值一致：不匹配就删掉半截文件并报错，绝不留下未通过校验的产物。
async fn download_to_file_verified(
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
    let mut resp = open_download_stream(url, network).await?;
    let total = resp.content_length().unwrap_or(0);
    let mut downloaded: u64 = 0;
    let mut hasher = Sha256::new();
    let mut part_file =
        std::fs::File::create(&part_path).map_err(|e| format!("创建临时下载文件失败：{e}"))?;

    let mut last_reported: u64 = 0;
    loop {
        if download_cancelled(cancel) {
            return abort_download(part_file, &part_path, DOWNLOAD_CANCELLED.to_owned());
        }
        let chunk = match resp.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(e) => {
                return abort_download(
                    part_file,
                    &part_path,
                    format!("下载读取数据失败：{}", describe_reqwest_error(&e)),
                );
            }
        };
        if let Err(e) = part_file.write_all(&chunk) {
            return abort_download(part_file, &part_path, format!("写入下载数据失败：{e}"));
        }
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        // 每 1% 或 100KB 回报一次进度，避免过于频繁
        let pct = (downloaded * 100).checked_div(total).unwrap_or(0);
        if pct > last_reported || downloaded.saturating_sub(last_reported) > 100_000 {
            on_progress(downloaded, total);
            last_reported = pct;
        }
    }
    on_progress(downloaded, total);

    if download_cancelled(cancel) {
        return abort_download(part_file, &part_path, DOWNLOAD_CANCELLED.to_owned());
    }
    drop(part_file);

    let hash = format!("{:x}", hasher.finalize());
    if let Some(expected) = expected_sha256 {
        // 先比对 rename：不匹配就不留下任何可被 apply 读到的文件。
        if let Err(e) = verify_stream_sha256(&hash, expected) {
            cleanup_partial_download(&part_path);
            return Err(e);
        }
    }

    // 重命名 .part → 最终文件名
    if let Err(e) = std::fs::rename(&part_path, dest_path) {
        cleanup_partial_download(&part_path);
        return Err(format!("重命名下载文件失败：{e}"));
    }
    Ok(hash)
}

/// 下载流哈希与外置 pinned 值的唯一比对点。
/// 独立成函数是为了让"不匹配必须拒绝"这一条可被单测直接命中。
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
    use std::time::{Duration, Instant};

    #[test]
    fn sha256_file_computes_hash() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        std::fs::write(&file_path, b"hello world").unwrap();
        let hash = sha256_file(&file_path).unwrap();
        assert_eq!(hash.len(), 64);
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
        assert!(
            verify_stream_sha256(&pin, &pin.to_uppercase()).is_ok(),
            "比对须大小写无关"
        );
        // 关键：pinned 值本身不合法时不得放行 —— 空串/短串都不能当通行证。
        assert!(verify_stream_sha256(&pin, "").is_err());
        assert!(verify_stream_sha256(&pin, "deadbeef").is_err());
    }

    // ── 下载收尾的**接线**回归测试 ──
    //
    // 上面那条只证明"比对函数会拒绝"，而原漏洞的成因是"校验存在但位置不对"：
    // 把 verify 与 rename 换个顺序，或把更新路径传给共用实现的 `Some(pin)` 改成
    // `None`，两处改动都能让全量测试保持绿色。下面两条用例用真实 HTTP 响应跑
    // `download_verified_update_package`（更新路径实际调用的那个函数），把接线钉住。
    //
    // 反向自检（必须能失败，改完请还原）：
    //   A. 把 `download_to_file_verified` 里的 rename 挪到 `verify_stream_sha256`
    //      之前 → `update_download_rejects_mismatch_before_renaming_part` 变红。
    //   B. 把 `download_verified_update_package` 的 `Some(expected_sha256)` 改成
    //      `None` → 同一条用例变红（拿不到 Err，且最终文件已落盘）。
    //
    // 走 127.0.0.1 明文端口不削弱被测点：https/域名白名单是
    // `download_update_with_network_settings` 的前置门，本用例测的是它下面的收尾。
    // 本用例对环境变量不敏感：回环目标一律直连，`HTTP_PROXY` / `ALL_PROXY` 之类
    // 不会把这条请求交给代理（`NetworkSettings::route_for_url`，由
    // `env_proxy_never_applies_to_loopback_or_literal_ip_targets` 钉住）。
    // 注意 `NO_PROXY` 从来不是可行的补救手段 —— 一旦显式装上 `Proxy::all`，
    // reqwest 就不再看它。

    /// 被测载荷，以及**独立**算出的 SHA256（`printf '%s' <载荷> | sha256sum`）。
    /// 摘要刻意写死而不在测试里现算：自算自比正是这次修掉的自我循环。
    const UPDATE_PAYLOAD: &[u8] = b"pinned-update-payload-for-wiring-regression-test";
    const UPDATE_PAYLOAD_SHA256: &str =
        "e9dff2af24a338fe8b1d29cdd4e9b7eb88188603806951d73f4708b8e144d790";

    /// 一次性本地 HTTP 服务器：`TcpListener` + 手写 200 响应，不引入任何 HTTP 依赖。
    struct LocalPayloadServer {
        url: String,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        worker: Option<std::thread::JoinHandle<()>>,
    }

    impl LocalPayloadServer {
        fn start() -> Self {
            // 端口写 0、再读回真实端口：不猜端口，就不会和并行跑的其它测试撞车。
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").expect("绑定一次性本地 HTTP 端口");
            let port = listener.local_addr().expect("读回分配的端口").port();
            listener
                .set_nonblocking(true)
                .expect("本地监听套接字设为非阻塞");
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_stop = stop.clone();
            let worker = std::thread::spawn(move || {
                // 非阻塞 accept + 硬超时：线程一定会自行退出，不留悬挂线程或占着端口。
                let deadline = Instant::now() + Duration::from_secs(10);
                while !worker_stop.load(std::sync::atomic::Ordering::Relaxed)
                    && Instant::now() < deadline
                {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            // 监听套接字是非阻塞的，而 Linux 上 accept 出来的套接字会
                            // 继承 O_NONBLOCK：那时 read 只会立刻返回 WouldBlock（请求还没
                            // 缓冲齐），write 也可能只吐出半截响应。先改回阻塞模式，
                            // 再用读写超时兜底，线程就不会卡死。
                            let _ = stream.set_nonblocking(false);
                            let half_second = Some(Duration::from_millis(500));
                            let _ = stream.set_read_timeout(half_second);
                            let _ = stream.set_write_timeout(half_second);
                            // 把请求头读完整（到 \r\n\r\n）再回响应：只 read 一次会将对端
                            // 已发出的字节留在接收队列里，收尾 close 时内核可能直接 RST。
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
                            // 显式 shutdown 发 FIN：直接 drop 在 Windows 上可能 RST 掉响应体。
                            // 只关**写**半边 —— 保留读半边，别把对端的请求字节变成 RST 理由。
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

    /// `reqwest` 需要 tokio 的反应堆上下文，这里按生产代码同样的方式建一个当前线程 runtime。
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
        // 形状合法但值不对：失败必须来自"比对不通过"，而不是"清单没给摘要"。
        let wrong_pin = "0".repeat(64);

        let error = update_test_runtime()
            .block_on(download_verified_update_package(
                &server.url,
                &dest,
                &NetworkSettings::default(),
                |_, _| {},
                &wrong_pin,
            ))
            .expect_err("下载内容与 pinned 摘要不一致时必须失败");

        assert!(
            error.contains("不匹配"),
            "失败原因必须是 SHA256 比对未通过（而不是压根没跑到比对），实际：{error}"
        );
        assert!(
            !dest.exists(),
            "校验还没通过，文件却已拿到最终名字，apply 会读到未经固定的包：{dest:?}"
        );
        assert!(
            !part.exists(),
            "校验失败后必须清掉 .part，不留半截下载：{part:?}"
        );
    }

    #[test]
    fn update_download_renames_part_only_after_pinned_match() {
        let dir = tempfile::tempdir().expect("临时下载目录");
        let dest = dir.path().join("payload.zip");
        let part = dest.with_extension("zip.part");
        let server = LocalPayloadServer::start();

        let hash = update_test_runtime()
            .block_on(download_verified_update_package(
                &server.url,
                &dest,
                &NetworkSettings::default(),
                |_, _| {},
                UPDATE_PAYLOAD_SHA256,
            ))
            .expect("流式哈希与 pinned 摘要一致时下载应当成功");

        assert_eq!(
            hash, UPDATE_PAYLOAD_SHA256,
            "返回的自算摘要应与清单固定值一致"
        );
        assert!(
            !part.exists(),
            ".part 应已 rename 成最终文件，而不是残留：{part:?}"
        );
        assert_eq!(
            std::fs::read(&dest).expect("校验通过后最终文件必须落盘"),
            UPDATE_PAYLOAD,
            "最终文件的内容必须就是下载到的字节"
        );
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
