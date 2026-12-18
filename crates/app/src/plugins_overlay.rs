use super::*;

impl Showcase {
    pub(crate) fn plugins_overlay_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let installed_tab = self.plugins_tab == 0;
        let plugins = self.workbench.query_plugins();
        let plugin_ids: Vec<String> = self.workbench.plugin_ids();
        let root_dir = config::user_plugins_dir();
        let root_text = root_dir.display().to_string();
        let open_root = root_dir.clone();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.plugins_overlay_header(installed_tab, open_root, cx))
            .child(
                div()
                    .id("plugins-overlay-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .when(installed_tab, |el| {
                        el.children(self.plugins_installed_cards(&plugins, &root_text, cx))
                    })
                    .when(!installed_tab, |el| {
                        el.children(self.plugins_market_cards(&plugin_ids, cx))
                    }),
            )
    }

    fn plugins_overlay_header(
        &self,
        installed_tab: bool,
        open_root: PathBuf,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(42.))
            .flex_shrink_0()
            .px(px(16.))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(chip(
                "plugins-tab-installed",
                "已安装",
                installed_tab,
                cx.listener(|this, _, _, cx| {
                    this.plugins_tab = 0;
                    cx.notify();
                }),
            ))
            .child(chip(
                "plugins-tab-market",
                "插件市场",
                !installed_tab,
                cx.listener(|this, _, _, cx| {
                    this.plugins_tab = 1;
                    cx.notify();
                }),
            ))
            .child(div().flex_1())
            .when(installed_tab, |el| el.child(self.plugins_reload_button(cx)))
            .when(!installed_tab, |el| {
                el.child(self.market_refresh_button(cx))
            })
            .child(self.plugins_open_dir_button(open_root, cx))
    }

    fn plugins_reload_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        ghost_button(
            "plugins-reload",
            None,
            "重新扫描",
            cx.listener(|this, _, _, cx| {
                if let Err(error) = this.workbench.dispatch(AppCommand::ReloadPlugins) {
                    this.status_message = error.to_string();
                }
                this.status_message = "正在重新扫描插件…".to_owned();
                cx.notify();
            }),
        )
    }

    fn market_refresh_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        ghost_button(
            "market-refresh",
            None,
            if self.market.refreshing {
                "刷新中…"
            } else {
                "刷新市场"
            },
            cx.listener(|this, _, _, cx| {
                this.start_marketplace_refresh();
                cx.notify();
            }),
        )
    }

    fn plugins_open_dir_button(
        &self,
        open_root: PathBuf,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        ghost_button(
            "plugins-open-dir",
            None,
            "打开目录",
            cx.listener(move |this, _, _, cx| {
                let _ = std::fs::create_dir_all(&open_root);
                if let Err(error) = open::that(&open_root) {
                    this.status_message = format!("打开插件目录失败：{error}");
                }
                cx.notify();
            }),
        )
    }

    fn plugins_installed_cards(
        &self,
        plugins: &tool_application::query::PluginView,
        root_text: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut cards: Vec<AnyElement> = Vec::new();
        cards.push(
            div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(format!("插件目录：{root_text}"))
                .into_any_element(),
        );
        for diagnostic in &plugins.diagnostics {
            cards.push(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(tool_ui::theme::a(0xF6C45314))
                    .border_1()
                    .border_color(tool_ui::theme::c(AMBER))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(AMBER))
                    .child(format!(
                        "{} [{}] {}",
                        diagnostic.code, diagnostic.path, diagnostic.message
                    ))
                    .into_any_element(),
            );
        }
        if plugins.summaries.is_empty() {
            cards.push(
                div()
                    .p(px(14.))
                    .rounded(px(9.))
                    .border_1()
                    .border_dashed()
                    .border_color(tool_ui::theme::c(BORDER_STRONG))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("未发现插件。点击「打开目录」放入插件后重新扫描。")
                    .into_any_element(),
            );
        }
        for summary in &plugins.summaries {
            cards.push(self.plugin_card(summary, cx));
        }
        cards
    }

    fn plugins_market_cards(
        &self,
        plugin_ids: &[String],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut cards: Vec<AnyElement> = Vec::new();
        if self.market.refreshing {
            cards.push(
                div()
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("正在刷新插件市场索引…")
                    .into_any_element(),
            );
        }
        if let Some(error) = &self.market.error {
            cards.push(
                div()
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(tool_ui::theme::a(0xF8717114))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(RED))
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        if let Some(view) = &self.market.view {
            cards.push(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!(
                        "索引更新：{} · {} 个插件",
                        view.updated,
                        view.plugins.len()
                    ))
                    .into_any_element(),
            );
            for plugin in &view.plugins {
                let installed = plugin_ids.contains(&plugin.id);
                let installing = self.market.installing_ids.contains(&plugin.id);
                let progress = self.market.progress.get(&plugin.id).copied().unwrap_or(0.0);
                cards.push(self.market_card(plugin, installed, installing, progress, cx));
            }
        } else if !self.market.refreshing && self.market.error.is_none() {
            cards.push(
                div()
                    .p(px(14.))
                    .rounded(px(9.))
                    .border_1()
                    .border_dashed()
                    .border_color(tool_ui::theme::c(BORDER_STRONG))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("尚未加载市场索引，点击右上角「刷新市场」。")
                    .into_any_element(),
            );
        }
        cards
    }

    pub(crate) fn plugin_card(
        &self,
        summary: &PluginSummaryView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = matches!(
            summary.state,
            PluginStateView::Enabled | PluginStateView::Running | PluginStateView::Finished
        );
        let actions = self.plugin_card_actions(summary, active, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.plugin_card_header(summary, actions))
            .when_some(summary.description.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                        .child(text),
                )
            })
            .when_some(summary.last_error.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(RED))
                        .child(text),
                )
            })
            .child(
                div()
                    .text_size(px(10.))
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(summary.path.clone()),
            )
            .into_any_element()
    }

    fn plugin_card_actions(
        &self,
        summary: &PluginSummaryView,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let confirm_uninstall =
            self.plugin_confirm_uninstall.as_deref() == Some(summary.id.as_str());
        let mut actions = vec![
            self.plugin_toggle_button(summary, active, cx),
            self.plugin_reload_button(summary, cx),
            self.plugin_uninstall_button(summary, confirm_uninstall, cx),
            self.plugin_open_dir_button(summary, cx),
        ];
        for command in &summary.contributes.commands {
            let plugin_id = summary.id.clone();
            let command_id = command.id.clone();
            actions.push(
                mini_button(
                    format!("plugin-command:{}:{}", summary.id, command.id),
                    command.title.clone(),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        if let Err(error) =
                            this.workbench.dispatch(AppCommand::ExecutePluginCommand {
                                plugin_id: plugin_id.clone(),
                                command_id: command_id.clone(),
                                context: serde_json::json!({ "origin": "plugins_panel" }),
                            })
                        {
                            this.status_message = error.to_string();
                        }
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        actions
    }

    fn plugin_toggle_button(
        &self,
        summary: &PluginSummaryView,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plugin_id = summary.id.clone();
        mini_button(
            format!("plugin-toggle:{}", summary.id),
            if active { "禁用" } else { "启用" },
            false,
            cx.listener(move |this, _, _, cx| {
                this.set_plugin_enabled(&plugin_id, !active);
                cx.notify();
            }),
        )
        .into_any_element()
    }

    fn plugin_reload_button(
        &self,
        summary: &PluginSummaryView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        mini_button(
            format!("plugin-reload:{}", summary.id),
            "重载",
            false,
            cx.listener(move |this, _, _, cx| {
                if let Err(error) = this.workbench.dispatch(AppCommand::ReloadPlugins) {
                    this.status_message = error.to_string();
                } else {
                    this.status_message = "正在重新加载插件…".to_owned();
                }
                cx.notify();
            }),
        )
        .into_any_element()
    }

    fn plugin_uninstall_button(
        &self,
        summary: &PluginSummaryView,
        confirm_uninstall: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plugin_id_uninstall = summary.id.clone();
        let plugin_id_confirm = summary.id.clone();
        mini_button(
            format!("plugin-uninstall:{}", summary.id),
            if confirm_uninstall {
                "确认卸载"
            } else {
                "卸载"
            },
            confirm_uninstall,
            cx.listener(move |this, _, _, cx| {
                if this.plugin_confirm_uninstall.as_deref() == Some(plugin_id_uninstall.as_str()) {
                    this.uninstall_plugin(&plugin_id_uninstall);
                    this.plugin_confirm_uninstall = None;
                } else {
                    this.plugin_confirm_uninstall = Some(plugin_id_confirm.clone());
                    this.status_message = format!("再次点击确认卸载 {}", plugin_id_confirm);
                }
                cx.notify();
            }),
        )
        .into_any_element()
    }

    fn plugin_open_dir_button(
        &self,
        summary: &PluginSummaryView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = PathBuf::from(&summary.path);
        let open_dir = if path.is_dir() {
            path
        } else {
            path.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        mini_button(
            format!("plugin-open-dir:{}", summary.id),
            "打开目录",
            false,
            cx.listener(move |this, _, _, cx| {
                if let Err(error) = open::that(&open_dir) {
                    this.status_message = format!("打开插件目录失败：{error}");
                }
                cx.notify();
            }),
        )
        .into_any_element()
    }

    fn plugin_card_header(
        &self,
        summary: &PluginSummaryView,
        actions: Vec<AnyElement>,
    ) -> impl IntoElement {
        let state_label = match summary.state {
            PluginStateView::Discovered => "已发现",
            PluginStateView::Enabled => "已启用",
            PluginStateView::Running => "运行中",
            PluginStateView::Finished => "已结束",
            PluginStateView::Failed => "失败",
            PluginStateView::Disabled => "已禁用",
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(12.5))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(summary.name.clone()),
            )
            .child(
                div()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(format!("v{} · {}", summary.version, summary.id)),
            )
            .child(badge(
                state_label,
                match summary.state {
                    PluginStateView::Failed => RED,
                    PluginStateView::Enabled | PluginStateView::Running => GREEN,
                    _ => TEXT_MUTED,
                },
                0xFFFFFF0A,
            ))
            .child(div().flex_1())
            .children(actions)
    }

    pub(crate) fn market_card(
        &self,
        plugin: &MarketplacePluginView,
        installed: bool,
        installing: bool,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.market_card_header(plugin, installed, installing, progress, cx))
            .when_some(plugin.description.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                        .child(text),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .when_some(plugin.author.clone(), |el, author| {
                        el.child(format!("作者：{author}"))
                    })
                    .when_some(plugin.category.clone(), |el, category| {
                        el.child(format!("分类：{category}"))
                    }),
            )
            .into_any_element()
    }

    fn market_card_header(
        &self,
        plugin: &MarketplacePluginView,
        installed: bool,
        installing: bool,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let plugin_id = plugin.id.clone();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(12.5))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(plugin.name.clone()),
            )
            .child(
                div()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(format!("v{} · {}", plugin.version, plugin.id)),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("{} KB", plugin.size / 1024)),
            )
            .child(div().flex_1())
            .when(installed, |el| el.child(badge("已安装", GREEN, 0x3DDC971A)))
            .when(installing, |el| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(AMBER))
                        .child(format!("安装中 {:.0}%", progress * 100.0)),
                )
            })
            .when(!installed && !installing, |el| {
                el.child(mini_button(
                    format!("market-install:{}", plugin.id),
                    "安装",
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.start_marketplace_install(&plugin_id);
                        cx.notify();
                    }),
                ))
            })
    }
}
