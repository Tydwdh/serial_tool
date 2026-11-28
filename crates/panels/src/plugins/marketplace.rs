//! “市场” tab：索引工具栏、搜索/分类过滤与市场插件卡片。
//!
//! 输入：归一化的 [`MarketplaceView`] 与安装进度；输出：刷新/安装/URL 变更事件。
//! 不变量：首次进入且无缓存时只自动触发一次刷新；panels 不执行下载，只上报
//! [`PluginPanelEvent::InstallPlugin`]。

use egui::{ScrollArea, TextEdit};
use egui_material_icons::icons::{ICON_DOWNLOAD, ICON_REFRESH, ICON_SEARCH, ICON_SHOPPING_CART};
use std::collections::BTreeSet;
use tool_application::marketplace::{MarketplacePluginView, MarketplaceView};

use super::{
    PluginPanelEvent, PluginPanelOptions, PluginsPanel, TWO_COLUMN_CARD_GAP, plugin_column_count,
};
use crate::design::{self, ButtonKind};
use crate::theme;

impl PluginsPanel {
    pub(super) fn marketplace_tab(
        &mut self,
        ui: &mut egui::Ui,
        options: &mut PluginPanelOptions<'_>,
    ) -> Vec<PluginPanelEvent> {
        let mut events = Vec::new();

        // 首次进入市场 tab：自动触发一次索引拉取（条件保证只触发一次）。
        if self.market_needs_initial_fetch() {
            events.push(PluginPanelEvent::RefreshMarket);
        }

        self.market_toolbar(ui, options, &mut events);
        ui.add_space(8.0);

        let Some(registry) = self.market.registry.clone() else {
            if !self.market.refreshing {
                design::empty_state(ui, ICON_SHOPPING_CART, "尚未加载市场索引");
            }
            return events;
        };

        if registry.plugins.is_empty() {
            design::empty_state(ui, ICON_SHOPPING_CART, "市场暂无插件");
            return events;
        }

        let visible_plugins = self.visible_market_plugins(&registry);
        if visible_plugins.is_empty() {
            design::empty_state(ui, ICON_SEARCH, "没有匹配插件");
            return events;
        }

        self.market_plugin_list(ui, visible_plugins, &mut events);
        events
    }

    /// 刷新按钮、状态、索引地址与搜索/分类过滤。
    fn market_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        options: &mut PluginPanelOptions<'_>,
        events: &mut Vec<PluginPanelEvent>,
    ) {
        design::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            design::section_header(ui, ICON_SHOPPING_CART, "插件市场");
            ui.separator();
            self.market_refresh_row(ui, events);

            if let Some(url) = options.marketplace_url.as_deref_mut() {
                Self::market_url_row(ui, url, events);
            }

            ui.add_space(6.0);
            self.market_search_row(ui);
        });
    }

    fn market_refresh_row(&self, ui: &mut egui::Ui, events: &mut Vec<PluginPanelEvent>) {
        ui.horizontal_wrapped(|ui| {
            let refreshing = self.market.refreshing;
            let refresh_label = if refreshing {
                "刷新中…"
            } else {
                "刷新市场"
            };
            if ui
                .add_enabled_ui(!refreshing, |ui| {
                    design::button(ui, ICON_REFRESH, refresh_label, ButtonKind::Primary)
                })
                .inner
                .clicked()
            {
                events.push(PluginPanelEvent::RefreshMarket);
            }
            if let Some(err) = &self.market.error {
                ui.colored_label(theme::red(), egui::RichText::new(err).small());
            } else if refreshing {
                ui.label(egui::RichText::new("正在拉取市场索引…").small());
            }
        });
    }

    fn market_url_row(ui: &mut egui::Ui, url: &mut String, events: &mut Vec<PluginPanelEvent>) {
        let mut changed_url = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("索引");
            changed_url = ui
                .add(
                    TextEdit::singleline(url)
                        .desired_width(420.0)
                        .hint_text("https://…/registry.json"),
                )
                .changed();
        });
        if changed_url {
            events.push(PluginPanelEvent::MarketplaceUrlChanged(url.clone()));
        }
    }

    fn market_search_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(design::icon_only(
                ICON_SEARCH,
                theme::text_secondary(),
                18.0,
            ));
            let fell_back = crate::search::SearchQuery::new(&self.market_search, false)
                .used_invalid_regex_fallback();
            ui.add(
                TextEdit::singleline(&mut self.market_search)
                    .desired_width(240.0)
                    .hint_text("搜索名称、ID、描述或作者"),
            )
            .on_hover_text(crate::search::SearchQuery::hover_hint(fell_back));
            let categories: BTreeSet<String> = self
                .market
                .registry
                .as_ref()
                .into_iter()
                .flat_map(|registry| registry.plugins.iter())
                .filter_map(|plugin| plugin.category.clone())
                .collect();
            egui::ComboBox::from_id_salt("plugin-market-category")
                .selected_text(self.market_category.as_deref().unwrap_or("全部分类"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.market_category, None, "全部分类");
                    for category in categories {
                        ui.selectable_value(
                            &mut self.market_category,
                            Some(category.clone()),
                            category,
                        );
                    }
                });
        });
    }

    /// 按分类与搜索词过滤后的市场插件（保持 registry 顺序）。
    fn visible_market_plugins<'a>(
        &self,
        registry: &'a MarketplaceView,
    ) -> Vec<&'a MarketplacePluginView> {
        let query = crate::search::SearchQuery::new(&self.market_search, false);
        registry
            .plugins
            .iter()
            .filter(|plugin| {
                let category_matches = self
                    .market_category
                    .as_ref()
                    .is_none_or(|category| plugin.category.as_ref() == Some(category));
                let query_matches = query.is_empty()
                    || query.matches(&plugin.name)
                    || query.matches(&plugin.id)
                    || plugin
                        .description
                        .as_deref()
                        .is_some_and(|text| query.matches(text))
                    || plugin
                        .author
                        .as_deref()
                        .is_some_and(|text| query.matches(text));
                category_matches && query_matches
            })
            .collect()
    }

    fn market_plugin_list(
        &mut self,
        ui: &mut egui::Ui,
        visible_plugins: Vec<&MarketplacePluginView>,
        events: &mut Vec<PluginPanelEvent>,
    ) {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if plugin_column_count(ui.available_width()) == 2 {
                    let card_width =
                        ((ui.available_width() - TWO_COLUMN_CARD_GAP) / 2.0).max(320.0);
                    let mut plugins = visible_plugins.into_iter();
                    while let Some(left) = plugins.next() {
                        let right = plugins.next();
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = TWO_COLUMN_CARD_GAP;
                            ui.vertical(|ui| {
                                ui.set_width(card_width);
                                self.market_plugin_row(ui, left, events);
                            });
                            if let Some(right) = right {
                                ui.vertical(|ui| {
                                    ui.set_width(card_width);
                                    self.market_plugin_row(ui, right, events);
                                });
                            } else {
                                // 奇数个插件时用等宽占位，保证左右两列宽度一致。
                                ui.allocate_space(egui::vec2(card_width, 0.0));
                            }
                        });
                        ui.add_space(TWO_COLUMN_CARD_GAP);
                    }
                } else {
                    for plugin in visible_plugins {
                        self.market_plugin_row(ui, plugin, events);
                        ui.add_space(8.0);
                    }
                }
            });
    }

    fn market_plugin_row(
        &mut self,
        ui: &mut egui::Ui,
        plugin: &MarketplacePluginView,
        events: &mut Vec<PluginPanelEvent>,
    ) {
        let is_installed = self.market.installed_ids.contains(&plugin.id);
        let progress = self.market.installing.get(&plugin.id).copied();

        design::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            Self::market_title_row(ui, plugin, is_installed);
            ui.separator();

            // 描述
            if let Some(desc) = &plugin.description {
                ui.horizontal_wrapped(|ui| {
                    ui.label(desc);
                });
            }

            Self::market_meta_rows(ui, plugin);
            Self::market_install_row(ui, plugin, is_installed, progress, events);
        });
    }

    /// 标题行：名称、ID、版本、已安装与分类徽标。
    fn market_title_row(ui: &mut egui::Ui, plugin: &MarketplacePluginView, is_installed: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(&plugin.name)
                    .strong()
                    .color(theme::text_primary()),
            );
            ui.label(
                egui::RichText::new(&plugin.id)
                    .monospace()
                    .color(theme::text_secondary()),
            );
            ui.label(format!("v{}", plugin.version));
            if is_installed {
                design::status_pill(ui, theme::green(), "已安装");
            }
            if let Some(cat) = &plugin.category {
                design::badge(ui, cat, theme::blue());
            }
        });
    }

    /// 作者/大小与权限徽标。
    fn market_meta_rows(ui: &mut egui::Ui, plugin: &MarketplacePluginView) {
        ui.horizontal_wrapped(|ui| {
            if let Some(author) = &plugin.author {
                ui.label("作者");
                ui.label(
                    egui::RichText::new(author)
                        .monospace()
                        .color(theme::text_primary()),
                );
            }
            ui.label(format!("{} 字节", plugin.size));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("权限");
            if plugin.permissions.is_empty() {
                design::badge(ui, "无额外权限", theme::green());
            } else {
                for permission in &plugin.permissions {
                    design::badge(ui, permission, theme::orange());
                }
            }
        });
    }

    /// 安装按钮或安装进度条。
    fn market_install_row(
        ui: &mut egui::Ui,
        plugin: &MarketplacePluginView,
        is_installed: bool,
        progress: Option<f32>,
        events: &mut Vec<PluginPanelEvent>,
    ) {
        ui.horizontal_wrapped(|ui| {
            if let Some(pct) = progress {
                // 安装中：显示进度条
                let progress_bar =
                    egui::ProgressBar::new(pct).text(format!("安装中… {:.0}%", pct * 100.0));
                ui.add(progress_bar);
            } else {
                let label = if is_installed { "重装" } else { "安装" };
                if design::button(ui, ICON_DOWNLOAD, label, ButtonKind::Primary).clicked() {
                    events.push(PluginPanelEvent::InstallPlugin(plugin.id.clone()));
                }
            }
        });
    }
}
