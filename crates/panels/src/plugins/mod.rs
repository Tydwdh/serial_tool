//! 插件面板的 facade：tab 状态、市场 UI 状态与事件集合。
//!
//! 输入：`tool-application` 的只读插件/市场 DTO 与平台选项；输出：一帧内的
//! [`PluginPanelEvent`] 列表。不变量：panels 不持有 `PluginManager`，也不直连
//! marketplace crate；所有安装/刷新动作都由 app 运行时执行。

use egui::Color32;
use egui_material_icons::icons::{ICON_APPS, ICON_SHOPPING_CART};
use std::collections::{BTreeSet, HashMap};
use tool_application::marketplace::MarketplaceView;
use tool_application::plugin::{PluginDiagnosticView, PluginStateView, PluginSummaryView};

use crate::design;

mod installed;
mod marketplace;

const TWO_COLUMN_PLUGIN_WIDTH: f32 = 980.0;
pub(super) const TWO_COLUMN_CARD_GAP: f32 = 10.0;

/// 插件面板顶部 tab。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginTab {
    Installed,
    Marketplace,
}

/// 插件面板向上返回的事件。一帧内可能产生多个。
#[derive(Debug, Clone)]
pub enum PluginPanelEvent {
    /// 状态栏反馈（消息内容，是否错误）——兼容原 ui() 返回值语义。
    Status(String, bool),
    /// 用户请求启用插件。
    Enable(String),
    /// 用户请求禁用插件。
    Disable(String),
    /// 用户请求重新扫描已安装插件根目录。
    RefreshPlugins { root: String },
    /// 用户请求刷新市场索引。
    RefreshMarket,
    /// 用户请求从平台导入插件文件。
    ImportPlugin,
    /// 用户修改市场索引地址。
    MarketplaceUrlChanged(String),
    /// 用户请求安装/重装某个市场插件。
    InstallPlugin(String),
    /// 用户请求卸载某个已安装插件。
    UninstallPlugin(String),
}

/// 市场 UI 状态：registry 视图缓存、刷新/安装进度、错误信息、已安装 id 集合。
///
/// `MarketplaceView` 是 `tool-application` 归一化后的只读 DTO；原生 registry（含安装所需的
/// `download_url`/`sha256`）由 app 运行时持有，panels 不再直连 marketplace crate。
/// 由 app 在后台任务完成后通过 setter 回填，panels 自身只负责渲染。
#[derive(Default)]
pub struct MarketplaceState {
    pub registry: Option<MarketplaceView>,
    pub refreshing: bool,
    pub error: Option<String>,
    /// 最近一次成功刷新实际使用的网络路径。
    pub network_diagnostics: Option<String>,
    /// 正在安装的插件 id → 进度 0.0..1.0。
    pub installing: HashMap<String, f32>,
    /// 已安装插件 id 集合（由 app 每帧从 PluginManager summaries 回填）。
    pub installed_ids: BTreeSet<String>,
}

pub struct PluginsPanel {
    root: String,
    /// disable 后待重新启用的插件 ID（用于 restart）
    pending_restart: Vec<String>,
    /// 待确认卸载的插件 ID（点过一次「卸载」后进入确认态，再点「确认」才执行）
    pending_uninstall: Option<String>,
    tab: PluginTab,
    market: MarketplaceState,
    market_search: String,
    market_category: Option<String>,
}

/// Optional platform controls rendered inside the shared plugin cards.
///
/// Native keeps the filesystem root controls. Web hides those controls and
/// supplies an import action plus its browser registry URL, while the plugin
/// list, tabs, cards, and market rows remain identical.
pub struct PluginPanelOptions<'a> {
    pub show_root: bool,
    pub show_import: bool,
    pub marketplace_url: Option<&'a mut String>,
}

impl<'a> Default for PluginPanelOptions<'a> {
    fn default() -> Self {
        Self {
            show_root: true,
            show_import: false,
            marketplace_url: None,
        }
    }
}

impl PluginsPanel {
    pub fn new() -> Self {
        Self {
            root: "plugins".to_owned(),
            pending_restart: Vec::new(),
            pending_uninstall: None,
            tab: PluginTab::Installed,
            market: MarketplaceState::default(),
            market_search: String::new(),
            market_category: None,
        }
    }

    /// 设置插件根目录（启动时由 app 指向用户数据目录）。
    pub fn set_root(&mut self, root: String) {
        self.root = root;
    }

    // ── 市场 UI 状态 setter（供 app 回填） ──

    /// 原生与浏览器运行时都提供已归一化的 registry 视图：原生端的 registry 由 app
    /// 运行时持有（安装需要 DTO 未暴露的 `download_url`/`sha256`），浏览器端无法构造
    /// 本地文件和下载模型，两者呈现的 marketplace 界面完全一致。
    pub fn set_market_registry_view(
        &mut self,
        registry: MarketplaceView,
        network_diagnostics: String,
    ) {
        self.market.registry = Some(registry);
        self.market.refreshing = false;
        self.market.error = None;
        self.market.network_diagnostics = Some(network_diagnostics);
    }

    pub fn clear_market_registry(&mut self) {
        self.market.registry = None;
        self.market.error = None;
        self.market.refreshing = false;
        self.market.installing.clear();
    }

    pub fn set_market_error(&mut self, msg: String) {
        self.market.refreshing = false;
        self.market.error = Some(msg);
    }

    pub fn set_market_refreshing(&mut self, refreshing: bool) {
        self.market.refreshing = refreshing;
        if refreshing {
            self.market.error = None;
        }
    }

    pub fn mark_installing(&mut self, id: &str) {
        self.market.installing.insert(id.to_owned(), 0.0);
    }

    pub fn set_install_progress(&mut self, id: &str, pct: f32) {
        self.market
            .installing
            .insert(id.to_owned(), pct.clamp(0.0, 1.0));
    }

    pub fn clear_installing(&mut self, id: &str) {
        self.market.installing.remove(id);
    }

    /// 由 app 每帧调用，传入当前已发现的插件 id 集合。
    pub fn set_installed_ids(&mut self, ids: BTreeSet<String>) {
        self.market.installed_ids = ids;
    }

    /// 是否需要首次拉取市场索引（无缓存、无错误、未在刷新中）。
    pub fn market_needs_initial_fetch(&self) -> bool {
        self.market.registry.is_none() && self.market.error.is_none() && !self.market.refreshing
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        summaries: &[PluginSummaryView],
        diagnostics: &[PluginDiagnosticView],
    ) -> Vec<PluginPanelEvent> {
        self.ui_with_view(ui, summaries, diagnostics)
    }

    /// DTO 驱动的渲染（不持有 PluginManager）。
    pub fn ui_with_view(
        &mut self,
        ui: &mut egui::Ui,
        summaries: &[PluginSummaryView],
        diagnostics: &[PluginDiagnosticView],
    ) -> Vec<PluginPanelEvent> {
        self.ui_with_view_options(ui, summaries, diagnostics, PluginPanelOptions::default())
    }

    /// DTO-driven rendering with platform capability controls embedded in the
    /// same presentation tree.
    pub fn ui_with_view_options(
        &mut self,
        ui: &mut egui::Ui,
        summaries: &[PluginSummaryView],
        diagnostics: &[PluginDiagnosticView],
        mut options: PluginPanelOptions<'_>,
    ) -> Vec<PluginPanelEvent> {
        let mut events = Vec::new();

        // ── tab 切换 ──
        design::elevated_card().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::Button::selectable(
                            self.tab == PluginTab::Installed,
                            design::icon_text(ICON_APPS, "已安装"),
                        )
                        .corner_radius(7.0)
                        .min_size(egui::vec2(112.0, 32.0)),
                    )
                    .clicked()
                {
                    self.tab = PluginTab::Installed;
                    self.pending_uninstall = None;
                }
                if ui
                    .add(
                        egui::Button::selectable(
                            self.tab == PluginTab::Marketplace,
                            design::icon_text(ICON_SHOPPING_CART, "市场"),
                        )
                        .corner_radius(7.0)
                        .min_size(egui::vec2(112.0, 32.0)),
                    )
                    .clicked()
                {
                    self.tab = PluginTab::Marketplace;
                    self.pending_uninstall = None;
                }
            });
        });
        ui.add_space(design::SECTION_GAP);

        match self.tab {
            PluginTab::Installed => {
                if let Some(ev) = self.installed_tab_inner(ui, summaries, diagnostics, &options) {
                    events.push(ev);
                }
            }
            PluginTab::Marketplace => {
                events.extend(self.marketplace_tab(ui, &mut options));
            }
        }

        events
    }

    pub fn take_pending_restart(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_restart)
    }

    pub fn push_pending_restart(&mut self, id: String) {
        self.pending_restart.push(id);
    }
}

impl Default for PluginsPanel {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn plugin_column_count(available_width: f32) -> usize {
    usize::from(available_width >= TWO_COLUMN_PLUGIN_WIDTH) + 1
}

fn state_color(state: PluginStateView) -> Color32 {
    match state {
        PluginStateView::Discovered => crate::theme::text_secondary(),
        PluginStateView::Enabled | PluginStateView::Finished => crate::theme::green(),
        PluginStateView::Running => crate::theme::blue(),
        PluginStateView::Failed => crate::theme::red(),
        PluginStateView::Disabled => crate::theme::yellow(),
    }
}

fn state_label(state: PluginStateView) -> &'static str {
    match state {
        PluginStateView::Discovered => "已发现",
        PluginStateView::Enabled => "已启用",
        PluginStateView::Running => "运行中",
        PluginStateView::Finished => "已结束",
        PluginStateView::Failed => "运行失败",
        PluginStateView::Disabled => "已禁用",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plugin_state_has_a_localized_label() {
        for state in [
            PluginStateView::Discovered,
            PluginStateView::Enabled,
            PluginStateView::Running,
            PluginStateView::Finished,
            PluginStateView::Failed,
            PluginStateView::Disabled,
        ] {
            assert!(!state_label(state).is_empty());
            assert!(!state_label(state).is_ascii());
        }
    }

    #[test]
    fn plugin_cards_switch_to_two_columns_only_when_wide() {
        assert_eq!(plugin_column_count(TWO_COLUMN_PLUGIN_WIDTH - 1.0), 1);
        assert_eq!(plugin_column_count(TWO_COLUMN_PLUGIN_WIDTH), 2);
        assert_eq!(plugin_column_count(1440.0), 2);
    }
}
