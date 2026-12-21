use super::*;

const DEFAULT_THEME_CHOICE_ID: &str = "__nebula_default__";

impl Showcase {
    pub(crate) fn render_overlay(
        &mut self,
        page: OverlayPage,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, body) = match page {
            OverlayPage::Settings => ("设置", self.settings_overlay_body(cx).into_any_element()),
            OverlayPage::Plugins => ("插件", self.plugins_overlay_body(cx).into_any_element()),
        };
        let top = px(TITLEBAR_HEIGHT);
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
                140,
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
                190,
                10.0,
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

    pub(crate) fn settings_overlay_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .w(px(132.))
                    .flex_shrink_0()
                    .p(px(10.))
                    .border_r_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .bg(tool_ui::theme::a(0xFFFFFF03))
                    .children(SettingsCategory::ALL.into_iter().map(|category| {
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
                            .when(active, |el| {
                                el.bg(tool_ui::theme::c(tool_ui::theme::BG_SELECTED))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            })
                            .when(!active, |el| el.text_color(tool_ui::theme::c(TEXT_MUTED)))
                            .hover(|style| {
                                style
                                    .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_settings_category(category, window, cx);
                            }))
                            .child(category.label())
                    })),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .child(match self.settings_category {
                        SettingsCategory::Workspace => {
                            self.settings_workspace(cx).into_any_element()
                        }
                        SettingsCategory::Appearance => {
                            self.settings_appearance(cx).into_any_element()
                        }
                        SettingsCategory::Network => self.settings_network(cx).into_any_element(),
                        SettingsCategory::Data => self.settings_data(cx).into_any_element(),
                        SettingsCategory::Plugins => self.settings_plugins(cx).into_any_element(),
                        SettingsCategory::About => self.settings_about(cx).into_any_element(),
                    }),
            )
    }

    pub(crate) fn config_path_row(
        &self,
        label: &'static str,
        path: PathBuf,
        is_file: bool,
        cx: &mut Context<Self>,
    ) -> Div {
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
                            .child(label),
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
        label: &'static str,
        path_text: String,
        open_dir: PathBuf,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(mini_button(
                format!("config-copy:{label}"),
                "复制",
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(path_text.clone()));
                    this.status_message = format!("已复制{label}路径");
                    cx.notify();
                }),
            ))
            .child(mini_button(
                format!("config-open:{label}"),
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
        let gpui_path = layout::layout_path();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("配置与工作区"))
            .child(self.config_path_row("旧版配置 workspace.json（迁移源）", workspace, true, cx))
            .child(self.config_path_row("GPUI 配置 gpui-workspace.json", gpui_path, true, cx))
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

    pub(crate) fn settings_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_dir = config::user_themes_dir();
        let _ = std::fs::create_dir_all(&theme_dir);
        let open_dir = theme_dir.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("界面主题"))
            .child(self.settings_theme_choices(&theme_dir, cx))
            .child(self.settings_theme_buttons(open_dir, cx))
            .child(section_title("等宽字体大小"))
            .child(self.settings_font_size_row(cx))
    }

    fn settings_theme_choices(&self, theme_dir: &Path, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = std::iter::once(tool_ui::theme::ThemeChoice {
            id: DEFAULT_THEME_CHOICE_ID.to_owned(),
            name: "Nebula 默认".to_owned(),
            path: None,
            builtin: true,
        })
        .chain(tool_ui::theme::discover_themes(theme_dir));
        let current = self.settings.theme_path.clone();
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(choices.enumerate().map(|(index, choice)| {
                let value = choice
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| choice.id.clone());
                let selected = if current.is_none() {
                    choice.id == DEFAULT_THEME_CHOICE_ID
                } else {
                    current.as_deref() == Some(value.as_str())
                };
                div()
                    .id(("theme-choice", index))
                    .role(Role::Button)
                    .aria_label(if selected {
                        format!("{}，当前主题", choice.name)
                    } else {
                        format!("切换到主题 {}", choice.name)
                    })
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if selected {
                        tool_ui::theme::c(ACCENT)
                    } else {
                        tool_ui::theme::c(BORDER_SUBTLE)
                    })
                    .bg(if selected {
                        tool_ui::theme::accent_with_alpha(0.12)
                    } else {
                        tool_ui::theme::c(tool_ui::theme::BG_INPUT)
                    })
                    .text_size(px(11.))
                    .text_color(if selected {
                        tool_ui::theme::c(TEXT_PRIMARY)
                    } else {
                        tool_ui::theme::c(TEXT_SECONDARY)
                    })
                    .hover(|style| style.border_color(tool_ui::theme::c(BORDER_STRONG)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if value == DEFAULT_THEME_CHOICE_ID {
                            tool_ui::theme::reset_theme();
                            this.settings.theme_path = None;
                            this.status_message = "已应用默认主题：Nebula".to_owned();
                            this.persist();
                        } else {
                            this.apply_theme_and_persist(&value);
                        }
                        cx.notify();
                    }))
                    .child(choice.name)
            }))
    }

    fn settings_theme_buttons(
        &self,
        open_dir: PathBuf,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(ghost_button(
                "theme-default",
                None,
                "恢复默认主题",
                cx.listener(|this, _, _, cx| {
                    tool_ui::theme::reset_theme();
                    this.settings.theme_path = None;
                    this.persist();
                    this.status_message = "已恢复默认主题".to_owned();
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "theme-refresh",
                None,
                "刷新列表",
                cx.listener(|this, _, _, cx| {
                    let count =
                        1 + tool_ui::theme::discover_themes(&config::user_themes_dir()).len();
                    this.status_message = format!("已刷新主题列表，共 {count} 个主题");
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "theme-open-dir",
                None,
                "打开主题目录",
                cx.listener(move |this, _, _, cx| {
                    let _ = std::fs::create_dir_all(&open_dir);
                    if let Err(error) = open::that(&open_dir) {
                        this.status_message = format!("打开主题目录失败：{error}");
                    }
                    cx.notify();
                }),
            ))
    }

    fn settings_font_size_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                mini_button(
                    "font-minus",
                    "−",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_font_size(this.settings.monospace_font_size - 1.0);
                        cx.notify();
                    }),
                )
                .aria_label("减小等宽字体"),
            )
            .child(
                div()
                    .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                    .text_size(px(12.))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(format!("{:.0}px", self.settings.monospace_font_size)),
            )
            .child(
                mini_button(
                    "font-plus",
                    "+",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_font_size(this.settings.monospace_font_size + 1.0);
                        cx.notify();
                    }),
                )
                .aria_label("增大等宽字体"),
            )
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

    pub(crate) fn set_font_size(&mut self, size: f32) {
        self.settings.monospace_font_size =
            size.clamp(config::MIN_FONT_SIZE, config::MAX_FONT_SIZE);
        self.terminal_invalidate_text_metrics();
        self.terminal.scroll.remeasure();
        self.logs.scroll.remeasure();
        self.terminal.row_bounds.borrow_mut().clear();
        self.logs.row_bounds.borrow_mut().clear();
        self.persist();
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

    pub(crate) fn settings_data(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let merge = self.settings.terminal_merge_window_ms;
        let terminal_max = self.settings.terminal_max_entries;
        let log_max = self.settings.log_max_entries;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(section_title("终端与日志数据"))
            .child(self.settings_merge_window_row(merge, cx))
            .child(self.settings_terminal_limit_row(terminal_max, cx))
            .child(self.settings_log_limit_row(log_max, cx))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child("超出保留条数后丢弃最旧条目；这些设置即时生效并保存。"),
            )
    }

    fn settings_merge_window_row(&self, merge: u64, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("终端空闲结束阈值"),
            )
            .child(
                mini_button(
                    "merge-minus",
                    "-5ms",
                    false,
                    cx.listener(|this, _, _, cx| {
                        let value = this.settings.terminal_merge_window_ms.saturating_sub(5);
                        this.set_merge_window(value);
                        cx.notify();
                    }),
                )
                .aria_label("减少终端空闲结束阈值 5ms"),
            )
            .child(value_label(format!("{merge} ms")))
            .child(
                mini_button(
                    "merge-plus",
                    "+5ms",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_merge_window(this.settings.terminal_merge_window_ms + 5);
                        cx.notify();
                    }),
                )
                .aria_label("增加终端空闲结束阈值 5ms"),
            )
    }

    fn settings_terminal_limit_row(
        &self,
        terminal_max: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("终端保留条数"),
            )
            .child(
                mini_button(
                    "term-limit-minus",
                    "-500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        let value = this.settings.terminal_max_entries.saturating_sub(500);
                        this.set_terminal_limit(value);
                        cx.notify();
                    }),
                )
                .aria_label("减少终端保留条数 500"),
            )
            .child(value_label(format!("{terminal_max}")))
            .child(
                mini_button(
                    "term-limit-plus",
                    "+500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_terminal_limit(this.settings.terminal_max_entries + 500);
                        cx.notify();
                    }),
                )
                .aria_label("增加终端保留条数 500"),
            )
    }

    fn settings_log_limit_row(&self, log_max: usize, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .w(px(150.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                    .child("日志保留条数"),
            )
            .child(
                mini_button(
                    "log-limit-minus",
                    "-500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        let value = this.settings.log_max_entries.saturating_sub(500);
                        this.set_log_limit(value);
                        cx.notify();
                    }),
                )
                .aria_label("减少日志保留条数 500"),
            )
            .child(value_label(format!("{log_max}")))
            .child(
                mini_button(
                    "log-limit-plus",
                    "+500",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_log_limit(this.settings.log_max_entries + 500);
                        cx.notify();
                    }),
                )
                .aria_label("增加日志保留条数 500"),
            )
    }

    pub(crate) fn set_merge_window(&mut self, value: u64) {
        self.settings.terminal_merge_window_ms =
            value.clamp(config::MIN_MERGE_WINDOW_MS, config::MAX_MERGE_WINDOW_MS);
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMergeWindow {
            ms: self.settings.terminal_merge_window_ms,
        });
        self.persist();
    }

    pub(crate) fn set_terminal_limit(&mut self, value: usize) {
        self.settings.terminal_max_entries = value.clamp(config::MIN_ENTRIES, config::MAX_ENTRIES);
        self.terminal.set_limits(self.settings.terminal_max_entries);
        self.terminal.dirty_visible = true;
        self.terminal.rebuild_visible();
        let _ = self.workbench.dispatch(AppCommand::SetTerminalMaxEntries {
            max: self.settings.terminal_max_entries,
        });
        self.persist();
    }

    pub(crate) fn set_log_limit(&mut self, value: usize) {
        self.settings.log_max_entries = value.clamp(config::MIN_ENTRIES, config::MAX_ENTRIES);
        self.logs.set_limits(self.settings.log_max_entries);
        self.logs.dirty_visible = true;
        self.logs.rebuild_visible();
        self.persist();
    }
}
