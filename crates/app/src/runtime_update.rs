use super::*;

impl Showcase {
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
        let Some(progress) = &self.update.download_progress_arc else {
            return false;
        };
        let raw = progress.load(Ordering::Relaxed) as f32 / 1000.0;
        if raw != self.update.download_progress {
            self.update.download_progress = raw;
            true
        } else {
            false
        }
    }

    fn poll_update_check_handle(&mut self) -> bool {
        let Some(handle) = self.update.check_handle.take() else {
            return false;
        };
        if !handle.is_finished() {
            self.update.check_handle = Some(handle);
            return false;
        }
        self.update.checking = false;
        match handle.join() {
            Ok(Ok(result)) => {
                if result.cached {
                    let newer = tool_updater::update_info::is_newer_version(
                        &result.version,
                        env!("CARGO_PKG_VERSION"),
                    );
                    self.update.latest_version = Some(result.version.clone());
                    self.update.update_available = newer;
                    if newer {
                        self.status_message =
                            "缓存提示有新版本，点击“检查更新”获取下载信息".to_owned();
                    }
                } else if result.download_url.is_empty() {
                    self.update.latest_version = Some(result.version);
                    self.status_message = "已是最新版本".to_owned();
                } else {
                    self.update.latest_version = Some(result.version);
                    self.update.changelog = result.changelog;
                    self.update.update_available = true;
                    self.update.expected_sha256 = Some(result.sha256);
                    self.update.download_url = Some(result.download_url);
                    self.update.error = None;
                    self.status_message = "发现新版本".to_owned();
                }
            }
            Ok(Err(error)) => {
                self.update.error = Some(error.clone());
                self.status_message = error;
            }
            Err(_) => {
                self.update.error = Some("检查更新线程异常退出".into());
            }
        }
        true
    }

    fn poll_update_download_handle(&mut self) -> bool {
        let Some(handle) = self.update.download_handle.take() else {
            return false;
        };
        if !handle.is_finished() {
            self.update.download_handle = Some(handle);
            return false;
        }
        self.update.downloading = false;
        self.update.download_progress_arc = None;
        match handle.join() {
            Ok(Ok(_)) => {
                self.update.download_progress = 1.0;
                self.update.downloaded = true;
                self.update.error = None;
                self.status_message = "更新包下载完成".to_owned();
            }
            Ok(Err(error)) => {
                self.update.error = Some(error.clone());
                self.status_message = error;
            }
            Err(_) => {
                self.update.error = Some("下载更新线程异常退出".into());
            }
        }
        true
    }

    fn maybe_start_update_check(&mut self) -> bool {
        let mut changed = false;
        if !self.update.auto_checked
            && !self.update.checking
            && self.update.check_handle.is_none()
            && self.update.error.is_none()
            && self.update.latest_version.is_none()
            && !self.update.force_check
        {
            self.update.auto_checked = true;
            self.start_update_check(false);
            changed = true;
        }
        if self.update.force_check && !self.update.checking && self.update.check_handle.is_none() {
            self.start_update_check(true);
            changed = true;
        }
        changed
    }

    pub(crate) fn start_update_check(&mut self, force: bool) {
        self.update.checking = true;
        self.update.force_check = false;
        self.update.error = None;
        if force {
            self.update.latest_version = None;
            self.update.update_available = false;
            self.update.downloaded = false;
            self.update.download_url = None;
            self.update.expected_sha256 = None;
            self.update.download_progress = 0.0;
            self.update.changelog.clear();
        }
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let network = self.network_settings();
        self.update.check_handle = Some(std::thread::spawn(move || {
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
                    &network,
                )
                .await?;
                let had_update =
                    tool_updater::update_info::is_newer_version(&info.version, &current_version);
                if let Err(error) =
                    tool_updater::write_check_cache(&info.version, had_update, &info.sha256)
                {
                    log::warn!("write_check_cache failed: {error}");
                }
                if !had_update {
                    return Ok(UpdateCheckResult {
                        version: info.version.clone(),
                        download_url: String::new(),
                        sha256: info.sha256.clone(),
                        changelog: Vec::new(),
                        cached: false,
                    });
                }
                Ok(UpdateCheckResult {
                    version: info.version.clone(),
                    download_url: info.download_url.clone(),
                    sha256: info.sha256.clone(),
                    changelog: info.changelog.clone(),
                    cached: false,
                })
            })
        }));
    }

    pub(crate) fn force_check_update(&mut self) {
        if self.update.checking {
            self.update.force_check = true;
            self.update.error = None;
            return;
        }
        if self.update.downloading {
            self.status_message = "正在下载更新，请稍候".to_owned();
            return;
        }
        self.update.force_check = true;
        self.update.error = None;
        self.update.latest_version = None;
        self.update.update_available = false;
        self.update.downloaded = false;
        self.update.download_url = None;
        self.update.expected_sha256 = None;
        self.update.changelog.clear();
    }

    pub(crate) fn start_update_download(&mut self) {
        if self.update.downloading || self.update.downloaded {
            return;
        }
        let Some(url) = self.update.download_url.clone() else {
            self.update.error = Some("无下载 URL".into());
            return;
        };
        let Some(expected_sha256) = self.update.pinned_sha256().map(str::to_owned) else {
            self.update.error = Some("更新清单未提供合法的包摘要，已拒绝下载".into());
            return;
        };
        self.update.downloading = true;
        self.update.download_progress = 0.0;
        self.update.error = None;
        let progress = Arc::new(AtomicU64::new(0));
        let progress_clone = progress.clone();
        let network = self.network_settings();
        self.update.download_handle = Some(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("创建 tokio runtime 失败：{error}"))?;
            runtime.block_on(tool_updater::download_update_with_network_settings(
                &url,
                &network,
                move |downloaded, total| {
                    let pct = if total > 0 {
                        ((downloaded as f64 / total as f64) * 1000.0) as u64
                    } else {
                        0
                    };
                    progress_clone.store(pct, Ordering::Relaxed);
                },
                &expected_sha256,
            ))
        }));
        self.update.download_progress_arc = Some(progress);
    }

    pub(crate) fn restart_for_update(&mut self) -> bool {
        let Some((version, sha256)) = self
            .update
            .latest_version
            .as_ref()
            .zip(self.update.pinned_sha256())
            .map(|(version, pin)| (version.clone(), pin.to_owned()))
        else {
            self.update.want_restart = false;
            self.update.error = Some("更新信息不完整，请重新下载更新".into());
            return false;
        };
        self.persist();
        if let Err(error) = tool_updater::write_update_manifest(&version, &sha256) {
            self.update.want_restart = false;
            self.update.error = Some(format!("写入更新标记失败：{error}"));
            return false;
        }
        let exe_path = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.update.want_restart = false;
                self.update.error = Some(format!("定位当前程序失败：{error}"));
                return false;
            }
        };
        if let Err(error) = tool_updater::launch_update_helper(&exe_path) {
            self.update.want_restart = false;
            self.update.error = Some(format!("启动更新助手失败：{error}"));
            return false;
        }
        std::process::exit(0);
    }

    pub(crate) fn apply_theme_and_persist(&mut self, choice: &str) {
        match apply_theme_choice(choice) {
            Ok(()) => {
                self.settings.theme_path = Some(choice.to_owned());
                self.terminal_invalidate_text_metrics();
                self.status_message = format!("已应用主题：{choice}");
                self.persist();
            }
            Err(error) => {
                self.status_message = format!("加载主题失败：{error}");
            }
        }
    }
}
