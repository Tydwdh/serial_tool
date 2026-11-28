//! 桌面自动更新调度：检查/下载结果收割、pinned SHA 校验与重启交接。

use crate::app::WorkbenchApp;
use crate::state::{CheckResult, cached_check_result};
use std::sync::Arc;

impl WorkbenchApp {
    /// 自动更新调度：启动检查、收割结果、启动下载、收割下载、处理重启。
    pub(super) fn tick_update(&mut self) {
        #[cfg(not(target_os = "linux"))]
        self.tick_update_desktop();
    }

    #[cfg(not(target_os = "linux"))]
    fn tick_update_desktop(&mut self) {
        // 从 Arc 读取下载进度
        if let Some(progress_arc) = &self.update_state.download_progress_arc {
            let raw = progress_arc.load(std::sync::atomic::Ordering::Relaxed);
            self.update_state.download_progress = raw as f32 / 1000.0;
        }
        if !self.restart_for_update() {
            return;
        }
        self.harvest_update_results();

        // 4. 首次自动检查（非强制时考虑 24h 缓存）
        if !self.update_state.checking
            && self.update_state.check_handle.is_none()
            && self.update_state.error.is_none()
            && self.update_state.latest_version.is_none()
            && !self.update_state.force_check
        {
            self.start_update_check(false);
        }

        // 5. 用户手动触发检查
        if self.update_state.force_check
            && !self.update_state.checking
            && self.update_state.check_handle.is_none()
        {
            self.start_update_check(true);
        }
    }

    /// 处理"更新并重启"；`false` 表示本帧停止后续收割（与原先的早退一致）。
    fn restart_for_update(&mut self) -> bool {
        if !self.update_state.want_restart {
            return true;
        }
        // manifest 的 pinned 摘要才可信；下载自算值等于没校验，判定共用同一 gate。
        let Some((version, sha256)) = self
            .update_state
            .latest_version
            .as_ref()
            .zip(self.update_state.pinned_update_sha256())
            .map(|(version, pin)| (version.clone(), pin.to_owned()))
        else {
            self.update_state.want_restart = false;
            self.update_state.error = Some("更新信息不完整，请重新下载更新".into());
            return false;
        };
        if let Err(e) = self.save_config() {
            log::warn!("save_config failed: {e}")
        }

        if let Err(e) = tool_updater::write_update_manifest(&version, &sha256) {
            log::error!("write_update_manifest failed: {e}");
            self.update_state.want_restart = false;
            self.update_state.error = Some(format!("写入更新标记失败：{e}"));
            return false;
        }

        let exe_path = match std::env::current_exe() {
            Ok(path) => path,
            Err(e) => {
                self.update_state.want_restart = false;
                self.update_state.error = Some(format!("定位当前程序失败：{e}"));
                return false;
            }
        };

        if let Err(e) = tool_updater::launch_update_helper(&exe_path) {
            log::error!("launch_update_helper failed: {e}");
            self.update_state.want_restart = false;
            self.update_state.error = Some(format!("启动更新助手失败：{e}"));
            return false;
        }

        std::process::exit(0);
    }

    /// 收割检查/下载线程结果；未完成的 handle 放回原位等待下一帧。
    fn harvest_update_results(&mut self) {
        // 2. 收割检查线程结果
        if let Some(handle) = self.update_state.check_handle.take() {
            if handle.is_finished() {
                match handle.join() {
                    Ok(Ok(result)) => {
                        self.update_state.checking = false;
                        if result.cached {
                            self.update_state.latest_version = Some(result.version.clone());
                        } else if result.download_url.is_empty() {
                            self.update_state.latest_version = Some(result.version.clone());
                            log::info!("updater: 已是最新版本");
                        } else {
                            self.update_state.latest_version = Some(result.version.clone());
                            self.update_state.changelog = result.changelog;
                            self.update_state.update_available = true;
                            self.update_state.expected_sha256 = Some(result.sha256.clone());
                            self.update_state.download_url = Some(result.download_url);
                            self.update_state.error = None;
                            log::info!("updater: 发现新版本 v{}", result.version);
                        }
                    }
                    Ok(Err(error)) => {
                        self.update_state.checking = false;
                        log::warn!("updater: 检查更新失败：{error}");
                        self.update_state.error = Some(error);
                    }
                    Err(_) => {
                        self.update_state.checking = false;
                        self.update_state.error = Some("检查更新线程异常退出".into());
                    }
                }
            } else {
                self.update_state.check_handle = Some(handle);
            }
        }

        // 3. 收割下载线程结果
        if let Some(handle) = self.update_state.download_handle.take() {
            if handle.is_finished() {
                match handle.join() {
                    // 线程回传的下载流自算 SHA256 已在 `download_to_file_verified`
                    // 里与 pinned 值比对，失败走 Err；这里刻意丢弃，不存字段。
                    Ok(Ok(_)) => {
                        self.update_state.downloading = false;
                        self.update_state.download_progress = 1.0;
                        self.update_state.downloaded = true;
                        self.update_state.error = None;
                        log::info!("updater: 更新包下载完成");
                    }
                    Ok(Err(error)) => {
                        self.update_state.downloading = false;
                        log::warn!("updater: 下载更新失败：{error}");
                        self.update_state.error = Some(error);
                    }
                    Err(_) => {
                        self.update_state.downloading = false;
                        self.update_state.error = Some("下载更新线程异常退出".into());
                    }
                }
            } else {
                self.update_state.download_handle = Some(handle);
            }
        }
    }

    /// 启动后台检查更新线程。
    /// `force` = true 时跳过 24h 缓存。
    fn start_update_check(&mut self, force: bool) {
        self.update_state.checking = true;
        self.update_state.force_check = false;
        self.update_state.error = None;
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let network = tool_updater::NetworkSettings::with_proxy(
            (!self.network_proxy_url.trim().is_empty()).then(|| self.network_proxy_url.clone()),
        );

        self.update_state.check_handle = Some(std::thread::spawn(move || {
            // 24h 缓存命中条件抽在 `state::cached_check_result`，那里有单测覆盖。
            if let Some(cached) = cached_check_result(tool_updater::read_check_cache, force) {
                return Ok(cached);
            }
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("创建 tokio runtime 失败：{e}"))?;

            rt.block_on(async {
                let info = tool_updater::update_info::fetch_update_info_with_network_settings(
                    tool_updater::UPDATE_JSON_URL,
                    &network,
                )
                .await?;
                let had_update =
                    tool_updater::update_info::is_newer_version(&info.version, &current_version);

                // 写入缓存（含 pinned 摘要，缓存命中时同样要求合法固定值）
                if let Err(e) =
                    tool_updater::write_check_cache(&info.version, had_update, &info.sha256)
                {
                    log::warn!("write_check_cache failed: {e}");
                }

                if !had_update {
                    return Ok(CheckResult {
                        version: info.version.clone(),
                        download_url: String::new(),
                        sha256: info.sha256.clone(),
                        changelog: Vec::new(),
                        cached: false,
                    });
                }

                Ok(CheckResult {
                    version: info.version.clone(),
                    download_url: info.download_url.clone(),
                    sha256: info.sha256.clone(),
                    changelog: info.changelog.clone(),
                    cached: false,
                })
            })
        }));
    }

    /// 启动后台下载更新线程。
    pub(crate) fn start_update_download(&mut self) {
        let Some(url) = self.update_state.download_url.clone() else {
            self.update_state.error = Some("无下载 URL".into());
            return;
        };

        // 下载前必须已拿到 update.json 的 pinned 摘要；缺失/非法一律拒绝，绝不回退自算。
        let Some(expected_sha256) = self.update_state.pinned_update_sha256().map(str::to_owned)
        else {
            self.update_state.error = Some("更新清单未提供合法的包摘要，已拒绝下载".into());
            return;
        };
        self.update_state.downloading = true;
        self.update_state.download_progress = 0.0;
        self.update_state.error = None;

        let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let progress_clone = progress.clone();
        let network = tool_updater::NetworkSettings::with_proxy(
            (!self.network_proxy_url.trim().is_empty()).then(|| self.network_proxy_url.clone()),
        );

        self.update_state.download_handle = Some(std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("创建 tokio runtime 失败：{e}"))?;

            rt.block_on(async {
                tool_updater::download_update_with_network_settings(
                    &url,
                    &network,
                    move |downloaded, total| {
                        let pct = if total > 0 {
                            ((downloaded as f64 / total as f64) * 1000.0) as u64
                        } else {
                            0
                        };
                        progress_clone.store(pct, std::sync::atomic::Ordering::Relaxed);
                    },
                    &expected_sha256,
                )
                .await
            })
        }));

        self.update_state.download_progress_arc = Some(progress);
    }

    /// 用户手动触发检查更新（跳过 24h 缓存）。
    pub(crate) fn force_check_update(&mut self) {
        self.update_state.force_check = true;
        self.update_state.error = None;
        self.update_state.latest_version = None;
        self.update_state.update_available = false;
        self.update_state.changelog.clear();
    }
}
