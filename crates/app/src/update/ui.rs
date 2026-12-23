//! 软件更新界面：顶栏更新入口、关于页更新卡片与自动检查开关。
//!
//! 状态机与安装流程在 `crate::update::runtime`，本模块只负责呈现与转发动作。

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};
#[cfg(not(target_os = "linux"))]
use gpui::{Div, FontWeight, Role, prelude::*, relative};
use tool_ui::components::section_title;
#[cfg(not(target_os = "linux"))]
use tool_ui::components::{checkbox, ghost_button, primary_button};
#[cfg(not(target_os = "linux"))]
use tool_ui::icons::{self, icon};
#[cfg(not(target_os = "linux"))]
use tool_ui::theme::{ACCENT, AMBER, GREEN, RED, TEXT_MUTED, TEXT_PRIMARY};
use tool_ui::theme::{BORDER_SUBTLE, TEXT_SECONDARY};

use crate::WorkbenchApp;
#[cfg(not(target_os = "linux"))]
use crate::app::helpers::format_bytes;
#[cfg(not(target_os = "linux"))]
use crate::app::types::{OverlayPage, SettingsCategory};
#[cfg(not(target_os = "linux"))]
use crate::update::runtime::UpdatePhase;

#[cfg(not(target_os = "linux"))]
impl WorkbenchApp {
    fn update_release_url(&self) -> Option<String> {
        let version = self.update.latest_version.as_deref()?;
        let tag = self
            .update
            .latest_tag
            .clone()
            .filter(|tag| valid_release_tag(tag))
            .unwrap_or_else(|| format!("v{}", version.trim_start_matches(['v', 'V'])));
        if !valid_release_tag(&tag) {
            return None;
        }
        let repo = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
        Some(format!("{repo}/releases/tag/{tag}"))
    }

    fn open_update_release_notes(&mut self, cx: &mut Context<Self>) {
        match self.update_release_url() {
            Some(url) => {
                if let Err(error) = open::that(url) {
                    self.status_message = format!("打开更新日志失败：{error}");
                }
            }
            None => self.status_message = "没有可打开的更新日志".to_owned(),
        }
        cx.notify();
    }

    fn update_card_header(&self, phase: UpdatePhase) -> (String, String, u32) {
        let latest = self.update.latest_version.clone().unwrap_or_default();
        let progress = (self.update.download_progress.clamp(0.0, 1.0) * 100.0).round();
        let error = self.update.error.clone().unwrap_or_default();
        match phase {
            UpdatePhase::Idle => (
                "尚未检查更新".to_owned(),
                format!("当前版本 v{}", env!("CARGO_PKG_VERSION")),
                TEXT_SECONDARY,
            ),
            UpdatePhase::Checking => (
                "正在检查更新…".to_owned(),
                "正在从发布渠道获取最新版本信息".to_owned(),
                ACCENT,
            ),
            UpdatePhase::UpToDate => (
                format!("已是最新版本 v{latest}"),
                "当前版本已是最新，无需更新".to_owned(),
                GREEN,
            ),
            UpdatePhase::Available => (
                format!("发现新版本 v{latest}"),
                "下载后自动校验 SHA-256，确认无误再安装".to_owned(),
                ACCENT,
            ),
            UpdatePhase::Downloading => (
                format!("正在下载更新 v{latest}"),
                Self::update_download_subtitle(
                    self.update.download_downloaded,
                    self.update.download_total,
                    progress,
                ),
                ACCENT,
            ),
            UpdatePhase::DownloadError => (
                format!("更新下载失败 v{latest}"),
                if error.is_empty() {
                    "下载失败，请重试".to_owned()
                } else {
                    error
                },
                RED,
            ),
            UpdatePhase::Downloaded => (
                format!("更新已就绪 v{latest}"),
                "更新包已下载并校验，重启后自动安装".to_owned(),
                GREEN,
            ),
            UpdatePhase::Installing => (
                "正在准备重启安装…".to_owned(),
                format!("将更新到 v{latest}，应用会自动退出并重新启动"),
                AMBER,
            ),
            UpdatePhase::InstallError => (
                "安装更新失败".to_owned(),
                if error.is_empty() {
                    "无法启动更新助手，请重试".to_owned()
                } else {
                    error
                },
                RED,
            ),
            UpdatePhase::CheckError => (
                "检查更新失败".to_owned(),
                if error.is_empty() {
                    "无法获取更新信息，请检查网络".to_owned()
                } else {
                    error
                },
                RED,
            ),
        }
    }

    fn update_progress_view(progress: f32, accent: u32) -> Div {
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .h(px(7.))
                    .rounded_full()
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(progress))
                            .rounded_full()
                            .bg(tool_ui::theme::c(accent)),
                    ),
            )
            .child(
                div()
                    .w(px(38.))
                    .text_right()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(accent))
                    .child(format!("{:.0}%", progress * 100.0)),
            )
    }

    fn update_changelog_view(&self) -> Option<Div> {
        if self.update.changelog.is_empty() {
            return None;
        }
        let version = self.update.latest_version.clone().unwrap_or_default();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(10.))
                .rounded(px(8.))
                .bg(tool_ui::theme::a(0xFFFFFF06))
                .child(
                    div()
                        .text_size(px(10.5))
                        .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                        .child(format!("v{version} 更新内容")),
                )
                .children(self.update.changelog.iter().take(6).map(|line| {
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_size(px(10.5))
                        .line_height(px(16.))
                        .text_color(tool_ui::theme::c(TEXT_MUTED))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(tool_ui::theme::c(ACCENT))
                                .child("•"),
                        )
                        .child(line.clone())
                })),
        )
    }

    fn update_check_action(&self, phase: UpdatePhase, cx: &mut Context<Self>) -> Div {
        div().child(primary_button(
            "update-check",
            icons::REFRESH,
            if phase == UpdatePhase::CheckError {
                "重试检查"
            } else {
                "检查更新"
            },
            cx.listener(|this, _, _, cx| {
                this.force_check_update();
                cx.notify();
            }),
        ))
    }

    fn update_download_actions(&self, phase: UpdatePhase, cx: &mut Context<Self>) -> Div {
        let row = div().flex().items_center().gap(px(8.));
        match phase {
            UpdatePhase::Available => row
                .child(primary_button(
                    "update-download",
                    icons::REFRESH,
                    "下载更新",
                    cx.listener(|this, _, _, cx| {
                        this.start_update_download();
                        cx.notify();
                    }),
                ))
                .child(ghost_button(
                    "update-recheck",
                    None,
                    "重新检查",
                    cx.listener(|this, _, _, cx| {
                        this.force_check_update();
                        cx.notify();
                    }),
                )),
            UpdatePhase::DownloadError => row
                .child(primary_button(
                    "update-retry",
                    icons::REFRESH,
                    "重试下载",
                    cx.listener(|this, _, _, cx| {
                        this.start_update_download();
                        cx.notify();
                    }),
                ))
                .child(ghost_button(
                    "update-check",
                    None,
                    "重新检查",
                    cx.listener(|this, _, _, cx| {
                        this.force_check_update();
                        cx.notify();
                    }),
                )),
            _ => row.child(ghost_button(
                "update-cancel",
                Some(icons::CLOSE),
                "取消下载",
                cx.listener(|this, _, _, cx| {
                    this.cancel_update_download();
                    cx.notify();
                }),
            )),
        }
    }

    fn update_install_actions(&self, phase: UpdatePhase, cx: &mut Context<Self>) -> Div {
        let (id, label) = if phase == UpdatePhase::InstallError {
            ("update-retry-install", "重试更新并重启")
        } else {
            ("update-restart", "更新并重启")
        };
        div().child(primary_button(
            id,
            icons::REFRESH,
            label,
            cx.listener(|this, _, _, cx| {
                this.request_update_restart();
                cx.notify();
            }),
        ))
    }

    fn update_card_actions(&self, cx: &mut Context<Self>) -> Div {
        let phase = self.update.phase;
        let mut row = div().flex().items_center().gap(px(8.));
        row = match phase {
            UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::CheckError => {
                row.child(self.update_check_action(phase, cx))
            }
            UpdatePhase::Available | UpdatePhase::Downloading | UpdatePhase::DownloadError => {
                row.child(self.update_download_actions(phase, cx))
            }
            UpdatePhase::Downloaded | UpdatePhase::InstallError => {
                row.child(self.update_install_actions(phase, cx))
            }
            UpdatePhase::Checking | UpdatePhase::Installing => row,
        };
        if self.update.latest_version.is_some() && self.update_release_url().is_some() {
            row = row.child(ghost_button(
                "update-notes",
                None,
                "查看更新日志",
                cx.listener(|this, _, _, cx| this.open_update_release_notes(cx)),
            ));
        }
        row
    }

    fn update_download_subtitle(downloaded: u64, total: u64, progress: f32) -> String {
        if total > 0 {
            format!(
                "已下载 {} / {}（{:.0}%）· 可随时取消",
                format_bytes(downloaded),
                format_bytes(total),
                progress * 100.0
            )
        } else {
            "正在接收更新包 · 可随时取消".to_owned()
        }
    }

    fn update_card_summary(title: String, subtitle: String, accent: u32) -> Div {
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded(px(8.))
                    .bg(tool_ui::theme::a(0xFFFFFF0C))
                    .child(icon(icons::REFRESH, 15.0, tool_ui::theme::c(accent))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .child(subtitle),
                    ),
            )
    }

    pub(crate) fn settings_about_update_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let phase = self.update.phase;
        let (title, subtitle, accent) = self.update_card_header(phase);
        let actionable = matches!(
            phase,
            UpdatePhase::Available
                | UpdatePhase::Downloading
                | UpdatePhase::Downloaded
                | UpdatePhase::InstallError
        );
        let border = if matches!(
            phase,
            UpdatePhase::CheckError | UpdatePhase::DownloadError | UpdatePhase::InstallError
        ) {
            tool_ui::theme::a(0xFF453A44)
        } else if actionable {
            tool_ui::theme::accent_with_alpha(0.30)
        } else {
            tool_ui::theme::c(BORDER_SUBTLE)
        };
        let bg = if actionable {
            tool_ui::theme::accent_with_alpha(0.05)
        } else {
            tool_ui::theme::a(0xFFFFFF04)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .child(Self::update_card_summary(title, subtitle, accent))
            .when(phase == UpdatePhase::Downloading, |el| {
                el.child(Self::update_progress_view(
                    self.update.download_progress,
                    ACCENT,
                ))
            })
            .when_some(self.update_changelog_view(), |el, notes| el.child(notes))
            .when(
                !matches!(phase, UpdatePhase::Checking | UpdatePhase::Installing),
                |el| el.child(self.update_card_actions(cx)),
            )
            .into_any_element()
    }

    pub(crate) fn settings_about_update_section(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("自动更新"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    .child(format!(
                                        "硬件调试工作台 v{}",
                                        env!("CARGO_PKG_VERSION")
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                                    .child(
                                        "每天自动检查一次；下载前需要点击确认，安装前校验 SHA-256",
                                    ),
                            ),
                    )
                    .child(checkbox(
                        "update-auto-check",
                        "自动检查更新",
                        self.settings.auto_check_updates,
                        cx.listener(|this, _, _, cx| {
                            this.toggle_auto_check_updates();
                            cx.notify();
                        }),
                    )),
            )
            .child(self.settings_about_update_card(cx))
            .into_any_element()
    }

    pub(crate) fn top_update_entry(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (label, color, bg_fill, border, icon_id) = match self.update.phase {
            UpdatePhase::Available => {
                let version = self.update.latest_version.clone().unwrap_or_default();
                (
                    format!("更新 v{version}"),
                    ACCENT,
                    tool_ui::theme::accent_with_alpha(0.12),
                    tool_ui::theme::accent_with_alpha(0.34),
                    icons::REFRESH,
                )
            }
            UpdatePhase::Downloading => (
                format!("下载 {:.0}%", self.update.download_progress * 100.0),
                ACCENT,
                tool_ui::theme::accent_with_alpha(0.08),
                tool_ui::theme::accent_with_alpha(0.24),
                icons::REFRESH,
            ),
            UpdatePhase::Downloaded => (
                "重启更新".to_owned(),
                GREEN,
                tool_ui::theme::a(0x30D15822),
                tool_ui::theme::a(0x30D15866),
                icons::PLAY,
            ),
            UpdatePhase::Installing => (
                "正在更新".to_owned(),
                AMBER,
                tool_ui::theme::a(0xFF9F0A1F),
                tool_ui::theme::a(0xFF9F0A55),
                icons::REFRESH,
            ),
            UpdatePhase::DownloadError | UpdatePhase::InstallError => (
                "更新失败".to_owned(),
                RED,
                tool_ui::theme::a(0xFF453A1F),
                tool_ui::theme::a(0xFF453A55),
                icons::REFRESH,
            ),
            _ => return None,
        };
        Some(
            div()
                .id("top-update")
                .role(Role::Button)
                .aria_label(format!("{label}，打开更新设置"))
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(9.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(bg_fill)
                .border_1()
                .border_color(border)
                .text_size(px(11.5))
                .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                .text_color(tool_ui::theme::c(color))
                .hover(|style| style.bg(tool_ui::theme::accent_with_alpha(0.18)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.settings_category = SettingsCategory::About;
                    this.show_overlay(OverlayPage::Settings, window, cx);
                }))
                .child(icon(icon_id, 12.0, tool_ui::theme::c(color)))
                .child(label)
                .into_any_element(),
        )
    }
}

#[cfg(not(target_os = "linux"))]
fn valid_release_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 80
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && !tag.contains("..")
}

#[cfg(target_os = "linux")]
impl WorkbenchApp {
    pub(crate) fn settings_about_update_section(&self, _cx: &mut Context<Self>) -> AnyElement {
        let _ = &self.update;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("自动更新"))
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(9.))
                    .bg(tool_ui::theme::a(0xFFFFFF04))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("自动更新仅用于 Windows 便携版；Ubuntu 版本请使用 apt / dpkg 升级。"),
            )
            .into_any_element()
    }

    pub(crate) fn top_update_entry(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        let _ = &self.update;
        None
    }
}
