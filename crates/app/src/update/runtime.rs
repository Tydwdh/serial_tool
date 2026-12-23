use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::Context;

use crate::WorkbenchApp;
use crate::app::helpers::cached_check_result;
use crate::update::state::UpdateCheckResult;

const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    DownloadError,
    Downloaded,
    Installing,
    InstallError,
    CheckError,
}

impl WorkbenchApp {
    pub(crate) fn tick_update(&mut self, _cx: &mut Context<Self>) -> bool {
        let mut changed = self.poll_update_progress();
        if self.update.want_restart && !self.restart_for_update() {
            return true;
        }
        changed |= self.poll_update_check_handle();
        changed |= self.poll_update_download_handle();
        changed |= self.maybe_start_update_check();
        changed
    }

    fn poll_update_progress(&mut self) -> bool {
        let raw = self
            .update
            .download_progress_arc
            .as_ref()
            .map(|progress| progress.load(Ordering::Relaxed) as f32 / 1000.0);
        let bytes = self.update.download_bytes_arc.as_ref().map(|bytes| {
            (
                bytes.0.load(Ordering::Relaxed),
                bytes.1.load(Ordering::Relaxed),
            )
        });
        let mut changed = false;
        if let Some(raw) = raw
            && raw != self.update.download_progress
        {
            self.update.download_progress = raw;
            changed = true;
        }
        if let Some((downloaded, total)) = bytes
            && (downloaded != self.update.download_downloaded
                || total != self.update.download_total)
        {
            self.update.download_downloaded = downloaded;
            self.update.download_total = total;
            changed = true;
        }
        changed
    }

    fn poll_update_check_handle(&mut self) -> bool {
        let Some(handle) = self.update.check_handle.take() else {
            return false;
        };
        if !handle.is_finished() {
            self.update.check_handle = Some(handle);
            return false;
        }
        self.update.next_auto_check = Some(Instant::now() + AUTO_CHECK_INTERVAL);
        match handle.join() {
            Ok(Ok(result)) => self.apply_update_check_result(result),
            Ok(Err(error)) => {
                self.update.phase = UpdatePhase::CheckError;
                self.update.error = Some(error.clone());
                self.status_message = error;
            }
            Err(_) => {
                self.update.phase = UpdatePhase::CheckError;
                self.update.error = Some("检查更新线程异常退出".into());
            }
        }
        true
    }

    fn apply_update_check_result(&mut self, result: UpdateCheckResult) {
        if result.cached {
            let newer = tool_updater::update_info::is_newer_version(
                &result.version,
                env!("CARGO_PKG_VERSION"),
            );
            self.update.latest_version = Some(result.version);
            if newer {
                // 缓存只保存版本与摘要；有更新时重新拉取完整清单获取下载信息。
                self.update.phase = UpdatePhase::Idle;
                self.update.force_check = true;
                self.update.error = None;
                self.status_message = "发现新版本，正在获取下载信息…".to_owned();
            } else {
                self.update.phase = UpdatePhase::UpToDate;
                self.status_message = "已是最新版本".to_owned();
            }
            return;
        }
        if result.download_url.is_empty() {
            self.update.latest_version = Some(result.version);
            self.update.latest_tag = result.tag;
            self.update.phase = UpdatePhase::UpToDate;
            self.update.error = None;
            self.status_message = "已是最新版本".to_owned();
            return;
        }
        let version = result.version.clone();
        self.update.latest_version = Some(result.version);
        self.update.latest_tag = result.tag;
        self.update.changelog = result.changelog;
        self.update.download_url = Some(result.download_url);
        self.update.expected_sha256 = Some(result.sha256);
        self.update.download_progress = 0.0;
        self.update.error = None;
        self.update.phase = UpdatePhase::Available;
        self.status_message = format!("发现新版本 v{version}");
    }

    fn poll_update_download_handle(&mut self) -> bool {
        let Some(handle) = self.update.download_handle.take() else {
            return false;
        };
        if !handle.is_finished() {
            self.update.download_handle = Some(handle);
            return false;
        }
        let cancelled = self
            .update
            .download_cancel
            .take()
            .is_some_and(|flag| flag.load(Ordering::Relaxed));
        self.update.download_progress_arc = None;
        self.update.download_bytes_arc = None;
        match handle.join() {
            Ok(Ok(_)) => {
                self.update.download_progress = 1.0;
                if self.update.download_total > 0 {
                    self.update.download_downloaded = self.update.download_total;
                }
                self.update.phase = UpdatePhase::Downloaded;
                self.update.error = None;
                self.status_message = "更新包下载完成，可重启安装".to_owned();
            }
            Ok(Err(error)) => {
                if cancelled || error.contains(tool_updater::DOWNLOAD_CANCELLED) {
                    self.update.download_progress = 0.0;
                    self.update.download_downloaded = 0;
                    self.update.download_total = 0;
                    self.update.phase = UpdatePhase::Available;
                    self.update.error = None;
                    self.status_message = "已取消更新下载".to_owned();
                } else {
                    self.update.phase = UpdatePhase::DownloadError;
                    self.update.error = Some(error.clone());
                    self.status_message = error;
                }
            }
            Err(_) => {
                self.update.phase = UpdatePhase::DownloadError;
                self.update.error = Some("下载更新线程异常退出".into());
            }
        }
        true
    }

    fn maybe_start_update_check(&mut self) -> bool {
        let mut changed = false;
        if !self.update.auto_checked {
            self.update.auto_checked = true;
            if self.settings.auto_check_updates && self.update.check_handle.is_none() {
                self.start_update_check(false);
                changed = true;
            }
        }
        if self.update.force_check && self.update.check_handle.is_none() {
            self.start_update_check(true);
            changed = true;
        }
        if !changed
            && self.settings.auto_check_updates
            && self.update.check_handle.is_none()
            && self.update.download_handle.is_none()
            && matches!(
                self.update.phase,
                UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::CheckError
            )
            && self
                .update
                .next_auto_check
                .is_some_and(|at| Instant::now() >= at)
        {
            self.update.next_auto_check = None;
            self.start_update_check(false);
            changed = true;
        }
        changed
    }

    fn spawn_update_check(&mut self, force: bool) {
        self.update.force_check = false;
        self.update.error = None;
        self.update.phase = UpdatePhase::Checking;
        if force {
            self.update.latest_version = None;
            self.update.latest_tag = None;
            self.update.download_url = None;
            self.update.expected_sha256 = None;
            self.update.download_progress = 0.0;
            self.update.changelog.clear();
        }
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let network = self.network_settings();
        let wake = self.wake.hook();
        self.update.check_handle = Some(std::thread::spawn(move || {
            let result = run_update_check_blocking(&current_version, &network, force);
            wake();
            result
        }));
    }

    pub(crate) fn start_update_check(&mut self, force: bool) {
        if self.update.check_handle.is_some() {
            if force {
                self.update.force_check = true;
            }
            return;
        }
        self.spawn_update_check(force);
    }

    pub(crate) fn force_check_update(&mut self) {
        match self.update.phase {
            UpdatePhase::Downloading => {
                self.status_message = "正在下载更新，请稍候".to_owned();
                return;
            }
            UpdatePhase::Downloaded | UpdatePhase::Installing => {
                self.status_message = "更新包已下载，请重启安装".to_owned();
                return;
            }
            UpdatePhase::Checking => {
                self.update.force_check = true;
                self.update.error = None;
                return;
            }
            _ => {}
        }
        self.update.force_check = true;
        self.update.error = None;
        self.update.latest_version = None;
        self.update.latest_tag = None;
        self.update.download_url = None;
        self.update.expected_sha256 = None;
        self.update.changelog.clear();
        if self.update.check_handle.is_none() {
            self.start_update_check(true);
        }
    }

    pub(crate) fn start_update_download(&mut self) {
        if !matches!(
            self.update.phase,
            UpdatePhase::Available | UpdatePhase::DownloadError | UpdatePhase::InstallError
        ) {
            return;
        }
        let Some(url) = self.update.download_url.clone() else {
            self.update.phase = UpdatePhase::DownloadError;
            self.update.error = Some("无下载 URL".into());
            return;
        };
        let Some(expected_sha256) = self.update.pinned_sha256().map(str::to_owned) else {
            self.update.phase = UpdatePhase::DownloadError;
            self.update.error = Some("更新清单未提供合法的包摘要，已拒绝下载".into());
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU64::new(0));
        let progress_clone = Arc::clone(&progress);
        let bytes = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
        let bytes_clone = Arc::clone(&bytes);
        let cancel_clone = Arc::clone(&cancel);
        let network = self.network_settings();
        let wake = self.wake.hook();
        self.update.download_cancel = Some(cancel);
        self.update.download_progress_arc = Some(progress);
        self.update.download_bytes_arc = Some(bytes);
        self.update.download_progress = 0.0;
        self.update.download_downloaded = 0;
        self.update.download_total = 0;
        self.update.error = None;
        self.update.phase = UpdatePhase::Downloading;
        self.update.download_handle = Some(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"));
            let result = match runtime {
                Ok(runtime) => runtime.block_on(
                    tool_updater::download_update_with_network_settings_and_cancel(
                        &url,
                        &network,
                        move |downloaded, total| {
                            let pct = if total > 0 {
                                ((downloaded as f64 / total as f64) * 1000.0) as u64
                            } else {
                                0
                            };
                            progress_clone.store(pct, Ordering::Relaxed);
                            bytes_clone.0.store(downloaded, Ordering::Relaxed);
                            bytes_clone.1.store(total, Ordering::Relaxed);
                        },
                        &expected_sha256,
                        Some(cancel_clone.as_ref()),
                    ),
                ),
                Err(error) => Err(error),
            };
            wake();
            result
        }));
    }

    pub(crate) fn cancel_update_download(&mut self) {
        if self.update.phase != UpdatePhase::Downloading {
            return;
        }
        if let Some(cancel) = &self.update.download_cancel {
            cancel.store(true, Ordering::Relaxed);
            self.status_message = "正在取消更新下载…".to_owned();
        }
    }

    pub(crate) fn toggle_auto_check_updates(&mut self) {
        self.settings.auto_check_updates = !self.settings.auto_check_updates;
        self.persist();
        if self.settings.auto_check_updates {
            self.update.auto_checked = true;
            if matches!(
                self.update.phase,
                UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::CheckError
            ) && self.update.check_handle.is_none()
            {
                self.start_update_check(false);
            }
            self.status_message = "已开启自动检查更新".to_owned();
        } else {
            self.update.next_auto_check = None;
            self.status_message = "已关闭自动检查更新".to_owned();
        }
    }

    pub(crate) fn request_update_restart(&mut self) {
        if matches!(
            self.update.phase,
            UpdatePhase::Downloaded | UpdatePhase::InstallError
        ) {
            self.update.error = None;
            self.update.phase = UpdatePhase::Downloaded;
            self.update.want_restart = true;
        }
    }

    pub(crate) fn restart_for_update(&mut self) -> bool {
        if self.update.phase != UpdatePhase::Downloaded {
            self.update.want_restart = false;
            return false;
        }
        let Some((version, sha256)) = self
            .update
            .latest_version
            .as_ref()
            .zip(self.update.pinned_sha256())
            .map(|(version, pin)| (version.clone(), pin.to_owned()))
        else {
            self.update.want_restart = false;
            self.update.phase = UpdatePhase::InstallError;
            self.update.error = Some("更新信息不完整，请重新下载更新".into());
            return false;
        };
        self.update.want_restart = false;
        self.update.phase = UpdatePhase::Installing;
        self.update.error = None;
        self.status_message = "正在准备安装更新…".to_owned();
        self.persist();
        if let Err(error) = tool_updater::write_update_manifest(&version, &sha256) {
            self.fail_install(format!("写入更新标记失败：{error}"));
            return false;
        }
        let exe_path = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.fail_install(format!("定位当前程序失败：{error}"));
                return false;
            }
        };
        if let Err(error) = tool_updater::launch_update_helper(&exe_path) {
            self.fail_install(format!("启动更新助手失败：{error}"));
            return false;
        }
        std::process::exit(0);
    }

    fn fail_install(&mut self, error: String) {
        self.update.phase = UpdatePhase::InstallError;
        self.status_message = error.clone();
        self.update.error = Some(error);
    }
}

fn run_update_check_blocking(
    current_version: &str,
    network: &tool_updater::NetworkSettings,
    force: bool,
) -> Result<UpdateCheckResult, String> {
    if let Some(cached) = cached_check_result(tool_updater::read_check_cache, force) {
        return Ok(cached);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
    runtime.block_on(async {
        let info = tool_updater::update_info::fetch_update_info_with_network_settings(
            tool_updater::UPDATE_JSON_URL,
            network,
        )
        .await?;
        let had_update =
            tool_updater::update_info::is_newer_version(&info.version, current_version);
        if let Err(error) = tool_updater::write_check_cache(&info.version, had_update, &info.sha256)
        {
            log::warn!("write_check_cache failed: {error}");
        }
        Ok(UpdateCheckResult {
            version: info.version,
            download_url: if had_update {
                info.download_url
            } else {
                String::new()
            },
            sha256: info.sha256,
            changelog: if had_update {
                info.changelog
            } else {
                Vec::new()
            },
            tag: info.tag,
            cached: false,
        })
    })
}
