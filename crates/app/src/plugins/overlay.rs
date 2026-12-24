use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*, px,
};
use tool_application::AppCommand;
use tool_application::query::{PluginStateView, PluginSummaryView};
use tool_ui::components::{badge, ghost_button, mini_button};
use tool_ui::controls::{empty_state_with_action, segmented_group, segmented_option};
use tool_ui::icons;
use tool_ui::theme::{
    AMBER, BORDER_SUBTLE, GREEN, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use crate::WorkbenchApp;
use crate::app::helpers::rise_in_element;
use crate::app::types::{OverlayPage, SettingsCategory};
use crate::config;

const PLUGIN_UNINSTALL_CONFIRM_WINDOW: Duration = Duration::from_secs(3);

fn plugin_uninstall_confirm_armed(pending: Option<&(String, Instant)>, plugin_id: &str) -> bool {
    pending.is_some_and(|(id, armed_at)| {
        id == plugin_id && armed_at.elapsed() < PLUGIN_UNINSTALL_CONFIRM_WINDOW
    })
}

fn format_market_updated(raw: &str) -> String {
    if raw.is_ascii() && raw.len() >= 16 && raw.as_bytes()[10] == b'T' && raw.ends_with('Z') {
        format!("{} {} UTC", &raw[..10], &raw[11..16])
    } else {
        raw.to_owned()
    }
}

impl WorkbenchApp {
    pub(crate) fn plugins_overlay_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let installed_tab = self.plugins_tab == 0;
        let plugins = self.workbench.query_plugins();
        let installed_versions: HashMap<String, String> = plugins
            .summaries
            .iter()
            .map(|summary| (summary.id.clone(), summary.version.clone()))
            .collect();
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
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .child(rise_in_element(
                        SharedString::from(format!("plugins-tab-in-{}", self.plugins_tab)),
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .when(installed_tab, |el| {
                                el.children(self.plugins_installed_cards(&plugins, &root_text, cx))
                            })
                            .when(!installed_tab, |el| {
                                el.children(self.plugins_market_cards(&installed_versions, cx))
                            }),
                        220,
                        8.0,
                    )),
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
            .child(segmented_group(
                "plugins-tab-segments",
                [
                    segmented_option(
                        "plugins-tab-installed",
                        "已安装",
                        installed_tab,
                        cx.listener(|this, _, _, cx| {
                            this.plugins_tab = 0;
                            this.plugin_confirm_uninstall = None;
                            cx.notify();
                        }),
                    )
                    .aria_label(if installed_tab {
                        "已安装插件，当前"
                    } else {
                        "切换到已安装插件"
                    }),
                    segmented_option(
                        "plugins-tab-market",
                        "插件市场",
                        !installed_tab,
                        cx.listener(|this, _, _, cx| {
                            this.plugins_tab = 1;
                            this.plugin_confirm_uninstall = None;
                            if this.market.view.is_none() && !this.market.refreshing {
                                this.start_marketplace_refresh();
                            }
                            cx.notify();
                        }),
                    )
                    .aria_label(if installed_tab {
                        "切换到插件市场"
                    } else {
                        "插件市场，当前"
                    }),
                ],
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
                this.plugin_confirm_uninstall = None;
                this.status_message = match this.workbench.dispatch(AppCommand::ReloadPlugins) {
                    Ok(_) => "正在重新扫描插件…".to_owned(),
                    Err(error) => error.to_string(),
                };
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
                this.plugin_confirm_uninstall = None;
                let _ = std::fs::create_dir_all(&open_root);
                if let Err(error) = open::that(&open_root) {
                    this.status_message = format!("打开插件目录失败：{error}");
                }
                cx.notify();
            }),
        )
    }

    fn plugin_diagnostic_card(
        diagnostic: &tool_application::query::PluginDiagnosticView,
    ) -> AnyElement {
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
            .into_any_element()
    }

    fn plugins_installed_cards(
        &self,
        plugins: &tool_application::query::PluginView,
        root_text: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut summaries: Vec<&PluginSummaryView> = plugins.summaries.iter().collect();
        summaries.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        let active_count = summaries
            .iter()
            .filter(|summary| {
                matches!(
                    summary.state,
                    PluginStateView::Enabled | PluginStateView::Running
                )
            })
            .count();
        let mut cards = vec![
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(format!("插件目录：{root_text}"))
                .when(!summaries.is_empty(), |el| {
                    el.child(format!(
                        "发现 {} 个 · 已启用 {active_count} 个",
                        summaries.len()
                    ))
                })
                .into_any_element(),
        ];
        cards.extend(plugins.diagnostics.iter().map(Self::plugin_diagnostic_card));
        if plugins.summaries.is_empty() {
            cards.push(self.plugins_empty_card(cx));
        }
        cards.extend(
            summaries
                .into_iter()
                .map(|summary| self.plugin_card(summary, cx)),
        );
        cards
    }

    fn plugins_empty_card(&self, cx: &mut Context<Self>) -> AnyElement {
        empty_state_with_action(
            icons::PLUG,
            "暂无已安装插件",
            "放入插件到插件目录，或前往插件市场一键安装",
            Some(ghost_button(
                "plugins-empty-to-market",
                Some(icons::PLUG),
                "打开插件市场",
                cx.listener(|this, _, _, cx| {
                    this.plugins_tab = 1;
                    if this.market.view.is_none() && !this.market.refreshing {
                        this.start_marketplace_refresh();
                    }
                    cx.notify();
                }),
            )),
        )
        .into_any_element()
    }

    fn plugins_market_cards(
        &self,
        installed_versions: &HashMap<String, String>,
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
            let installed_count = view
                .plugins
                .iter()
                .filter(|plugin| installed_versions.contains_key(&plugin.id))
                .count();
            cards.push(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!(
                        "索引更新：{} · {} 个市场插件 · 已安装 {installed_count} 个",
                        format_market_updated(&view.updated),
                        view.plugins.len()
                    ))
                    .into_any_element(),
            );
            for plugin in &view.plugins {
                let installed_version = installed_versions.get(&plugin.id).map(String::as_str);
                let installing = self.market.installing_ids.contains(&plugin.id);
                let progress = self.market.progress.get(&plugin.id).copied().unwrap_or(0.0);
                cards.push(self.market_card(plugin, installed_version, installing, progress, cx));
            }
        } else if !self.market.refreshing && self.market.error.is_none() {
            cards.push(
                empty_state_with_action(
                    icons::REFRESH,
                    "尚未加载市场索引",
                    "从官方仓库拉取最新可用插件与校验摘要",
                    Some(ghost_button(
                        "market-empty-refresh",
                        Some(icons::REFRESH),
                        "刷新市场",
                        cx.listener(|this, _, _, cx| {
                            this.start_marketplace_refresh();
                            cx.notify();
                        }),
                    )),
                )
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
            PluginStateView::Enabled | PluginStateView::Running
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
            .when(
                summary.author.is_some() || summary.category.is_some(),
                |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .when_some(summary.author.clone(), |el, author| {
                                el.child(format!("作者：{author}"))
                            })
                            .when_some(summary.category.clone(), |el, category| {
                                el.child(format!("分类：{category}"))
                            }),
                    )
                },
            )
            .when_some(summary.last_error.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(RED))
                        .child(text),
                )
            })
            .when(active && !summary.contributes.commands.is_empty(), |el| {
                el.child(self.plugin_command_row(summary, cx))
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

    fn plugin_command_row(
        &self,
        summary: &PluginSummaryView,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let buttons = summary
            .contributes
            .commands
            .iter()
            .map(|command| {
                let plugin_id = summary.id.clone();
                let command_id = command.id.clone();
                let slot = summary
                    .contributes
                    .ui
                    .iter()
                    .find(|item| item.command.as_deref() == Some(command.id.as_str()))
                    .map(|item| item.slot.clone())
                    .unwrap_or_else(|| "send.toolbar".to_owned());
                mini_button(
                    format!("plugin-command:{}:{}", summary.id, command.id),
                    command.title.clone(),
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.plugin_confirm_uninstall = None;
                        let context = this.contribution_context(&slot, cx);
                        if let Err(error) =
                            this.workbench.dispatch(AppCommand::ExecutePluginCommand {
                                plugin_id: plugin_id.clone(),
                                command_id: command_id.clone(),
                                context: serde_json::json!({
                                    "origin": "plugins_panel",
                                    "slot": slot,
                                    "context": context,
                                }),
                            })
                        {
                            this.status_message = error.to_string();
                        }
                        cx.notify();
                    }),
                )
                .into_any_element()
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child("快捷命令"),
            )
            .children(buttons)
    }

    fn plugin_card_actions(
        &self,
        summary: &PluginSummaryView,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let confirm_uninstall =
            plugin_uninstall_confirm_armed(self.plugin_confirm_uninstall.as_ref(), &summary.id);
        let mut actions = vec![
            self.plugin_toggle_button(summary, active, cx),
            self.plugin_reload_button(summary, cx),
            self.plugin_uninstall_button(summary, confirm_uninstall, cx),
            self.plugin_open_dir_button(summary, cx),
        ];
        if !summary.contributes.settings.is_empty() {
            let plugin_name = summary.name.clone();
            actions.push(
                mini_button(
                    format!("plugin-settings:{}", summary.id),
                    "设置",
                    false,
                    cx.listener(move |this, _, window, cx| {
                        this.settings_category = SettingsCategory::Plugins;
                        this.show_overlay(OverlayPage::Settings, window, cx);
                    }),
                )
                .aria_label(format!("打开 {plugin_name} 的插件设置"))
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
        let plugin_name = summary.name.clone();
        mini_button(
            format!("plugin-toggle:{}", summary.id),
            if active { "禁用" } else { "启用" },
            false,
            cx.listener(move |this, _, _, cx| {
                this.plugin_confirm_uninstall = None;
                this.set_plugin_enabled(&plugin_id, !active);
                cx.notify();
            }),
        )
        .aria_label(if active {
            format!("禁用插件 {plugin_name}")
        } else {
            format!("启用插件 {plugin_name}")
        })
        .into_any_element()
    }

    fn plugin_reload_button(
        &self,
        summary: &PluginSummaryView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plugin_id = summary.id.clone();
        let plugin_name = summary.name.clone();
        mini_button(
            format!("plugin-reload:{}", summary.id),
            "重载",
            false,
            cx.listener(move |this, _, _, cx| {
                this.plugin_confirm_uninstall = None;
                this.reload_plugin(&plugin_id, cx);
            }),
        )
        .aria_label(format!("重载插件 {plugin_name}"))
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
        let plugin_name = summary.name.clone();
        mini_button(
            format!("plugin-uninstall:{}", summary.id),
            if confirm_uninstall {
                "确认卸载"
            } else {
                "卸载"
            },
            confirm_uninstall,
            cx.listener(move |this, _, _, cx| {
                if plugin_uninstall_confirm_armed(
                    this.plugin_confirm_uninstall.as_ref(),
                    plugin_id_uninstall.as_str(),
                ) {
                    this.uninstall_plugin(&plugin_id_uninstall);
                    this.plugin_confirm_uninstall = None;
                } else {
                    this.plugin_confirm_uninstall =
                        Some((plugin_id_confirm.clone(), Instant::now()));
                    this.status_message = format!("3 秒内再次点击确认卸载 {}", plugin_id_confirm);
                }
                cx.notify();
            }),
        )
        .aria_label(if confirm_uninstall {
            format!("确认卸载插件 {plugin_name}")
        } else {
            format!("卸载插件 {plugin_name}")
        })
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

    pub(crate) fn tick_plugin_uninstall_confirm(&mut self) -> bool {
        let expired = self
            .plugin_confirm_uninstall
            .as_ref()
            .is_some_and(|(_, armed_at)| armed_at.elapsed() >= PLUGIN_UNINSTALL_CONFIRM_WINDOW);
        if expired {
            self.plugin_confirm_uninstall = None;
        }
        expired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_uninstall_confirm_window_expires() {
        let fresh = ("demo".to_owned(), Instant::now());
        assert!(plugin_uninstall_confirm_armed(Some(&fresh), "demo"));
        assert!(!plugin_uninstall_confirm_armed(Some(&fresh), "other"));

        let expired = ("demo".to_owned(), Instant::now() - Duration::from_secs(4));
        assert!(!plugin_uninstall_confirm_armed(Some(&expired), "demo"));
        assert!(!plugin_uninstall_confirm_armed(None, "demo"));
    }
}
