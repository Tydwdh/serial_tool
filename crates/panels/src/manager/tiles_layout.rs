//! 可自由拆分/拖拽的 `egui_tiles` 布局及其持久化。
//!
//! 输入：旧版 [`DockLayout`] 或运行时面板操作；输出：可序列化的 [`TilesLayout`]。
//! 不变量：`main_tabs`/`bottom_tabs`/`right_tabs` 可能因 `prune_empty_tabs` 悬空，
//! 但树内引用的每个 `TileId` 都必须存在；区域重建只搬运已有面板。

use egui_tiles::{Container, Linear, LinearDir, Tile, TileId, Tiles, Tree};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::dock_layout::DockLayout;
use super::region::RegionSlot;
use super::{PANEL_DEVICES, PANEL_LOGS, PANEL_SENDER, PANEL_TERMINAL, PanelId};

/// 分屏拖动与自动适配时任何面板的最小边长（pt）。
///
/// 与 `Behavior::min_size` 同源：拖动分屏条时 egui_tiles 不会把被缩小的面板
/// 压到这个值以下，`fit_sender_deficit` 从兄弟面板借高度时也遵守它。
pub const MIN_PANE_SIZE: f32 = 120.0;

/// egui_tiles 的持久化布局。额外保存三个默认 tab 容器的 id，
/// 使顶部工具栏仍能快速显示/隐藏底部、右侧区域。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TilesLayout {
    pub tree: Tree<PanelId>,
    pub main_tabs: TileId,
    pub bottom_tabs: TileId,
    pub right_tabs: TileId,
    /// 动态面板的所属插件，仅在运行期分组时使用。
    #[serde(default)]
    pub plugin_panel_owners: BTreeMap<String, String>,
    /// 一个插件有多个动态面板时，对应的父标签容器。
    #[serde(default)]
    pub plugin_groups: BTreeMap<String, TileId>,
    /// 底部区域最近容纳过的面板。
    ///
    /// 区域里的面板被拖空后，egui_tiles 的 `prune_empty_tabs` 会删掉整个容器，
    /// 于是 `bottom_tabs` 悬空、`set_bottom_visible(true)` 变成空操作。记住这些
    /// 成员，用户再次要求显示该区域时就能原样重建。
    #[serde(default)]
    pub bottom_panes: Vec<PanelId>,
    /// 右侧区域最近容纳过的面板，作用同 [`Self::bottom_panes`]。
    #[serde(default)]
    pub right_panes: Vec<PanelId>,
}

impl TilesLayout {
    fn pane_ids(tiles: &mut Tiles<PanelId>, panes: &[PanelId]) -> Vec<TileId> {
        panes
            .iter()
            .cloned()
            .map(|pane| tiles.insert_pane(pane))
            .collect()
    }

    /// 在 `group` 标签容器中激活 `active` 对应的窗格。
    /// 面板不存在或目标不是标签容器时保持原样，与旧配置逐项对应。
    fn activate_pane_in(tiles: &mut Tiles<PanelId>, group: TileId, active: Option<&PanelId>) {
        let Some(active) = active else {
            return;
        };
        let Some(pane) = tiles.find_pane(active) else {
            return;
        };
        if let Some(Tile::Container(Container::Tabs(tabs))) = tiles.get_mut(group) {
            tabs.set_active(pane);
        }
    }

    /// 将 v0.7.3 的三栏 Dock 配置转换为可自由拆分、拖拽的 tiles 树。
    pub fn from_legacy(dock: &DockLayout) -> Self {
        let mut tiles = Tiles::default();

        let center = if dock.center.tabs.is_empty() {
            vec![PanelId::builtin(PANEL_DEVICES)]
        } else {
            dock.center.tabs.clone()
        };
        let bottom = if dock.bottom.tabs.is_empty() {
            vec![
                PanelId::builtin(PANEL_TERMINAL),
                PanelId::builtin(PANEL_LOGS),
                PanelId::builtin(PANEL_SENDER),
            ]
        } else {
            dock.bottom.tabs.clone()
        };

        let main_panes = Self::pane_ids(&mut tiles, &center);
        let bottom_panes = Self::pane_ids(&mut tiles, &bottom);
        let right_panes = Self::pane_ids(&mut tiles, &dock.right.tabs);
        let main_tabs = tiles.insert_tab_tile(main_panes);
        let bottom_tabs = tiles.insert_tab_tile(bottom_panes);
        let right_tabs = tiles.insert_tab_tile(right_panes);

        Self::activate_pane_in(&mut tiles, main_tabs, dock.center.active.as_ref());
        Self::activate_pane_in(&mut tiles, bottom_tabs, dock.bottom.active.as_ref());
        Self::activate_pane_in(&mut tiles, right_tabs, dock.right.active.as_ref());

        let main_column = tiles.insert_vertical_tile(vec![main_tabs, bottom_tabs]);
        let root = tiles.insert_horizontal_tile(vec![main_column, right_tabs]);
        let mut tree = Tree::new("hardware-workbench-layout", root, tiles);
        tree.set_visible(bottom_tabs, dock.bottom_visible);
        tree.set_visible(
            right_tabs,
            dock.right_visible && !dock.right.tabs.is_empty(),
        );

        Self {
            tree,
            main_tabs,
            bottom_tabs,
            right_tabs,
            plugin_panel_owners: BTreeMap::new(),
            plugin_groups: BTreeMap::new(),
            bottom_panes: bottom,
            right_panes: dock.right.tabs.clone(),
        }
    }

    /// 当前工作区的默认 Dock 布局。
    ///
    /// 设备面板与接收/日志同级放在主标签区；发送器独占底部区域。
    /// 这里只固化面板树，不包含串口、主题、历史记录等个人配置。
    /// Native/Web 都从这里开始，再由各自的 capability 过滤不可用面板。
    pub fn current_default() -> Self {
        let mut tiles = Tiles::default();

        let center_panes = TilesLayout::pane_ids(
            &mut tiles,
            &[
                PanelId::builtin(PANEL_TERMINAL),
                PanelId::builtin(PANEL_LOGS),
                PanelId::builtin(PANEL_DEVICES),
            ],
        );
        let sender_pane = Self::pane_ids(&mut tiles, &[PanelId::builtin(PANEL_SENDER)]);

        let main_tabs = tiles.insert_tab_tile(center_panes);
        let bottom_tabs = tiles.insert_tab_tile(sender_pane);
        if let Some(terminal_pane) = tiles.find_pane(&PanelId::builtin(PANEL_TERMINAL))
            && let Some(Tile::Container(Container::Tabs(tabs))) = tiles.get_mut(main_tabs)
        {
            tabs.set_active(terminal_pane);
        }

        let mut main_column = Linear::new(LinearDir::Vertical, vec![main_tabs, bottom_tabs]);
        main_column.shares.set_share(main_tabs, 0.72);
        main_column.shares.set_share(bottom_tabs, 0.28);
        let root = tiles.insert_container(main_column);
        let tree = Tree::new("hardware-workbench-layout", root, tiles);

        Self {
            tree,
            main_tabs,
            bottom_tabs,
            // 设备已移入主标签区；保留一个不存在的占位 id 以兼容按区域显隐的
            // 旧接口（`right_visible` 会因 tile 不存在而返回 false）。
            right_tabs: TileId::from_u64(u64::MAX),
            plugin_panel_owners: BTreeMap::new(),
            plugin_groups: BTreeMap::new(),
            bottom_panes: vec![PanelId::builtin(PANEL_SENDER)],
            right_panes: vec![PanelId::builtin(PANEL_DEVICES)],
        }
    }

    pub fn set_bottom_visible(&mut self, visible: bool) {
        if self.tree.tiles.get(self.bottom_tabs).is_some() {
            self.tree.set_visible(self.bottom_tabs, visible);
            return;
        }
        if !visible {
            return;
        }
        let panes = self.bottom_panes.clone();
        if let Some(container) = self.restore_region(&panes, RegionSlot::Bottom) {
            self.bottom_tabs = container;
            self.tree.set_visible(container, true);
            self.remember_region_panes();
        }
    }

    pub fn bottom_visible(&self) -> bool {
        self.tree.tiles.get(self.bottom_tabs).is_some() && self.tree.is_visible(self.bottom_tabs)
    }

    pub fn set_right_visible(&mut self, visible: bool) {
        if self.tree.tiles.get(self.right_tabs).is_some() {
            self.tree.set_visible(self.right_tabs, visible);
            return;
        }
        if !visible {
            return;
        }
        let panes = self.right_panes.clone();
        if let Some(container) = self.restore_region(&panes, RegionSlot::Right) {
            self.right_tabs = container;
            self.tree.set_visible(container, true);
            self.remember_region_panes();
        }
    }

    pub fn right_visible(&self) -> bool {
        self.tree.tiles.get(self.right_tabs).is_some() && self.tree.is_visible(self.right_tabs)
    }

    /// 设备面板固定放在主区标签组，与接收/日志同级。
    ///
    /// 旧工作区可能把它留在右侧抽屉、或塞进一个隐藏的嵌套标签组里；启动时
    /// 挪回主区并设为可见。幂等，可安全地重复调用。
    pub fn ensure_devices_in_main_tabs(&mut self) {
        let devices = PanelId::builtin(PANEL_DEVICES);
        let Some(pane) = self.tree.tiles.find_pane(&devices) else {
            return;
        };
        let main_tabs = self.ensure_main_tabs();
        self.tree.set_visible(pane, true);
        if self.tree.tiles.parent_of(pane) == Some(main_tabs) {
            return;
        }
        // 先从原容器（可能是隐藏的嵌套标签组或右侧抽屉）摘下，再挂到主区。
        if let Some(parent) = self.tree.tiles.parent_of(pane)
            && let Some(Tile::Container(parent)) = self.tree.tiles.get_mut(parent)
        {
            parent.remove_child(pane);
        }
        if let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get_mut(main_tabs)
            && !tabs.children.contains(&pane)
        {
            tabs.children.push(pane);
        }
    }

    /// 记住底部/右侧区域当前容纳的面板，供区域容器被剪掉后重建。
    ///
    /// 在每帧 dock 渲染之后调用（`show_dock`），这样用户往区域里拖面板也会被记下来。
    pub fn remember_region_panes(&mut self) {
        if let Some(panes) = Self::region_panes(&self.tree.tiles, self.bottom_tabs) {
            self.bottom_panes = panes;
        }
        if let Some(panes) = Self::region_panes(&self.tree.tiles, self.right_tabs) {
            self.right_panes = panes;
        }
    }

    /// 发送器内容比当前面板高出 `deficit` 像素时，从同一父容器的兄弟面板借高度。
    ///
    /// Dock 面板高度是用户拖出的固定份额，不会跟随插件状态：插件工具栏增删
    /// 按钮、按钮换行或错误行出现时，底部内容会被裁掉。这里每帧把差额补回
    /// 发送器，兄弟面板不低于 [`MIN_PANE_SIZE`]。只处理垂直分割（默认的上下
    /// 布局）；发送器被拖进其它方向的容器时保持用户布局。返回是否真的调整。
    pub fn fit_sender_deficit(&mut self, deficit: f32) -> bool {
        const EPSILON: f32 = 0.5;
        if deficit <= EPSILON {
            return false;
        }
        let Some(sender) = self.tree.tiles.find_pane(&PanelId::builtin(PANEL_SENDER)) else {
            return false;
        };
        // 发送器 pane 的直接父容器通常是标签组；要调整的是通往发送器的那一支
        // 在最近垂直分割容器里的份额（默认布局里即底部标签组）。
        let Some((target, parent)) = self.vertical_split_ancestor(sender) else {
            return false;
        };
        let Some(Tile::Container(Container::Linear(linear))) = self.tree.tiles.get(parent) else {
            return false;
        };
        if linear.dir != LinearDir::Vertical {
            return false;
        }
        let children: Vec<TileId> = linear
            .children
            .iter()
            .copied()
            .filter(|child| self.tree.is_visible(*child))
            .collect();
        if !children.contains(&target) {
            return false;
        }
        let points: Vec<(TileId, f32)> = children
            .iter()
            .filter_map(|child| {
                self.tree
                    .tiles
                    .rect(*child)
                    .map(|rect| (*child, rect.height()))
            })
            .collect();
        let total_points: f32 = points.iter().map(|(_, height)| *height).sum();
        if total_points <= f32::EPSILON {
            return false;
        }
        let total_shares: f32 = children.iter().map(|child| linear.shares[*child]).sum();
        let shares_per_point = total_shares / total_points;
        let min_shares = MIN_PANE_SIZE * shares_per_point;
        let mut remaining = deficit * shares_per_point;
        let mut moved = 0.0;
        let mut new_shares: Vec<(TileId, f32)> = Vec::new();
        for (child, _) in &points {
            if *child == target {
                continue;
            }
            let share = linear.shares[*child];
            let spare = (share - min_shares).max(0.0);
            let take = spare.min(remaining);
            if take > 0.0 {
                new_shares.push((*child, share - take));
                remaining -= take;
                moved += take;
            }
        }
        if moved <= 0.0 {
            return false;
        }
        let Some(Tile::Container(Container::Linear(linear))) = self.tree.tiles.get_mut(parent)
        else {
            return false;
        };
        for (child, share) in new_shares {
            linear.shares.set_share(child, share);
        }
        let target_share = linear.shares[target];
        linear.shares.set_share(target, target_share + moved);
        true
    }

    /// 从 `tile` 沿父链向上找第一个垂直 `Linear` 父容器，
    /// 返回 `(该容器中通往 tile 的直接子项, 父容器 id)`。
    fn vertical_split_ancestor(&self, tile: TileId) -> Option<(TileId, TileId)> {
        let mut current = tile;
        loop {
            let parent = self.tree.tiles.parent_of(current)?;
            if let Some(Tile::Container(Container::Linear(linear))) = self.tree.tiles.get(parent)
                && linear.dir == LinearDir::Vertical
            {
                return Some((current, parent));
            }
            current = parent;
        }
    }

    /// 布局是否可用：根容器必须仍然存在。悬空的根会让 Dock 渲染成空白。
    pub fn is_usable(&self) -> bool {
        self.tree
            .root
            .is_some_and(|root| self.tree.tiles.get(root).is_some())
    }

    fn region_panes(tiles: &Tiles<PanelId>, container: TileId) -> Option<Vec<PanelId>> {
        let Some(Tile::Container(Container::Tabs(tabs))) = tiles.get(container) else {
            return None;
        };
        Some(
            tabs.children
                .iter()
                .filter_map(|child| match tiles.get(*child) {
                    Some(Tile::Pane(pane)) => Some(pane.clone()),
                    _ => None,
                })
                .collect(),
        )
    }

    /// 重建被拖空后剪掉的区域容器，并把该区域原本的面板搬回去。
    ///
    /// 面板来源：记住的原成员，不足时补该区域的默认成员。用户显式要求"显示这个
    /// 区域"，所以这些面板会从当前所在位置移动过去；一个都找不到时不重建。
    fn restore_region(&mut self, remembered: &[PanelId], slot: RegionSlot) -> Option<TileId> {
        // 用户可能已经把面板并成一个大标签组，连 main_tabs 都悬空了（默认布局的
        // 三个容器 id 全都不存在）。先修好主标签区，否则重建时会把不存在的 tile
        // 塞进树里，渲染出一块空白。
        self.main_tabs = self.ensure_main_tabs();

        let mut candidates: Vec<PanelId> = remembered.to_vec();
        for fallback in slot.default_panes() {
            if !candidates.contains(&fallback) {
                candidates.push(fallback);
            }
        }
        let mut panes: Vec<TileId> = Vec::new();
        for pane in candidates {
            if let Some(id) = self.tree.tiles.find_pane(&pane)
                && !panes.contains(&id)
            {
                panes.push(id);
            }
        }
        if panes.is_empty() {
            return None;
        }

        // 先摘出原父容器，再挂到新容器上；直接把已挂在别处的 tile 塞进新容器会
        // 让它在两棵树里同时存在。
        for pane in &panes {
            if let Some(parent_id) = self.tree.tiles.parent_of(*pane)
                && let Some(Tile::Container(parent)) = self.tree.tiles.get_mut(parent_id)
            {
                parent.remove_child(*pane);
            }
        }

        let container = self.tree.tiles.insert_tab_tile(panes.clone());
        let attached = self
            .tree
            .root
            .is_some_and(|root| self.attach_region_to_root(root, container, slot));
        if !attached {
            match self.tree.root {
                Some(root) => {
                    // 根容器方向不合适：把整棵树包进一个新的线性容器。
                    let mut wrapper = Linear::new(slot.root_linear_dir(), vec![root, container]);
                    wrapper.shares.set_share(container, slot.restored_share());
                    let wrapped = self.tree.tiles.insert_container(wrapper);
                    self.tree.root = Some(wrapped);
                }
                None => self.tree.root = Some(container),
            }
        }

        for pane in panes {
            self.tree.set_visible(pane, true);
        }
        Some(container)
    }

    /// 把区域容器挂到现有的根线性容器里。方向不匹配时返回 `false`。
    fn attach_region_to_root(&mut self, root: TileId, container: TileId, slot: RegionSlot) -> bool {
        let Some(Tile::Container(Container::Linear(linear))) = self.tree.tiles.get_mut(root) else {
            return false;
        };
        if linear.dir != slot.root_linear_dir() {
            return false;
        }
        // 底部区域插在主标签区之后，右侧区域放到最右。
        let insert_at = match slot {
            RegionSlot::Bottom => {
                let Some(main_index) = linear.children.iter().position(|c| *c == self.main_tabs)
                else {
                    return false;
                };
                main_index + 1
            }
            RegionSlot::Right => linear.children.len(),
        };
        linear.children.insert(insert_at, container);
        linear.shares.set_share(container, slot.restored_share());
        true
    }

    pub fn select_pane(&mut self, kind: &PanelId) -> bool {
        let Some(id) = self.tree.tiles.find_pane(kind) else {
            return false;
        };
        let mut child = id;
        let mut selected = false;
        while let Some(parent) = self.tree.tiles.parent_of(child) {
            if let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get_mut(parent) {
                tabs.set_active(child);
                selected = true;
            }
            child = parent;
        }
        selected
    }

    pub fn add_to_main_tabs(&mut self, kind: PanelId, activate: bool) {
        if let Some(id) = self.tree.tiles.find_pane(&kind) {
            if activate {
                self.select_pane(&kind);
            }
            self.tree.set_visible(id, true);
            return;
        }

        let main_tabs = self.ensure_main_tabs();
        let id = self.tree.tiles.insert_pane(kind);
        if let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get_mut(main_tabs) {
            tabs.add_child(id);
            if activate {
                tabs.set_active(id);
            }
        }
    }

    /// 打开由插件拥有的动态面板。第一个面板保持独立；同一插件创建第二个
    /// 面板时，自动建立父标签容器，将两个面板作为子标签收纳其中。
    pub fn add_to_plugin_tabs(&mut self, kind: PanelId, plugin_id: &str) {
        let Some(panel_id) = kind.dynamic_suffix().map(str::to_owned) else {
            self.add_to_main_tabs(kind, true);
            return;
        };

        if self.tree.tiles.find_pane(&kind).is_some() {
            self.plugin_panel_owners
                .insert(panel_id, plugin_id.to_owned());
            self.select_pane(&kind);
            return;
        }

        let group_id = self.plugin_groups.get(plugin_id).copied().filter(|id| {
            matches!(
                self.tree.tiles.get(*id),
                Some(Tile::Container(Container::Tabs(_)))
            )
        });
        if group_id.is_none() {
            self.plugin_groups.remove(plugin_id);
        }

        let existing_pane = self
            .plugin_panel_owners
            .iter()
            .find(|(_, owner)| owner.as_str() == plugin_id)
            .and_then(|(id, _)| self.tree.tiles.find_pane(&PanelId::dynamic(id)));

        let new_pane = self.tree.tiles.insert_pane(kind.clone());
        self.plugin_panel_owners
            .insert(panel_id, plugin_id.to_owned());

        if let Some(group_id) = group_id {
            if let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get_mut(group_id)
            {
                tabs.add_child(new_pane);
                tabs.set_active(new_pane);
            }
            self.select_pane(&kind);
            return;
        }

        let Some(existing_pane) = existing_pane else {
            // 插件的第一个面板：作为普通独立窗格插入。
            let main_tabs = self.ensure_main_tabs();
            if let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get_mut(main_tabs)
            {
                tabs.add_child(new_pane);
                tabs.set_active(new_pane);
            }
            self.select_pane(&kind);
            return;
        };

        // 必须在插入新 Tabs 容器前记录旧父节点。插入后 `existing_pane` 同时属于
        // 旧容器和新容器，`parent_of` 的返回顺序不保证；错误地取到新容器会把它
        // 加回自身，形成循环布局树并在渲染时栈溢出。
        let existing_parent = self.tree.tiles.parent_of(existing_pane);
        let group_id = self
            .tree
            .tiles
            .insert_tab_tile(vec![existing_pane, new_pane]);
        if let Some(parent_id) = existing_parent {
            if let Some(Tile::Container(parent)) = self.tree.tiles.get_mut(parent_id) {
                parent.remove_child(existing_pane);
                parent.add_child(group_id);
                if let Container::Tabs(tabs) = parent {
                    tabs.set_active(group_id);
                }
            }
        } else {
            self.tree.root = Some(group_id);
        }
        self.plugin_groups.insert(plugin_id.to_owned(), group_id);
        self.select_pane(&kind);
    }

    /// 返回可承载新标签的主标签栏。布局简化可能回收原来的容器，
    /// 此时优先复用当前可见标签栏，确保运行时新建面板不会成为孤立节点。
    fn ensure_main_tabs(&mut self) -> TileId {
        if matches!(
            self.tree.tiles.get(self.main_tabs),
            Some(Tile::Container(Container::Tabs(_)))
        ) {
            return self.main_tabs;
        }

        if let Some(existing_tabs) = self.tree.active_tiles().into_iter().rev().find(|id| {
            matches!(
                self.tree.tiles.get(*id),
                Some(Tile::Container(Container::Tabs(_)))
            )
        }) {
            self.main_tabs = existing_tabs;
            return existing_tabs;
        }

        let main_tabs = self.tree.tiles.insert_tab_tile(Vec::new());
        if let Some(root) = self
            .tree
            .root
            .filter(|id| self.tree.tiles.get(*id).is_some())
        {
            let new_root = self
                .tree
                .tiles
                .insert_horizontal_tile(vec![root, main_tabs]);
            self.tree.root = Some(new_root);
        } else {
            self.tree.root = Some(main_tabs);
        }
        self.main_tabs = main_tabs;
        main_tabs
    }

    pub fn remove_pane(&mut self, kind: &PanelId) {
        let plugin_id = kind
            .dynamic_suffix()
            .and_then(|id| self.plugin_panel_owners.remove(id));
        if let Some(id) = self.tree.tiles.find_pane(kind) {
            self.tree.remove_recursively(id);
        }
        if let Some(plugin_id) = plugin_id {
            self.collapse_plugin_group(&plugin_id);
        }
    }

    pub fn discard_dynamic_panes(&mut self) {
        let dynamic_ids: Vec<TileId> = self
            .tree
            .tiles
            .iter()
            .filter_map(|(id, tile)| match tile {
                Tile::Pane(kind) if kind.is_dynamic() => Some(*id),
                _ => None,
            })
            .collect();
        for id in dynamic_ids {
            self.tree.remove_recursively(id);
        }
        self.plugin_panel_owners.clear();
        self.plugin_groups.clear();
    }

    fn collapse_plugin_group(&mut self, plugin_id: &str) {
        let Some(group_id) = self.plugin_groups.get(plugin_id).copied() else {
            return;
        };
        let children = match self.tree.tiles.get(group_id) {
            Some(Tile::Container(Container::Tabs(tabs))) => tabs.children.clone(),
            _ => {
                self.plugin_groups.remove(plugin_id);
                return;
            }
        };

        match children.as_slice() {
            [] => {
                self.tree.remove_recursively(group_id);
            }
            [only_child] => {
                if let Some(parent_id) = self.tree.tiles.parent_of(group_id) {
                    if let Some(Tile::Container(parent)) = self.tree.tiles.get_mut(parent_id) {
                        parent.remove_child(group_id);
                        parent.add_child(*only_child);
                        if let Container::Tabs(tabs) = parent {
                            tabs.set_active(*only_child);
                        }
                    }
                } else {
                    self.tree.root = Some(*only_child);
                }
                self.tree.tiles.remove(group_id);
            }
            _ => return,
        }
        self.plugin_groups.remove(plugin_id);
    }

    pub fn plugin_group_id(&self, tile_id: TileId) -> Option<&str> {
        self.plugin_groups
            .iter()
            .find_map(|(plugin_id, id)| (*id == tile_id).then_some(plugin_id.as_str()))
    }

    /// 拖拽可以改变任意容器的父子关系。插件分组只是“由运行时自动创建”的
    /// 辅助元数据，不能在用户把其中的面板拆走后继续给一个普通标签组冠上插件名。
    ///
    /// 只保留仍然直接包含两个及以上、且全部归属于同一插件的动态面板的分组。
    /// 布局本身完全由用户的拖拽结果决定，不会在这里重新拼接或移动任何面板。
    pub fn reconcile_plugin_groups(&mut self) -> bool {
        let owners_before = self.plugin_panel_owners.len();
        self.plugin_panel_owners.retain(|panel_id, _| {
            self.tree
                .tiles
                .find_pane(&PanelId::dynamic(panel_id))
                .is_some()
        });

        let groups_before = self.plugin_groups.len();
        self.plugin_groups.retain(|plugin_id, group_id| {
            let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get(*group_id)
            else {
                return false;
            };

            tabs.children.len() >= 2
                && tabs.children.iter().all(|child_id| {
                    matches!(
                        self.tree.tiles.get(*child_id),
                        Some(Tile::Pane(panel_id))
                            if panel_id.is_dynamic()
                                && self
                                    .plugin_panel_owners
                                    .get(panel_id.dynamic_suffix().unwrap_or(""))
                                    == Some(plugin_id)
                    )
                })
        });

        owners_before != self.plugin_panel_owners.len() || groups_before != self.plugin_groups.len()
    }

    pub fn is_pane_visible(&self, kind: &PanelId) -> bool {
        self.tree
            .tiles
            .find_pane(kind)
            .is_some_and(|id| self.tree.active_tiles().contains(&id))
    }
}

#[cfg(test)]
mod tests {
    use super::super::PANEL_BUILTIN;
    use super::*;

    /// 把某个面板从它当前所在的容器里摘出来，再挂到目标标签容器上
    /// （等价于用户把它拖到另一组标签里）。
    fn drag_pane_into(layout: &mut TilesLayout, pane: &PanelId, destination: TileId) {
        let pane_id = layout
            .tree
            .tiles
            .find_pane(pane)
            .unwrap_or_else(|| panic!("{pane} 应当存在于布局中"));
        layout
            .tree
            .move_tile_to_container(pane_id, destination, 0, false);
        layout.tree.simplify(&simplification_options());
    }

    fn simplification_options() -> egui_tiles::SimplificationOptions {
        // 与 `crates/app/src/shared_shell.rs` 的 SharedTiles 保持一致。
        egui_tiles::SimplificationOptions {
            all_panes_must_have_tabs: true,
            prune_empty_tabs: true,
            prune_empty_containers: true,
            prune_single_child_tabs: false,
            ..Default::default()
        }
    }

    /// 布局里当前存在的面板集合。
    fn pane_set(layout: &TilesLayout) -> std::collections::BTreeSet<PanelId> {
        layout
            .tree
            .tiles
            .iter()
            .filter_map(|(_, tile)| match tile {
                Tile::Pane(pane) => Some(pane.clone()),
                _ => None,
            })
            .collect()
    }

    fn assert_same_panes(before: &std::collections::BTreeSet<PanelId>, after: &TilesLayout) {
        assert_eq!(
            pane_set(after),
            *before,
            "移动/重建区域不应丢失或凭空多出面板"
        );
    }

    #[test]
    fn moving_the_last_bottom_pane_away_prunes_the_region() {
        let mut layout = TilesLayout::current_default();
        layout.remember_region_panes();
        let before = pane_set(&layout);
        let main_tabs = layout.main_tabs;
        drag_pane_into(&mut layout, &PanelId::builtin(PANEL_SENDER), main_tabs);

        assert!(
            layout.tree.tiles.get(layout.bottom_tabs).is_none(),
            "底部容器被拖空后应当被剪掉"
        );
        assert!(!layout.bottom_visible());
        assert_same_panes(&before, &layout);
    }

    #[test]
    fn showing_the_bottom_region_rebuilds_it_with_its_previous_panes() {
        let mut layout = TilesLayout::current_default();
        layout.remember_region_panes();
        let before = pane_set(&layout);
        let main_tabs = layout.main_tabs;
        drag_pane_into(&mut layout, &PanelId::builtin(PANEL_SENDER), main_tabs);

        layout.set_bottom_visible(true);

        assert!(layout.bottom_visible(), "显式要求显示底部区域后应当可见");
        let sender = layout
            .tree
            .tiles
            .find_pane(&PanelId::builtin(PANEL_SENDER))
            .expect("发送器仍然存在");
        assert_eq!(
            layout.tree.tiles.parent_of(sender),
            Some(layout.bottom_tabs),
            "重建后的底部区域应当接纳它原来的面板"
        );
        assert_same_panes(&before, &layout);
    }

    #[test]
    fn showing_the_right_region_rebuilds_it_with_its_previous_panes() {
        let mut layout = TilesLayout::current_default();
        layout.remember_region_panes();
        let before = pane_set(&layout);
        let main_tabs = layout.main_tabs;
        drag_pane_into(&mut layout, &PanelId::builtin(PANEL_DEVICES), main_tabs);
        assert!(layout.tree.tiles.get(layout.right_tabs).is_none());

        layout.set_right_visible(true);

        assert!(layout.right_visible(), "显式要求显示右侧区域后应当可见");
        let id = layout
            .tree
            .tiles
            .find_pane(&PanelId::builtin(PANEL_DEVICES))
            .expect("设备面板仍然存在");
        assert_eq!(
            layout.tree.tiles.parent_of(id),
            Some(layout.right_tabs),
            "设备面板应当回到重建后的右侧区域"
        );
        assert_same_panes(&before, &layout);
    }

    #[test]
    fn hiding_a_region_keeps_it_reopenable() {
        let mut layout = TilesLayout::current_default();
        layout.remember_region_panes();
        layout.set_bottom_visible(false);
        assert!(!layout.bottom_visible());

        layout.set_bottom_visible(true);
        assert!(layout.bottom_visible(), "隐藏不应破坏容器，之后还能再打开");
        let sender = layout
            .tree
            .tiles
            .find_pane(&PanelId::builtin(PANEL_SENDER))
            .expect("发送器仍然存在");
        assert_eq!(
            layout.tree.tiles.parent_of(sender),
            Some(layout.bottom_tabs)
        );
    }

    /// 树里引用的每个 child 都必须真实存在：把悬空的 TileId 塞进树会让 Dock
    /// 渲染出一块空白（"MISSING TILE"），而且用户无法用拖拽修回来。
    fn assert_no_dangling_children(layout: &TilesLayout) {
        fn walk(layout: &TilesLayout, id: TileId) {
            let Some(tile) = layout.tree.tiles.get(id) else {
                panic!("#{id:?} 被引用但不存在");
            };
            if let Tile::Container(container) = tile {
                for child in container.children() {
                    walk(layout, *child);
                }
            }
        }
        if let Some(root) = layout.tree.root {
            walk(layout, root);
        }
    }

    /// 复现用户那种"所有面板挤进一个标签组"的状态：三个命名区域容器全都不存在。
    fn layout_without_named_regions() -> TilesLayout {
        let mut tiles = Tiles::default();
        let panes = PANEL_BUILTIN
            .iter()
            .map(|id| tiles.insert_pane(PanelId::builtin(id)))
            .collect::<Vec<_>>();
        let group = tiles.insert_tab_tile(panes);
        let tree = Tree::new("hardware-workbench-layout", group, tiles);
        TilesLayout {
            tree,
            main_tabs: TileId::from_u64(9_000),
            bottom_tabs: TileId::from_u64(9_001),
            right_tabs: TileId::from_u64(9_002),
            plugin_panel_owners: BTreeMap::new(),
            plugin_groups: BTreeMap::new(),
            bottom_panes: Vec::new(),
            right_panes: Vec::new(),
        }
    }

    #[test]
    fn rebuilding_regions_works_even_when_the_named_containers_are_gone() {
        let mut layout = layout_without_named_regions();
        let before = pane_set(&layout);
        layout.remember_region_panes();

        layout.set_bottom_visible(true);
        assert!(
            layout.bottom_visible(),
            "区域应当在没有任何命名容器时也能重建"
        );
        assert_no_dangling_children(&layout);
        assert_same_panes(&before, &layout);

        layout.set_right_visible(true);
        assert!(layout.right_visible());
        assert_no_dangling_children(&layout);
        assert_same_panes(&before, &layout);

        // 重建后的底部/右侧确实拿到了默认成员。
        for pane in [PANEL_TERMINAL, PANEL_LOGS, PANEL_SENDER] {
            let id = layout
                .tree
                .tiles
                .find_pane(&PanelId::builtin(pane))
                .expect("面板存在");
            assert!(
                layout.tree.tiles.parent_of(id).is_some(),
                "{pane} 不应游离在树外"
            );
        }
    }

    /// 渲染一帧以填充各 tile 的 rect：`fit_sender_deficit` 依赖上一帧布局尺寸。
    fn render_layout(layout: &mut TilesLayout, size: egui::Vec2) {
        struct Blank;
        impl egui_tiles::Behavior<PanelId> for Blank {
            fn tab_title_for_pane(&mut self, pane: &PanelId) -> egui::WidgetText {
                pane.to_string().into()
            }

            fn pane_ui(
                &mut self,
                _ui: &mut egui::Ui,
                _tile_id: TileId,
                _pane: &mut PanelId,
            ) -> egui_tiles::UiResponse {
                egui_tiles::UiResponse::None
            }

            fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
                // 与应用的 SharedTiles 一致：默认值会剪掉只有一个面板的标签组，
                // 底部容器从树里消失后 rect 也就取不到了。
                simplification_options()
            }
        }
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut behavior = Blank;
        let _ = ctx.run_ui(raw, |ui| layout.tree.ui(&mut behavior, ui));
    }

    #[test]
    fn sender_deficit_grows_the_bottom_region() {
        let mut layout = TilesLayout::current_default();
        let size = egui::vec2(1000.0, 800.0);
        render_layout(&mut layout, size);

        let bottom_before = layout
            .tree
            .tiles
            .rect(layout.bottom_tabs)
            .expect("底部容器已布局")
            .height();
        let main_before = layout
            .tree
            .tiles
            .rect(layout.main_tabs)
            .expect("主区已布局")
            .height();
        assert!(!layout.fit_sender_deficit(0.0), "没有差额时不应调整");
        assert!(
            layout.fit_sender_deficit(40.0),
            "发送器内容放不下时应自动增高"
        );

        render_layout(&mut layout, size);
        let bottom_after = layout
            .tree
            .tiles
            .rect(layout.bottom_tabs)
            .expect("底部容器已布局")
            .height();
        let main_after = layout
            .tree
            .tiles
            .rect(layout.main_tabs)
            .expect("主区已布局")
            .height();

        assert!(
            (bottom_after - bottom_before - 40.0).abs() <= 1.5,
            "底部区域应增高约 40pt：{bottom_before} -> {bottom_after}"
        );
        assert!(
            (main_before - main_after - 40.0).abs() <= 1.5,
            "差额应从主区借出：{main_before} -> {main_after}"
        );
    }

    #[test]
    fn sender_deficit_keeps_the_sibling_above_the_minimum() {
        let mut layout = TilesLayout::current_default();
        let size = egui::vec2(1000.0, 800.0);
        render_layout(&mut layout, size);

        assert!(
            layout.fit_sender_deficit(2000.0),
            "过大的差额也应借到兄弟允许的部分"
        );
        render_layout(&mut layout, size);

        let main_after = layout
            .tree
            .tiles
            .rect(layout.main_tabs)
            .expect("主区已布局")
            .height();
        assert!(
            main_after >= MIN_PANE_SIZE - 1.5,
            "兄弟面板不能被压到 {MIN_PANE_SIZE} 以下：{main_after}"
        );
    }

    #[test]
    fn default_layout_puts_devices_next_to_terminal_and_logs() {
        let layout = TilesLayout::current_default();
        let devices = layout
            .tree
            .tiles
            .find_pane(&PanelId::builtin(PANEL_DEVICES))
            .expect("设备面板存在");
        assert_eq!(
            layout.tree.tiles.parent_of(devices),
            Some(layout.main_tabs),
            "设备应与接收/日志同级放在主标签区"
        );
        assert!(layout.tree.is_visible(devices), "设备标签默认可见");
        assert!(!layout.right_visible(), "不再有独立的设备抽屉");
    }

    #[test]
    fn startup_migration_moves_devices_into_main_tabs() {
        // 复刻旧工作区：设备被塞进一个隐藏的嵌套标签组。
        let mut tiles = Tiles::default();
        let terminal = tiles.insert_pane(PanelId::builtin(PANEL_TERMINAL));
        let logs = tiles.insert_pane(PanelId::builtin(PANEL_LOGS));
        let sender = tiles.insert_pane(PanelId::builtin(PANEL_SENDER));
        let devices = tiles.insert_pane(PanelId::builtin(PANEL_DEVICES));
        let hidden = tiles.insert_tab_tile(vec![devices]);
        let main_tabs = tiles.insert_tab_tile(vec![hidden, logs, terminal]);
        let sender_tabs = tiles.insert_tab_tile(vec![sender]);
        let root = tiles.insert_vertical_tile(vec![main_tabs, sender_tabs]);
        let mut tree = Tree::new("migration", root, tiles);
        tree.set_visible(hidden, false);
        let mut layout = TilesLayout {
            tree,
            main_tabs,
            bottom_tabs: sender_tabs,
            right_tabs: TileId::from_u64(u64::MAX),
            plugin_panel_owners: BTreeMap::new(),
            plugin_groups: BTreeMap::new(),
            bottom_panes: Vec::new(),
            right_panes: Vec::new(),
        };

        layout.ensure_devices_in_main_tabs();

        let devices = layout
            .tree
            .tiles
            .find_pane(&PanelId::builtin(PANEL_DEVICES))
            .expect("设备面板仍然存在");
        assert_eq!(
            layout.tree.tiles.parent_of(devices),
            Some(main_tabs),
            "启动迁移应把设备移到主标签组"
        );
        assert!(layout.tree.is_visible(devices), "迁移后设备标签必须可见");
    }
}
