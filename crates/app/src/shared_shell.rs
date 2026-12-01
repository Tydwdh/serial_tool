//! Shared egui/egui_tiles shell used by Native and Web.

use crate::panel_registry::{BuiltinPanel, PanelKind, PanelRegistry};
use eframe::egui;
use egui_tiles::{
    Behavior, Container, ContainerKind, DragPreview, EditAction, ResizeState,
    SimplificationOptions, TabState, Tile, TileId, Tiles, UiResponse,
};
use tool_panels::{DynamicPanels, LogPanel, PanelId, PanelManager, TerminalPanel, theme};

pub(crate) trait DockHost {
    /// Native measures with `Instant`; web measures with a JS timestamp.
    type RenderStart: Copy;

    fn panels(&mut self) -> &mut PanelManager;
    fn panels_ref(&self) -> &PanelManager;
    fn panel_registry(&self) -> &PanelRegistry;
    fn shared_panels(&mut self) -> SharedPanels<'_>;
    /// Render the panels whose bodies genuinely differ per platform.
    fn render_platform_panel(&mut self, ui: &mut egui::Ui, kind: BuiltinPanel);
    /// Push platform-specific state into the shared Terminal panel.
    fn prepare_terminal_panel(&mut self) {}
    fn panel_render_start(&self) -> Self::RenderStart;
    fn note_panel_render(&mut self, _kind: BuiltinPanel, _started: Self::RenderStart) {}
    fn note_dynamic_panel_render(&mut self, _started: Self::RenderStart) {}
    fn mark_layout_dirty(&mut self);
}

/// The shared panel bodies, handed to the shell through one accessor.
pub(crate) struct SharedPanels<'a> {
    pub terminal: &'a mut TerminalPanel,
    pub log: &'a mut LogPanel,
    pub dynamic: &'a mut DynamicPanels,
}

impl SharedPanels<'_> {
    fn render_dynamic(&mut self, ui: &mut egui::Ui, suffix: &str) {
        let _ = egui::ScrollArea::vertical().show(ui, |ui| self.dynamic.ui_body(ui, suffix));
    }
}

/// The single built-in panel dispatch. Shared bodies are rendered here; the
/// platform leaves are delegated to [`DockHost::render_platform_panel`].
pub(crate) fn render_panel<H: DockHost>(host: &mut H, ui: &mut egui::Ui, id: &PanelId) {
    host.panels().active_tab = id.clone();
    let (available, title, kind) = {
        let registry = host.panel_registry();
        (
            registry.is_available(id),
            registry.title(id),
            registry.kind_for(id),
        )
    };
    if !available {
        ui.vertical_centered(|ui| {
            ui.add_space(32.0);
            ui.heading(title);
            ui.label("当前运行环境没有提供这个面板所需的平台能力");
            ui.small("这不是布局占位；请检查浏览器权限、设备能力或插件运行状态。");
        });
        return;
    }
    match kind {
        Some(PanelKind::Builtin(kind)) => match kind {
            BuiltinPanel::Terminal => {
                host.prepare_terminal_panel();
                let started = host.panel_render_start();
                host.shared_panels().terminal.ui(ui);
                host.note_panel_render(kind, started);
            }
            BuiltinPanel::Logs => {
                let started = host.panel_render_start();
                host.shared_panels().log.ui(ui);
                host.note_panel_render(kind, started);
            }
            _ => host.render_platform_panel(ui, kind),
        },
        Some(PanelKind::Dynamic { suffix }) => {
            if host.shared_panels().dynamic.contains(&suffix) {
                let started = host.panel_render_start();
                host.shared_panels().render_dynamic(ui, &suffix);
                host.note_dynamic_panel_render(started);
            } else {
                ui.colored_label(theme::red(), format!("动态面板不存在：{suffix}"));
            }
        }
        None => {
            ui.colored_label(theme::red(), format!("面板不存在：{id}"));
        }
    }
}

/// Shared application chrome. Native and Web provide only the contents of the
/// two bars; their frame, sizing, ids and central margins stay identical.
pub(crate) trait AppShellHost: DockHost {
    fn render_top_bar(&mut self, ui: &mut egui::Ui);
    fn render_status_bar(&mut self, ui: &mut egui::Ui);

    fn after_dock(&mut self, _ui: &egui::Ui) {}
}

pub(crate) fn show_shell<H: AppShellHost>(host: &mut H, ui: &mut egui::Ui) {
    egui::Panel::top("top-bar")
        .frame(
            egui::Frame::new()
                .fill(theme::bg_secondary())
                .stroke(egui::Stroke::new(1.0, theme::border()))
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ui, |ui| host.render_top_bar(ui));

    // Fixed status bar: it must not participate in the resizable bottom dock.
    egui::Panel::bottom("status-bar")
        .resizable(false)
        .exact_size(34.0)
        .show_separator_line(true)
        .frame(
            egui::Frame::new()
                .fill(theme::bg_secondary())
                .inner_margin(egui::Margin::symmetric(14, 4)),
        )
        .show(ui, |ui| host.render_status_bar(ui));

    egui::CentralPanel::default()
        .frame(egui::Frame::default().fill(theme::bg_deep()))
        .show(ui, |ui| {
            egui::Frame::default()
                .fill(theme::bg_deep())
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| show_dock(host, ui));
        });
    host.after_dock(ui);
}

pub(crate) fn show_dock<H: DockHost>(host: &mut H, ui: &mut egui::Ui) {
    let original_layout = host.panels().ensure_tiles_layout().clone();
    let mut layout = original_layout.clone();
    // 发送器内容所需高度（上一帧测量）直接成为拖动分屏时的下限：用户不能把
    // 面板拖到内容放不下的高度，也就不存在"拖下去再弹回来"。
    let sender_required = tool_panels::sender_required_height(ui.ctx());
    let sender_panel_height = tool_panels::sender_panel_height(ui.ctx());
    // 下限 = 内容需求 + 发送器所在行到内容区的实测开销（标签栏 + 内边距）。
    // 不能写死标签栏高度：差出的几像素会让拖动下限与下面的自动补偿每帧
    // 互相拉扯，表现为面板高度来回跳。
    let sender_min_height = match (
        sender_required,
        sender_panel_height,
        sender_row_rect(&layout.tree),
    ) {
        (Some(required), Some(panel), Some(row)) => {
            let chrome = (row.height() - panel).max(SEND_TAB_BAR_ALLOWANCE);
            (required + chrome).max(tool_panels::MIN_PANE_SIZE)
        }
        (Some(required), _, _) => {
            (required + SEND_TAB_BAR_ALLOWANCE).max(tool_panels::MIN_PANE_SIZE)
        }
        _ => tool_panels::MIN_PANE_SIZE,
    };
    let sender_chain = sender_tile_chain(&layout.tree);
    {
        let mut behavior = SharedTiles {
            host,
            sender_chain,
            sender_min_height,
        };
        layout.tree.ui(&mut behavior, ui);
    }
    // 兜底：插件在上一帧之后才改变内容高度时，仍由差额补齐（正常拖动已被下限
    // 挡住，这里只处理内容变化，不会在用户拖拽时来回弹）。
    if let Some(deficit) = tool_panels::take_sender_height_deficit(ui.ctx())
        && layout.fit_sender_deficit(deficit)
    {
        host.mark_layout_dirty();
    }
    // 记住底部/右侧区域当前容纳的面板：区域被拖空后容器会被剪掉，这份记录是
    // 「显示底部/右侧面板」重建该区域的依据。
    layout.remember_region_panes();
    if layout.reconcile_plugin_groups() {
        host.mark_layout_dirty();
    }
    // 渲染期间若另有逻辑整体换掉了 `tiles`，就不能用本次的旧副本把它覆盖回去：
    // 只有 `tiles` 仍是进来时那一份时才写回。
    if host.panels().tiles.as_ref() == Some(&original_layout) {
        host.panels().tiles = Some(layout);
    }
}

/// 默认标签栏高度：实测不到面板开销时的回退值（正常路径用实测差值）。
const SEND_TAB_BAR_ALLOWANCE: f32 = 24.0;

/// 发送器所在的行容器，用于校准「行高度 → 内容区高度」的开销。
///
/// - 发送器标签组与其它面板并排（父容器是水平分割）时，行就是该父容器；
/// - 发送器标签组直接参与垂直分割时，行就是标签组本身。
///
/// 不能一律向上取两层：发送器直接位于垂直分割时，上一层是整个 Dock 的根，
/// 把根当行会把「根高 − 内容区高」算成几百像素的开销，拖动下限会直接顶到
/// 当前高度。
fn sender_row_rect(tree: &egui_tiles::Tree<PanelId>) -> Option<egui::Rect> {
    let pane = tree
        .tiles
        .find_pane(&PanelId::builtin(tool_panels::PANEL_SENDER))?;
    let tabs = tree.tiles.parent_of(pane)?;
    match tree.tiles.parent_of(tabs) {
        Some(parent) => match tree.tiles.get(parent) {
            Some(Tile::Container(Container::Linear(linear)))
                if linear.dir == egui_tiles::LinearDir::Horizontal =>
            {
                tree.tiles.rect(parent)
            }
            _ => tree.tiles.rect(tabs),
        },
        None => tree.tiles.rect(tabs),
    }
}

/// 发送器 pane 及其所有祖先 tile：拖动这些 tile 中的任何一个都可能裁掉发送器。
fn sender_tile_chain(tree: &egui_tiles::Tree<PanelId>) -> std::collections::HashSet<TileId> {
    let mut chain = std::collections::HashSet::new();
    let Some(mut current) = tree
        .tiles
        .find_pane(&PanelId::builtin(tool_panels::PANEL_SENDER))
    else {
        return chain;
    };
    chain.insert(current);
    while let Some(parent) = tree.tiles.parent_of(current) {
        chain.insert(parent);
        current = parent;
    }
    chain
}

struct SharedTiles<'a, H> {
    host: &'a mut H,
    /// 发送器及其祖先 tile；这些 tile 的最小高度取 `sender_min_height`。
    sender_chain: std::collections::HashSet<TileId>,
    sender_min_height: f32,
}

/// 1px 分隔线的统一构造：颜色全透明时退化为 `Stroke::NONE`。
/// tab 外框与 tab 栏下划线共用这条判定。
fn hairline(color: egui::Color32) -> egui::Stroke {
    if color.a() == 0 {
        egui::Stroke::NONE
    } else {
        egui::Stroke::new(1.0, color)
    }
}

impl<H: DockHost> SharedTiles<'_, H> {
    fn title(&self, id: &PanelId) -> String {
        self.host.panel_registry().title(id)
    }
}

impl<H: DockHost> Behavior<PanelId> for SharedTiles<'_, H> {
    fn pane_ui(&mut self, ui: &mut egui::Ui, _tile_id: TileId, pane: &mut PanelId) -> UiResponse {
        render_panel(self.host, ui, pane);
        UiResponse::None
    }

    fn tab_hover_cursor_icon(&self) -> egui::CursorIcon {
        egui::CursorIcon::Default
    }

    fn tab_title_for_pane(&mut self, pane: &PanelId) -> egui::WidgetText {
        // Linear 的标签栏只有文字，不重复面板图标；图标仍保留在面板内部。
        self.title(pane).into()
    }

    fn tab_title_for_tile(&mut self, tiles: &Tiles<PanelId>, tile_id: TileId) -> egui::WidgetText {
        if let Some(plugin_id) = self.host.panels().plugin_group_id(tile_id) {
            return format!(
                "{} {plugin_id}",
                egui_material_icons::icons::ICON_CABLE.codepoint
            )
            .into();
        }
        match tiles.get(tile_id) {
            Some(Tile::Pane(pane)) => self.tab_title_for_pane(pane),
            Some(Tile::Container(Container::Tabs(tabs))) => {
                // 只装了一个面板的标签组仍显示那个面板的标题；多标签才显示组名。
                let single_child = tabs.children.first().filter(|_| tabs.children.len() == 1);
                match single_child.and_then(|child_id| tiles.get(*child_id)) {
                    Some(Tile::Pane(pane)) => self.tab_title_for_pane(pane),
                    _ => format!("标签组（{}）", tabs.children.len()).into(),
                }
            }
            Some(Tile::Container(container)) => match container.kind() {
                // 容器被当成标签显示时（拖拽产生的嵌套容器），给出可读的中文名，
                // 而不是 `ContainerKind` 的 Debug 输出（"Horizontal"/"Vertical"）。
                ContainerKind::Horizontal => "左右拆分".into(),
                ContainerKind::Vertical => "上下拆分".into(),
                ContainerKind::Tabs => "标签组".into(),
                ContainerKind::Grid => "网格".into(),
            },
            None => "MISSING TILE".into(),
        }
    }

    fn tab_bar_height(&self, _style: &egui::Style) -> f32 {
        32.0
    }

    fn tab_title_spacing(&self, _visuals: &egui::Visuals) -> f32 {
        10.0
    }

    fn tab_bar_color(&self, _visuals: &egui::Visuals) -> egui::Color32 {
        theme::bg_primary()
    }

    fn tab_bg_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &Tiles<PanelId>,
        _tile_id: TileId,
        _state: &TabState,
    ) -> egui::Color32 {
        egui::Color32::TRANSPARENT
    }

    fn tab_outline_stroke(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &Tiles<PanelId>,
        _tile_id: TileId,
        _state: &TabState,
    ) -> egui::Stroke {
        // 选中态用文字亮度 + 浅表面区分，不再描一圈边框。
        egui::Stroke::NONE
    }

    fn tab_bar_hline_stroke(&self, _visuals: &egui::Visuals) -> egui::Stroke {
        hairline(theme::border())
    }

    fn tab_underline_stroke(&self, state: &TabState) -> egui::Stroke {
        if state.active {
            egui::Stroke::new(1.5, theme::blue())
        } else {
            egui::Stroke::NONE
        }
    }

    fn tab_text_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &Tiles<PanelId>,
        _tile_id: TileId,
        state: &TabState,
    ) -> egui::Color32 {
        if state.active {
            theme::text_white()
        } else {
            theme::text_secondary()
        }
    }

    fn retain_pane(&mut self, pane: &PanelId) -> bool {
        self.host.panel_registry().contains(pane)
    }

    fn on_edit(&mut self, _action: EditAction) {
        self.host.mark_layout_dirty();
    }

    fn gap_width(&self, _style: &egui::Style) -> f32 {
        5.0
    }

    fn resize_stroke(&self, _style: &egui::Style, state: ResizeState) -> egui::Stroke {
        match state {
            ResizeState::Idle => egui::Stroke::new(2.0, theme::separator_strong()),
            ResizeState::Hovering => egui::Stroke::new(3.0, theme::blue()),
            ResizeState::Dragging => egui::Stroke::new(3.0, theme::cyan()),
        }
    }

    fn paint_drag_preview(
        &self,
        _visuals: &egui::Visuals,
        painter: &egui::Painter,
        preview: DragPreview,
    ) {
        // 目标区域（有父容器时用父容器）的中心：既是拆分方向的参照点，也是徽标的位置。
        let badge_center = preview.parent_rect.unwrap_or(preview.target_rect).center();
        let (label, color) = match preview.insertion_kind {
            ContainerKind::Tabs => {
                let label = self
                    .host
                    .panels_ref()
                    .tiles
                    .as_ref()
                    .and_then(|layout| layout.tree.tiles.get(preview.target_tile_id))
                    .map(|target| match target {
                        Tile::Pane(pane) => format!("与「{}」组成标签组", self.title(pane)),
                        Tile::Container(Container::Tabs(tabs)) => {
                            format!("加入当前标签组（{} 个标签）", tabs.children.len())
                        }
                        Tile::Container(_) => "将目标区域合并为标签组".to_owned(),
                    })
                    .unwrap_or_else(|| "合并为标签".to_owned());
                (label, theme::purple())
            }
            ContainerKind::Horizontal => {
                let label = if preview.preview_rect.center().x <= badge_center.x {
                    "左侧拆分"
                } else {
                    "右侧拆分"
                };
                (label.to_owned(), theme::blue())
            }
            ContainerKind::Vertical => {
                let label = if preview.preview_rect.center().y <= badge_center.y {
                    "上方拆分"
                } else {
                    "下方拆分"
                };
                (label.to_owned(), theme::cyan())
            }
            ContainerKind::Grid => ("加入网格".to_owned(), theme::green()),
        };

        painter.rect(
            preview.preview_rect,
            4.0,
            color.linear_multiply(0.20),
            egui::Stroke::new(2.0, color),
            egui::StrokeKind::Inside,
        );
        let badge_width = (label.chars().count() as f32 * 16.0 + 32.0).clamp(132.0, 300.0);
        let badge_rect = egui::Rect::from_center_size(badge_center, egui::vec2(badge_width, 30.0));
        painter.rect(
            badge_rect,
            6.0,
            theme::bg_primary(),
            egui::Stroke::new(1.5, color),
            egui::StrokeKind::Inside,
        );
        painter.text(
            badge_rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(16.0),
            theme::text_white(),
        );
    }

    fn min_size(&self) -> f32 {
        tool_panels::MIN_PANE_SIZE
    }

    fn min_size_for(&self, tile_id: TileId) -> f32 {
        // 发送器（及其祖先容器）不能拖到内容放不下的高度；其余面板用统一下限。
        if self.sender_chain.contains(&tile_id) {
            self.sender_min_height
        } else {
            tool_panels::MIN_PANE_SIZE
        }
    }

    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions {
            all_panes_must_have_tabs: true,
            prune_empty_tabs: true,
            prune_empty_containers: true,
            prune_single_child_tabs: false,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel_registry::{BuiltinPanel, PanelRegistry};
    use egui_tiles::{Linear, LinearDir, Tiles, Tree};
    use std::collections::BTreeMap;
    use tool_panels::{
        DynamicPanels, LogPanel, PANEL_DEVICES, PANEL_LOGS, PANEL_SENDER, PANEL_TERMINAL, PanelId,
        PanelManager, TerminalPanel, TilesLayout,
    };

    struct TestHost {
        panels: PanelManager,
        registry: PanelRegistry,
        terminal: TerminalPanel,
        log: LogPanel,
        dynamic: DynamicPanels,
        dirty: bool,
    }

    impl TestHost {
        fn new(layout: TilesLayout) -> Self {
            let bus = tool_databus::DataBus::new();
            let panels = PanelManager {
                tiles: Some(layout),
                ..Default::default()
            };
            Self {
                terminal: TerminalPanel::new(&bus),
                log: LogPanel::new(&bus),
                dynamic: DynamicPanels::new(&bus),
                panels,
                registry: PanelRegistry::builtin(),
                dirty: false,
            }
        }
    }

    impl DockHost for TestHost {
        type RenderStart = std::time::Instant;

        fn panels(&mut self) -> &mut PanelManager {
            &mut self.panels
        }

        fn panels_ref(&self) -> &PanelManager {
            &self.panels
        }

        fn panel_registry(&self) -> &PanelRegistry {
            &self.registry
        }

        fn shared_panels(&mut self) -> SharedPanels<'_> {
            SharedPanels {
                terminal: &mut self.terminal,
                log: &mut self.log,
                dynamic: &mut self.dynamic,
            }
        }

        fn render_platform_panel(&mut self, _ui: &mut egui::Ui, _kind: BuiltinPanel) {}

        fn panel_render_start(&self) -> Self::RenderStart {
            std::time::Instant::now()
        }

        fn mark_layout_dirty(&mut self) {
            self.dirty = true;
        }
    }

    /// 复刻用户工作区：发送器与设备并排在一个水平行里，整行放在主区下方
    /// （垂直分割）。拖动下限必须认出整行是发送器的祖先。
    fn user_like_layout() -> (TilesLayout, TileId, TileId) {
        let mut tiles = Tiles::default();
        let terminal = tiles.insert_pane(PanelId::builtin(PANEL_TERMINAL));
        let logs = tiles.insert_pane(PanelId::builtin(PANEL_LOGS));
        let sender = tiles.insert_pane(PanelId::builtin(PANEL_SENDER));
        let devices = tiles.insert_pane(PanelId::builtin(PANEL_DEVICES));
        let main_tabs = tiles.insert_tab_tile(vec![terminal, logs]);
        let sender_tabs = tiles.insert_tab_tile(vec![sender]);
        let device_tabs = tiles.insert_tab_tile(vec![devices]);
        let mut bottom_row = Linear::new(LinearDir::Horizontal, vec![sender_tabs, device_tabs]);
        bottom_row.shares.set_share(sender_tabs, 0.76);
        bottom_row.shares.set_share(device_tabs, 0.24);
        let bottom_row = tiles.insert_container(bottom_row);
        let mut root = Linear::new(LinearDir::Vertical, vec![main_tabs, bottom_row]);
        root.shares.set_share(main_tabs, 1.5591);
        root.shares.set_share(bottom_row, 0.4409);
        let root = tiles.insert_container(root);
        let tree = Tree::new("test-layout", root, tiles);
        let layout = TilesLayout {
            tree,
            main_tabs,
            bottom_tabs: sender_tabs,
            right_tabs: device_tabs,
            plugin_panel_owners: BTreeMap::new(),
            plugin_groups: BTreeMap::new(),
            bottom_panes: Vec::new(),
            right_panes: Vec::new(),
        };
        (layout, main_tabs, bottom_row)
    }

    /// 复刻用户当前工作区：发送器标签组直接与主区做垂直分割，没有中间的水平行。
    fn direct_split_layout() -> (TilesLayout, TileId, TileId) {
        let mut tiles = Tiles::default();
        let terminal = tiles.insert_pane(PanelId::builtin(PANEL_TERMINAL));
        let logs = tiles.insert_pane(PanelId::builtin(PANEL_LOGS));
        let sender = tiles.insert_pane(PanelId::builtin(PANEL_SENDER));
        let main_tabs = tiles.insert_tab_tile(vec![terminal, logs]);
        let sender_tabs = tiles.insert_tab_tile(vec![sender]);
        let mut root = Linear::new(LinearDir::Vertical, vec![main_tabs, sender_tabs]);
        root.shares.set_share(main_tabs, 0.7668);
        root.shares.set_share(sender_tabs, 1.2332);
        let root = tiles.insert_container(root);
        let tree = Tree::new("test-direct-layout", root, tiles);
        let layout = TilesLayout {
            tree,
            main_tabs,
            bottom_tabs: sender_tabs,
            right_tabs: sender_tabs,
            plugin_panel_owners: BTreeMap::new(),
            plugin_groups: BTreeMap::new(),
            bottom_panes: Vec::new(),
            right_panes: Vec::new(),
        };
        (layout, main_tabs, sender_tabs)
    }

    fn run_dock(ctx: &egui::Context, host: &mut TestHost, raw: egui::RawInput) {
        let _ = ctx.run_ui(raw, |ui| show_dock(host, ui));
    }

    fn bottom_row_height(host: &mut TestHost, bottom_row: TileId) -> f32 {
        host.panels()
            .ensure_tiles_layout()
            .tree
            .tiles
            .rect(bottom_row)
            .map_or(0.0, |rect| rect.height())
    }

    /// 把分隔条向下拖到底，返回每帧被缩小行的高度。
    fn drag_down(layout: TilesLayout, main_tabs: TileId, row: TileId) -> Vec<f32> {
        const REQUIRED: f32 = 160.0;
        // 模拟实测的「行高度 → 内容区高度」开销（标签栏 + 内边距），刻意与
        // 回退值 `SEND_TAB_BAR_ALLOWANCE` 不同：只有走实测校准才能通过。
        const CHROME: f32 = 32.0;
        let mut host = TestHost::new(layout);
        let ctx = egui::Context::default();
        egui_material_icons::initialize(&ctx);

        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            time: Some(0.0),
            ..Default::default()
        };
        // 模拟发送器上一帧上报的内容需求（真实渲染写的是同一个 Id）。
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::new("shared-send-required-height"), REQUIRED);
        });

        run_dock(&ctx, &mut host, raw.clone());
        let row_height = bottom_row_height(&mut host, row);
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("shared-send-panel-height"),
                (row_height - CHROME).max(0.0),
            );
        });
        let split_y = {
            let layout = host.panels().ensure_tiles_layout();
            let top = layout.tree.tiles.rect(main_tabs).expect("主区已布局");
            let bottom = layout.tree.tiles.rect(row).expect("发送器行已布局");
            (top.bottom() + bottom.top()) * 0.5
        };

        // 按下分隔条，然后每帧向下拖 25pt。
        let at = egui::pos2(400.0, split_y);
        raw.events = vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ];
        run_dock(&ctx, &mut host, raw.clone());

        let mut heights = Vec::new();
        // 帧数足够多：初始高度可能接近整个 Dock（用户当前布局里发送器占大头）。
        for step in 1..=20 {
            // 与真实帧循环一致：发送器每帧上报内容区高度与 deficit。
            let current = bottom_row_height(&mut host, row);
            let content = (current - CHROME).max(0.0);
            let deficit = (REQUIRED - content).max(0.0);
            ctx.data_mut(|data| {
                data.insert_temp(egui::Id::new("shared-send-panel-height"), content);
                data.insert_temp(egui::Id::new("shared-send-height-deficit"), deficit);
            });
            let y = split_y + step as f32 * 25.0;
            raw.events = vec![egui::Event::PointerMoved(egui::pos2(400.0, y))];
            raw.time = Some(step as f64 * 0.016);
            run_dock(&ctx, &mut host, raw.clone());
            heights.push(bottom_row_height(&mut host, row));
        }
        heights
    }

    /// 拖动到底后必须正好停在「内容需求 + 实测开销」：
    /// 停得更低会丢内容，停得更高说明下限算大了、拖不到底。
    fn assert_drag_floor(heights: &[f32]) {
        const REQUIRED: f32 = 160.0;
        const CHROME: f32 = 32.0;
        let target = REQUIRED + CHROME;
        let dragged = &heights[1..];
        let minimum = dragged.iter().copied().fold(f32::INFINITY, f32::min);
        let final_height = heights.last().copied().unwrap_or(f32::NAN);
        assert!(
            minimum >= target - 2.0,
            "拖动不能把发送器压到内容放不下的高度：heights={heights:?}"
        );
        assert!(
            final_height <= target + 4.0,
            "下限不能高于内容高度，否则会卡在半空拖不下去：heights={heights:?}"
        );
    }

    /// 发送器与设备并排成水平行、整行在主区下方（旧工作区布局）。
    #[test]
    fn dragging_the_splitter_cannot_shrink_the_sender_below_its_content() {
        let (layout, main_tabs, row) = user_like_layout();
        let heights = drag_down(layout, main_tabs, row);
        assert_drag_floor(&heights);
    }

    /// 发送器标签组直接位于主区下方的垂直分割（当前工作区布局）。
    /// 不能把 Dock 根当成「行」：那样实测开销会被算成几百像素，拖动直接卡死。
    #[test]
    fn dragging_a_direct_sender_splitter_stops_at_the_content_floor() {
        let (layout, main_tabs, row) = direct_split_layout();
        let heights = drag_down(layout, main_tabs, row);
        assert_drag_floor(&heights);
    }
}
