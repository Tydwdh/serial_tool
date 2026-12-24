use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, ParentElement, Role, SharedString, Stateful,
    Styled, Window, div, prelude::*, px, relative,
};
use tool_ui::components::{ghost_button, icon_button, mini_button, section_title};
use tool_ui::icons;
use tool_ui::sliding::{SlidingStyle, attach_sliding_indicator};
use tool_ui::theme::{BORDER, BORDER_SUBTLE, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY};

use crate::WorkbenchApp;
use crate::app::helpers::{fade_in_element, rise_in_element, tooltip_view};
use crate::app::titlebar::effective_titlebar_height;
use crate::app::types::{OverlayPage, SettingsCategory, WindowConfirm};
use crate::config;

impl WorkbenchApp {
    pub(crate) fn render_overlay(
        &mut self,
        page: OverlayPage,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, body) = match page {
            OverlayPage::Settings => ("设置", self.settings_overlay_body(cx).into_any_element()),
            OverlayPage::Plugins => ("插件", self.plugins_overlay_body(cx).into_any_element()),
        };
        let top = px(effective_titlebar_height(window));
        div()
            .absolute()
            .top(top)
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .justify_center()
            .child(fade_in_element(
                "overlay-backdrop-in",
                div()
                    .id("overlay-backdrop")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(tool_ui::theme::a(0x00000099))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_overlay(window, cx);
                    })),
                180,
            ))
            .child(rise_in_element(
                "overlay-card-in",
                div()
                    .relative()
                    .occlude()
                    .flex()
                    .flex_col()
                    .w(px(780.))
                    .max_w(relative(0.94))
                    .h(px(640.))
                    .max_h(relative(0.92))
                    .rounded(px(14.))
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
                    .border_1()
                    .border_color(tool_ui::theme::c(BORDER))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(46.))
                            .flex_shrink_0()
                            .px(px(16.))
                            .border_b_1()
                            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                            .child(
                                div()
                                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                                    .text_size(px(13.))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                                    .child(title),
                            )
                            .child(self.overlay_close_button(cx)),
                    )
                    .child(body)
                    .when_some(self.overlay_status_footer(), |el, footer| el.child(footer)),
                240,
                14.0,
            ))
            .into_any_element()
    }

    fn overlay_close_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button(
            "overlay-close",
            icons::CLOSE,
            false,
            cx.listener(|this, _, window, cx| {
                this.close_overlay(window, cx);
            }),
        )
        .aria_label("关闭插件与设置浮层")
        .tooltip(tooltip_view("关闭浮层（Esc）".to_owned()))
    }

    fn select_settings_category(
        &mut self,
        category: SettingsCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_category != category {
            self.settings_category = category;
            self.focus_root(window, cx);
        }
        cx.notify();
    }

    fn settings_nav_item(
        &self,
        category: SettingsCategory,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.settings_category == category;
        let id = format!("settings-nav-{:?}", category);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(if active {
                format!("{}设置，当前", category.label())
            } else {
                format!("切换到{}设置", category.label())
            })
            .px(px(10.))
            .py(px(7.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font(tool_ui::theme::ui_font(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            }))
            .when(active, |el| el.text_color(tool_ui::theme::c(TEXT_PRIMARY)))
            .when(!active, |el| {
                el.text_color(tool_ui::theme::c(TEXT_MUTED)).hover(|style| {
                    style
                        .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                        .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                })
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_settings_category(category, window, cx);
            }))
            .child(category.label())
    }

    pub(crate) fn settings_overlay_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let cat_key = SharedString::from(format!("settings-cat-in-{:?}", self.settings_category));
        let active_nav = SettingsCategory::ALL
            .iter()
            .position(|cat| *cat == self.settings_category)
            .map(|idx| (idx, idx as u64));
        let nav_items: Vec<AnyElement> = SettingsCategory::ALL
            .into_iter()
            .map(|category| self.settings_nav_item(category, cx).into_any_element())
            .collect();
        let nav_list = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w(px(132.))
            .flex_shrink_0()
            .p(px(10.))
            .border_r_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .bg(tool_ui::theme::a(0xFFFFFF03));
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .child(attach_sliding_indicator(
                "settings-nav-list",
                nav_list,
                active_nav,
                SlidingStyle::nav_pill(),
                nav_items,
            ))
            .child(
                div()
                    .id("settings-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .child(rise_in_element(
                        cat_key,
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(match self.settings_category {
                                SettingsCategory::Workspace => {
                                    self.settings_workspace(cx).into_any_element()
                                }
                                SettingsCategory::Appearance => {
                                    self.settings_appearance(cx).into_any_element()
                                }
                                SettingsCategory::Network => {
                                    self.settings_network(cx).into_any_element()
                                }
                                SettingsCategory::Data => self.settings_data(cx).into_any_element(),
                                SettingsCategory::Plugins => {
                                    self.settings_plugins(cx).into_any_element()
                                }
                                SettingsCategory::About => {
                                    self.settings_about(cx).into_any_element()
                                }
                            }),
                        220,
                        8.0,
                    )),
            )
    }

    pub(crate) fn config_path_row(
        &self,
        label: impl Into<SharedString>,
        path: PathBuf,
        is_file: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let label: SharedString = label.into();
        let path_text = path.display().to_string();
        let open_dir = if is_file {
            path.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| path.clone())
        } else {
            path.clone()
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                            .text_color(tool_ui::theme::c(TEXT_MUTED))
                            .truncate()
                            .child(path_text.clone()),
                    ),
            )
            .child(self.config_path_actions(label, path_text, open_dir, cx))
    }

    fn config_path_actions(
        &self,
        label: SharedString,
        path_text: String,
        open_dir: PathBuf,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let copy_label = label.clone();
        let copy_id = format!("config-copy:{label}");
        let open_id = format!("config-open:{label}");
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(mini_button(
                copy_id,
                "复制",
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(path_text.clone()));
                    this.status_message = format!("已复制{copy_label}路径");
                    cx.notify();
                }),
            ))
            .child(mini_button(
                open_id,
                "打开",
                false,
                cx.listener(move |this, _, _, cx| {
                    let _ = std::fs::create_dir_all(&open_dir);
                    if let Err(error) = open::that(&open_dir) {
                        this.status_message = format!("打开{label}失败：{error}");
                    }
                    cx.notify();
                }),
            ))
    }

    pub(crate) fn window_confirm_armed(&self, action: WindowConfirm) -> bool {
        self.window_state
            .confirm
            .is_some_and(|(armed, at)| armed == action && at.elapsed() < Duration::from_secs(3))
    }

    pub(crate) fn arm_or_confirm_window_action(
        &mut self,
        action: WindowConfirm,
        pending_message: &'static str,
    ) -> bool {
        if self.window_confirm_armed(action) {
            self.window_state.confirm = None;
            true
        } else {
            self.window_state.confirm = Some((action, Instant::now()));
            self.status_message = pending_message.to_owned();
            false
        }
    }

    pub(crate) fn tick_window_confirm(&mut self) -> bool {
        let expired = self
            .window_state
            .confirm
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(3));
        if expired {
            self.window_state.confirm = None;
        }
        expired
    }

    pub(crate) fn reset_workspace_layout(&mut self, cx: &mut Context<Self>) {
        self.ssh_panel
            .update(cx, |panel, cx| panel.disconnect_panel(cx));
        self.apply_ssh_deferred(cx);
        self.leave_ssh_mode_after_hide();
        self.close_sender_history(cx);
        self.dock.reset();
        self.layout_menu.open = false;
        self.layout_menu.closed_at = Some(Instant::now());
        self.dragging_tab = None;
        self.resize = None;
        self.return_focus = None;
        self.persist();
        self.status_message = "已恢复默认布局".to_owned();
    }

    pub(crate) fn settings_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = config::legacy_workspace_path().unwrap_or_default();
        let (gpui_path, instance_row) = {
            let session = self.config_session.borrow();
            (
                session.shared_path().to_path_buf(),
                session
                    .instance_info()
                    .map(|(slot, path)| (slot, path.to_path_buf())),
            )
        };
        let mut container = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("配置与工作区"))
            .child(self.config_path_row("旧版配置 workspace.json（迁移源）", workspace, true, cx))
            .child(self.config_path_row("GPUI 配置 gpui-workspace.json", gpui_path, true, cx));
        if let Some((slot, instance_path)) = instance_row {
            container = container.child(self.config_path_row(
                format!("当前实例 #{slot} 状态"),
                instance_path,
                true,
                cx,
            ));
        }
        container
            .child(self.config_path_row("插件目录", config::user_plugins_dir(), false, cx))
            .child(self.config_path_row("主题目录", config::user_themes_dir(), false, cx))
            .child(self.config_path_row("插件配置目录", config::plugin_config_dir(), false, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(ghost_button(
                        "settings-reset-layout",
                        None,
                        if self.window_confirm_armed(WindowConfirm::ResetLayout) {
                            "确认恢复默认布局"
                        } else {
                            "恢复默认布局"
                        },
                        cx.listener(|this, _, _, cx| {
                            if this.arm_or_confirm_window_action(
                                WindowConfirm::ResetLayout,
                                "再次点击“确认恢复默认布局”以重置面板位置",
                            ) {
                                this.reset_workspace_layout(cx);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child("仅重置面板位置，不修改主题、串口和插件状态"),
                    ),
            )
    }

    pub(crate) fn settings_network(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current_proxy = if self.settings.network_proxy_url.trim().is_empty() {
            "未设置（使用系统/环境代理或直连）".to_owned()
        } else {
            self.settings.network_proxy_url.clone()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("网络代理"))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("市场刷新与自动更新使用该代理；留空时使用系统/环境代理或直连。"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(self.input_box(self.proxy_input.clone(), px(520.), cx)),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("当前：{current_proxy}")),
            )
    }
}
