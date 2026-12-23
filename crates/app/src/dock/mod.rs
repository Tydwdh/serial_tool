//! 多窗格 Dock 树模型（纯逻辑，可单测）。
//!
//! 对应原工程 `egui_tiles` 的核心行为：
//! - 每个窗格持有若干标签与激活标签；
//! - 窗格可被横向/纵向拆分，并按比例分配空间；
//! - 拖拽标签到另一窗格中心 = 合并为标签；拖到边缘 = 创建新拆分窗格；
//! - 从窗格移走最后一个标签时，该窗格自动折叠回收；
//! - 面板全局唯一，不允许同一面板出现在两个窗格。
//!
//! serialization 归档。

pub(crate) mod legacy;
pub(crate) mod panels;
pub(crate) mod tabs;
pub(crate) mod view;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelKind {
    Terminal,
    Logs,
    Devices,
    Ssh,
    Sender,
    Plugin(u64),
}

impl PanelKind {
    pub fn title(self) -> &'static str {
        match self {
            PanelKind::Terminal => "接收",
            PanelKind::Logs => "日志",
            PanelKind::Devices => "设备",
            PanelKind::Ssh => "SSH",
            PanelKind::Sender => "发送",
            PanelKind::Plugin(_) => "插件",
        }
    }

    /// 旧 `workspace.json` 布局里使用的面板 id。
    pub fn title_id(self) -> &'static str {
        match self {
            PanelKind::Terminal => "terminal",
            PanelKind::Logs => "logs",
            PanelKind::Devices => "devices",
            PanelKind::Ssh => "ssh",
            PanelKind::Sender => "sender",
            PanelKind::Plugin(_) => "plugin",
        }
    }

    pub fn meta(self) -> &'static str {
        match self {
            PanelKind::Terminal => "串口收发",
            PanelKind::Logs => "系统日志",
            PanelKind::Devices => "端口与参数",
            PanelKind::Ssh => "SSH / 串口控制台",
            PanelKind::Sender => "指令与周期发送",
            PanelKind::Plugin(_) => "插件面板",
        }
    }

    pub fn builtin_panels() -> [PanelKind; 5] {
        [
            PanelKind::Terminal,
            PanelKind::Logs,
            PanelKind::Devices,
            PanelKind::Ssh,
            PanelKind::Sender,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// 左右并排。
    Horizontal,
    /// 上下堆叠。
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropZone {
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

/// 拖拽标签的载荷（GPUI `on_drag` / `on_drop`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabDrag {
    pub pane_id: u64,
    pub panel: PanelKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabPane {
    pub id: u64,
    pub tabs: Vec<PanelKind>,
    #[serde(default)]
    pub active: usize,
}

impl TabPane {
    pub fn active_panel(&self) -> Option<PanelKind> {
        self.tabs
            .get(self.active)
            .copied()
            .or_else(|| self.tabs.first().copied())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitNode {
    pub id: u64,
    pub axis: Axis,
    pub ratio: f32,
    pub first: Box<DockNode>,
    pub second: Box<DockNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DockNode {
    Tabs(TabPane),
    Split(SplitNode),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DockTree {
    pub root: DockNode,
    #[serde(default)]
    pub next_id: u64,
}

pub const MIN_SPLIT_RATIO: f32 = 0.15;
pub const MAX_SPLIT_RATIO: f32 = 0.85;
const DEFAULT_PANE_ID: u64 = 1;
pub(crate) const DEFAULT_SENDER_RATIO: f32 = 0.66;

impl Default for DockTree {
    fn default() -> Self {
        let main = DockNode::Tabs(TabPane {
            id: DEFAULT_PANE_ID,
            tabs: vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices],
            active: 0,
        });
        let sender = DockNode::Tabs(TabPane {
            id: DEFAULT_PANE_ID + 1,
            tabs: vec![PanelKind::Sender],
            active: 0,
        });
        Self {
            root: DockNode::Split(SplitNode {
                id: DEFAULT_PANE_ID + 2,
                axis: Axis::Vertical,
                ratio: DEFAULT_SENDER_RATIO,
                first: Box::new(main),
                second: Box::new(sender),
            }),
            next_id: DEFAULT_PANE_ID + 3,
        }
    }
}

impl DockTree {
    /// 从旧 `workspace.json` 的 `panels.dock` 迁移可见布局。
    ///
    /// 返回 `(DockTree, sender_visible)`；旧文件没有 `dock` 字段时返回 `None`。
    /// 中心标签页映射到主窗格；若旧右侧栏可见且包含设备面板，则映射为水平拆分。
    pub fn from_legacy_workspace(
        value: &serde_json::Value,
    ) -> Option<(Self, Option<bool>, Option<f32>)> {
        let panels = value.get("panels").unwrap_or(value);
        if let Some(migrated) = legacy::migrate_tiles(panels) {
            return Some(migrated);
        }
        let dock = panels.get("dock")?;
        let mut center_tabs = legacy_tabs(dock, "/center/tabs");
        if center_tabs.is_empty() {
            center_tabs = vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices];
        }
        let active = legacy_active(dock, "/center/active", &center_tabs);
        let right_visible = dock
            .get("right_visible")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let mut seen = center_tabs.clone();
        let right_tabs: Vec<PanelKind> = legacy_tabs(dock, "/right/tabs")
            .into_iter()
            .filter(|panel| !seen.contains(panel))
            .collect();
        if !right_visible {
            // 右侧栏隐藏时，把旧布局里未展示的其余内置面板补进中心标签栏，
            // 否则迁移后设备等面板会永远无法打开。
            for panel in [PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices] {
                if !seen.contains(&panel) {
                    center_tabs.push(panel);
                    seen.push(panel);
                }
            }
        }
        seen.extend(right_tabs.iter().copied());
        let right_active = legacy_active(dock, "/right/active", &right_tabs);
        let center = DockNode::Tabs(TabPane {
            id: DEFAULT_PANE_ID,
            tabs: center_tabs,
            active,
        });
        let (root, next_id) = if right_visible && !right_tabs.is_empty() {
            let right = DockNode::Tabs(TabPane {
                id: 2,
                tabs: right_tabs,
                active: right_active,
            });
            (
                DockNode::Split(SplitNode {
                    id: 3,
                    axis: Axis::Horizontal,
                    ratio: 0.75,
                    first: Box::new(center),
                    second: Box::new(right),
                }),
                4,
            )
        } else {
            (center, DEFAULT_PANE_ID + 1)
        };
        let sender_visible = dock
            .get("bottom_visible")
            .and_then(serde_json::Value::as_bool);
        Some((Self { root, next_id }.sanitized(), sender_visible, None))
    }

    /// 清洗反序列化结果：去重面板、删除空窗格、折叠单子拆分、修正 next_id。
    pub fn sanitized(self) -> Self {
        let mut seen = Vec::new();
        let Some(root) = sanitize_node(self.root, &mut seen) else {
            return Self::default();
        };
        let max_id = max_node_id(&root, self.next_id.saturating_sub(1));
        Self {
            root,
            next_id: max_id.saturating_add(1),
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    pub(crate) fn collapse(&mut self) {
        let root = std::mem::replace(&mut self.root, DockNode::Tabs(empty_pane(0)));
        match prune_node(root) {
            Some(node) => self.root = node,
            None => {
                let fresh = DockTree::default();
                self.root = fresh.root;
                self.next_id = fresh.next_id;
            }
        }
    }

    pub fn find_pane(&self, pane_id: u64) -> Option<&TabPane> {
        find_pane_node(&self.root, pane_id)
    }

    fn find_pane_mut(&mut self, pane_id: u64) -> Option<&mut TabPane> {
        find_pane_node_mut(&mut self.root, pane_id)
    }

    #[cfg(test)]
    pub fn find_split(&self, split_id: u64) -> Option<&SplitNode> {
        find_split_node(&self.root, split_id)
    }

    pub fn activate(&mut self, pane_id: u64, panel: PanelKind) -> bool {
        let Some(pane) = self.find_pane_mut(pane_id) else {
            return false;
        };
        let Some(index) = pane.tabs.iter().position(|tab| *tab == panel) else {
            return false;
        };
        if pane.active == index {
            return false;
        }
        pane.active = index;
        true
    }

    /// 是否有某个窗格的激活标签是 `panel`。
    pub fn active_contains(&self, panel: PanelKind) -> bool {
        active_contains_node(&self.root, panel)
    }

    pub fn contains(&self, panel: PanelKind) -> bool {
        contains_node(&self.root, panel)
    }

    pub fn set_split_ratio(&mut self, split_id: u64, ratio: f32) -> bool {
        let Some(split) = find_split_node_mut(&mut self.root, split_id) else {
            return false;
        };
        let ratio = if ratio.is_finite() {
            ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
        } else {
            0.5
        };
        if (split.ratio - ratio).abs() < f32::EPSILON {
            return false;
        }
        split.ratio = ratio;
        true
    }

    fn add_tab(&mut self, pane_id: u64, panel: PanelKind) -> bool {
        let Some(pane) = self.find_pane_mut(pane_id) else {
            return false;
        };
        if pane.tabs.contains(&panel) {
            pane.active = pane.tabs.iter().position(|tab| *tab == panel).unwrap_or(0);
            return false;
        }
        pane.tabs.push(panel);
        pane.active = pane.tabs.len() - 1;
        true
    }

    fn remove_tab(&mut self, pane_id: u64, panel: PanelKind) -> bool {
        let Some(pane) = self.find_pane_mut(pane_id) else {
            return false;
        };
        let Some(index) = pane.tabs.iter().position(|tab| *tab == panel) else {
            return false;
        };
        pane.tabs.remove(index);
        if pane.tabs.is_empty() {
            pane.active = 0;
        } else if index < pane.active {
            pane.active -= 1;
        } else if pane.active >= pane.tabs.len() {
            pane.active = pane.tabs.len() - 1;
        }
        true
    }

    fn split_with_new_pane(&mut self, target_pane: u64, panel: PanelKind, zone: DropZone) -> bool {
        let new_pane_id = self.alloc_id();
        let split_id = self.alloc_id();
        let axis = match zone {
            DropZone::Left | DropZone::Right => Axis::Horizontal,
            DropZone::Top | DropZone::Bottom => Axis::Vertical,
            DropZone::Center => return false,
        };
        let new_node = DockNode::Tabs(TabPane {
            id: new_pane_id,
            tabs: vec![panel],
            active: 0,
        });
        insert_split(&mut self.root, target_pane, split_id, axis, zone, new_node)
    }

    /// 执行一次标签拖放。返回布局是否发生变化。
    ///
    /// - `Center`：把标签移入目标窗格并激活（同窗格只激活）。
    /// - 边缘：从来源窗格移除标签；若目标窗格在移除后仍有效，则目标窗格与
    ///   新窗格按方向拆分。同窗格向边缘拖动要求该窗格至少有两个标签。
    pub fn drop_tab(&mut self, drag: TabDrag, target_pane: u64, zone: DropZone) -> bool {
        if self.find_pane(target_pane).is_none() || self.find_pane(drag.pane_id).is_none() {
            return false;
        }
        match zone {
            DropZone::Center => {
                if drag.pane_id == target_pane {
                    return self.activate(target_pane, drag.panel);
                }
                if self
                    .find_pane(target_pane)
                    .is_some_and(|pane| pane.tabs.contains(&drag.panel))
                {
                    return self.activate(target_pane, drag.panel);
                }
                if !self.remove_tab(drag.pane_id, drag.panel) {
                    return false;
                }
                self.collapse();
                if self.add_tab(target_pane, drag.panel) {
                    self.collapse();
                    true
                } else {
                    false
                }
            }
            DropZone::Left | DropZone::Right | DropZone::Top | DropZone::Bottom => {
                if drag.pane_id == target_pane {
                    let tab_count = self
                        .find_pane(target_pane)
                        .map(|pane| pane.tabs.len())
                        .unwrap_or(0);
                    if tab_count < 2 {
                        return false;
                    }
                    if !self.remove_tab(drag.pane_id, drag.panel) {
                        return false;
                    }
                    self.split_with_new_pane(target_pane, drag.panel, zone)
                } else {
                    if !self.remove_tab(drag.pane_id, drag.panel) {
                        return false;
                    }
                    self.collapse();
                    if self.find_pane(target_pane).is_none() {
                        return false;
                    }
                    self.split_with_new_pane(target_pane, drag.panel, zone)
                }
            }
        }
    }

    pub fn reset(&mut self) {
        let plugin_ids = self.plugin_panel_ids();
        let mut fresh = DockTree::default();
        for id in plugin_ids {
            fresh.open_plugin_panel(id);
        }
        *self = fresh;
    }

    /// 动态插件标签只在运行期存在；持久化/加载时剔除，避免卸载或禁用的插件留下孤儿标签。
    pub fn without_plugin_panels(&self) -> Self {
        let mut tree = self.clone();
        for pane in tree.root.panes_mut() {
            let active_panel = pane.active_panel();
            let has_plugin = pane
                .tabs
                .iter()
                .any(|tab| matches!(tab, PanelKind::Plugin(_)));
            if !has_plugin {
                continue;
            }
            pane.tabs.retain(|tab| !matches!(tab, PanelKind::Plugin(_)));
            if pane.tabs.is_empty() {
                pane.active = 0;
                continue;
            }
            pane.active = active_panel
                .and_then(|panel| pane.tabs.iter().position(|tab| *tab == panel))
                .unwrap_or_else(|| pane.active.min(pane.tabs.len().saturating_sub(1)));
        }
        tree.collapse();
        tree.sanitized()
    }

    fn plugin_panel_ids(&self) -> Vec<u64> {
        let mut ids = Vec::new();
        for pane in self.root.panes() {
            for tab in &pane.tabs {
                if let PanelKind::Plugin(id) = tab {
                    ids.push(*id);
                }
            }
        }
        ids
    }

    /// 将已有面板切为当前激活标签；返回是否真的改变了激活标签。
    pub fn focus_panel_any(&mut self, panel: PanelKind) -> bool {
        let pane = self
            .root
            .panes_mut()
            .into_iter()
            .find(|pane| pane.tabs.contains(&panel));
        let Some(pane) = pane else {
            return false;
        };
        let index = pane.tabs.iter().position(|tab| *tab == panel).unwrap_or(0);
        if pane.active == index {
            return false;
        }
        pane.active = index;
        true
    }

    pub fn open_plugin_panel(&mut self, id: u64) -> bool {
        let panel = PanelKind::Plugin(id);
        if self
            .root
            .panes()
            .iter()
            .any(|pane| pane.tabs.contains(&panel))
        {
            return self.focus_panel_any(panel);
        }
        let Some(pane) = self.root.panes_mut().into_iter().next() else {
            self.reset();
            return self.open_plugin_panel(id);
        };
        pane.tabs.push(panel);
        pane.active = pane.tabs.len().saturating_sub(1);
        true
    }

    pub fn close_plugin_panel(&mut self, id: u64) -> bool {
        let panel = PanelKind::Plugin(id);
        for pane in self.root.panes_mut() {
            if let Some(index) = pane.tabs.iter().position(|tab| *tab == panel) {
                pane.tabs.remove(index);
                if index < pane.active {
                    pane.active = pane.active.saturating_sub(1);
                }
                pane.active = pane.active.min(pane.tabs.len().saturating_sub(1));
                self.collapse();
                if self
                    .root
                    .panes()
                    .into_iter()
                    .all(|pane| pane.tabs.is_empty())
                {
                    self.reset();
                }
                return true;
            }
        }
        false
    }
}

pub(crate) trait DockNodePanes {
    fn panes(&self) -> Vec<&TabPane>;
    fn panes_mut(&mut self) -> Vec<&mut TabPane>;
}

impl DockNodePanes for DockNode {
    fn panes(&self) -> Vec<&TabPane> {
        match self {
            DockNode::Tabs(pane) => vec![pane],
            DockNode::Split(split) => {
                let mut out = split.first.panes();
                out.extend(split.second.panes());
                out
            }
        }
    }

    fn panes_mut(&mut self) -> Vec<&mut TabPane> {
        match self {
            DockNode::Tabs(pane) => vec![pane],
            DockNode::Split(split) => {
                let mut out = split.first.panes_mut();
                out.extend(split.second.panes_mut());
                out
            }
        }
    }
}

fn empty_pane(id: u64) -> TabPane {
    TabPane {
        id,
        tabs: Vec::new(),
        active: 0,
    }
}

fn legacy_parse_panel(name: &str) -> Option<PanelKind> {
    match name {
        "terminal" => Some(PanelKind::Terminal),
        "logs" => Some(PanelKind::Logs),
        "devices" => Some(PanelKind::Devices),
        "ssh" => Some(PanelKind::Ssh),
        "sender" => Some(PanelKind::Sender),
        _ => None,
    }
}

fn legacy_tabs(dock: &serde_json::Value, pointer: &str) -> Vec<PanelKind> {
    dock.pointer(pointer)
        .and_then(serde_json::Value::as_array)
        .map(|array| {
            array
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter_map(legacy_parse_panel)
                .collect()
        })
        .unwrap_or_default()
}

fn legacy_active(dock: &serde_json::Value, pointer: &str, tabs: &[PanelKind]) -> usize {
    dock.pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .and_then(|id| tabs.iter().position(|panel| panel.title_id() == id))
        .unwrap_or(0)
        .min(tabs.len().saturating_sub(1))
}

fn find_pane_node(node: &DockNode, pane_id: u64) -> Option<&TabPane> {
    match node {
        DockNode::Tabs(pane) => (pane.id == pane_id).then_some(pane),
        DockNode::Split(split) => {
            find_pane_node(&split.first, pane_id).or_else(|| find_pane_node(&split.second, pane_id))
        }
    }
}

fn find_pane_node_mut(node: &mut DockNode, pane_id: u64) -> Option<&mut TabPane> {
    match node {
        DockNode::Tabs(pane) => (pane.id == pane_id).then_some(pane),
        DockNode::Split(split) => find_pane_node_mut(&mut split.first, pane_id)
            .or_else(|| find_pane_node_mut(&mut split.second, pane_id)),
    }
}

#[cfg(test)]
fn find_split_node(node: &DockNode, split_id: u64) -> Option<&SplitNode> {
    match node {
        DockNode::Tabs(_) => None,
        DockNode::Split(split) => {
            if split.id == split_id {
                Some(split)
            } else {
                find_split_node(&split.first, split_id)
                    .or_else(|| find_split_node(&split.second, split_id))
            }
        }
    }
}

fn find_split_node_mut(node: &mut DockNode, split_id: u64) -> Option<&mut SplitNode> {
    match node {
        DockNode::Tabs(_) => None,
        DockNode::Split(split) => {
            if split.id == split_id {
                Some(split)
            } else if let Some(found) = find_split_node_mut(&mut split.first, split_id) {
                Some(found)
            } else {
                find_split_node_mut(&mut split.second, split_id)
            }
        }
    }
}

pub(crate) fn contains_node(node: &DockNode, panel: PanelKind) -> bool {
    match node {
        DockNode::Tabs(pane) => pane.tabs.contains(&panel),
        DockNode::Split(split) => {
            contains_node(&split.first, panel) || contains_node(&split.second, panel)
        }
    }
}

fn active_contains_node(node: &DockNode, panel: PanelKind) -> bool {
    match node {
        DockNode::Tabs(pane) => pane.active_panel() == Some(panel),
        DockNode::Split(split) => {
            active_contains_node(&split.first, panel) || active_contains_node(&split.second, panel)
        }
    }
}

/// 将目标窗格替换为拆分节点，原有窗格作为 `first`/`second` 的一侧。
fn insert_split(
    node: &mut DockNode,
    target_pane: u64,
    split_id: u64,
    axis: Axis,
    zone: DropZone,
    new_node: DockNode,
) -> bool {
    match node {
        DockNode::Tabs(pane) => {
            if pane.id != target_pane {
                return false;
            }
            let placeholder = DockNode::Tabs(empty_pane(0));
            let old = std::mem::replace(node, placeholder);
            let split = match zone {
                DropZone::Left | DropZone::Top => SplitNode {
                    id: split_id,
                    axis,
                    ratio: 0.5,
                    first: Box::new(new_node),
                    second: Box::new(old),
                },
                DropZone::Right | DropZone::Bottom => SplitNode {
                    id: split_id,
                    axis,
                    ratio: 0.5,
                    first: Box::new(old),
                    second: Box::new(new_node),
                },
                DropZone::Center => return false,
            };
            *node = DockNode::Split(split);
            true
        }
        DockNode::Split(split) => {
            insert_split(
                &mut split.first,
                target_pane,
                split_id,
                axis,
                zone,
                new_node.clone(),
            ) || insert_split(
                &mut split.second,
                target_pane,
                split_id,
                axis,
                zone,
                new_node,
            )
        }
    }
}

fn prune_node(node: DockNode) -> Option<DockNode> {
    match node {
        DockNode::Tabs(pane) => (!pane.tabs.is_empty()).then_some(DockNode::Tabs(pane)),
        DockNode::Split(split) => match (prune_node(*split.first), prune_node(*split.second)) {
            (Some(first), Some(second)) => Some(DockNode::Split(SplitNode {
                id: split.id,
                axis: split.axis,
                ratio: split.ratio,
                first: Box::new(first),
                second: Box::new(second),
            })),
            (Some(only), None) | (None, Some(only)) => Some(only),
            (None, None) => None,
        },
    }
}

fn sanitize_node(node: DockNode, seen: &mut Vec<PanelKind>) -> Option<DockNode> {
    match node {
        DockNode::Tabs(mut pane) => {
            pane.tabs.retain(|panel| {
                if seen.contains(panel) {
                    false
                } else {
                    seen.push(*panel);
                    true
                }
            });
            if pane.tabs.is_empty() {
                return None;
            }
            if pane.active >= pane.tabs.len() {
                pane.active = pane.tabs.len() - 1;
            }
            Some(DockNode::Tabs(pane))
        }
        DockNode::Split(split) => {
            let first = sanitize_node(*split.first, seen);
            let second = sanitize_node(*split.second, seen);
            let ratio = if split.ratio.is_finite() {
                split.ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
            } else {
                0.5
            };
            match (first, second) {
                (Some(first), Some(second)) => Some(DockNode::Split(SplitNode {
                    id: split.id,
                    axis: split.axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                })),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            }
        }
    }
}

fn max_node_id(node: &DockNode, mut max_id: u64) -> u64 {
    match node {
        DockNode::Tabs(pane) => max_id.max(pane.id),
        DockNode::Split(split) => {
            max_id = max_id.max(split.id);
            max_id = max_node_id(&split.first, max_id);
            max_node_id(&split.second, max_id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal_tab_count(tree: &DockTree, pane_id: u64) -> usize {
        tree.find_pane(pane_id)
            .map(|pane| pane.tabs.len())
            .unwrap_or(0)
    }

    fn three_tab_tree() -> DockTree {
        DockTree {
            root: DockNode::Tabs(TabPane {
                id: 1,
                tabs: vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices],
                active: 0,
            }),
            next_id: 2,
        }
    }

    #[test]
    fn effective_split_ratio_reserves_sender_height_only_when_needed() {
        use view::{SENDER_MIN_PANE_HEIGHT, effective_split_ratio};

        let normal = effective_split_ratio(0.72, Axis::Vertical, false, true, 720.0);
        assert!((normal - 0.72).abs() < 1e-6);
        let compact = effective_split_ratio(0.72, Axis::Vertical, false, true, 570.0);
        assert!((compact - (1.0 - SENDER_MIN_PANE_HEIGHT / 570.0)).abs() < 1e-6);
        let sender_first = effective_split_ratio(0.2, Axis::Vertical, true, false, 570.0);
        assert!((sender_first - SENDER_MIN_PANE_HEIGHT / 570.0).abs() < 1e-6);
        let horizontal = effective_split_ratio(0.72, Axis::Horizontal, false, true, 300.0);
        assert!((horizontal - 0.72).abs() < 1e-6);
        let fallback = effective_split_ratio(f32::NAN, Axis::Horizontal, false, true, 300.0);
        assert!((fallback - DEFAULT_SENDER_RATIO).abs() < 1e-6);
    }

    #[test]
    fn default_has_main_tabs_and_docked_sender_below() {
        let tree = DockTree::default();
        let DockNode::Split(split) = &tree.root else {
            panic!("default layout must split main and sender");
        };
        assert_eq!(split.axis, Axis::Vertical);
        assert!((split.ratio - DEFAULT_SENDER_RATIO).abs() < f32::EPSILON);
        let DockNode::Tabs(main) = split.first.as_ref() else {
            panic!("main pane");
        };
        assert_eq!(
            main.tabs,
            vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices]
        );
        assert_eq!(main.active, 0);
        let DockNode::Tabs(sender) = split.second.as_ref() else {
            panic!("sender pane");
        };
        assert_eq!(sender.tabs, vec![PanelKind::Sender]);
        assert!(tree.active_contains(PanelKind::Terminal));
        assert!(tree.contains(PanelKind::Sender));
    }

    #[test]
    fn sender_migration_and_reinsert_follow_legacy_visibility() {
        let mut tree = three_tab_tree();
        assert!(tree.ensure_sender_panel(true, 0.6));
        let DockNode::Split(split) = &tree.root else {
            panic!("visible sender should split below legacy tree");
        };
        assert_eq!(split.axis, Axis::Vertical);
        assert!((split.ratio - 0.6).abs() < 0.001);
        assert!(!tree.ensure_sender_panel(true, 0.5));

        let mut hidden = three_tab_tree();
        assert!(hidden.ensure_sender_panel(false, 0.6));
        assert!(!hidden.ensure_sender_panel(true, 0.5));
        let DockNode::Tabs(pane) = &hidden.root else {
            panic!("hidden sender should join existing tabs");
        };
        assert_eq!(pane.active_panel(), Some(PanelKind::Terminal));
        assert!(pane.tabs.contains(&PanelKind::Sender));

        let mut tree = DockTree::default();
        assert!(tree.remove_panel(PanelKind::Sender));
        assert!(!tree.contains(PanelKind::Sender));
        assert!(matches!(tree.root, DockNode::Tabs(_)));
        assert!(tree.ensure_builtin_panel(PanelKind::Sender));
        assert!(tree.contains(PanelKind::Sender));
        assert!(matches!(tree.root, DockNode::Split(_)));
    }

    #[test]
    fn remove_panel_refuses_to_leave_layout_empty() {
        let mut tree = three_tab_tree();
        assert!(tree.remove_panel(PanelKind::Terminal));
        assert!(tree.remove_panel(PanelKind::Logs));
        assert!(!tree.remove_panel(PanelKind::Devices));
        assert!(tree.contains(PanelKind::Devices));
        assert!(tree.ensure_builtin_panel(PanelKind::Logs));
        assert!(tree.contains(PanelKind::Logs));
    }

    #[test]
    fn drag_to_center_moves_tab_between_panes() {
        let mut tree = three_tab_tree();
        let drag = TabDrag {
            pane_id: 1,
            panel: PanelKind::Logs,
        };
        assert!(tree.drop_tab(drag, 1, DropZone::Right));
        let split = match &tree.root {
            DockNode::Split(split) => split.clone(),
            other => panic!("expected split, got {other:?}"),
        };
        let panes: Vec<u64> = [&split.first, &split.second]
            .iter()
            .filter_map(|node| match node.as_ref() {
                DockNode::Tabs(pane) => Some(pane.id),
                _ => None,
            })
            .collect();
        assert_eq!(panes.len(), 2);
        assert_eq!(terminal_tab_count(&tree, 1), 2);
        let new_pane = panes.into_iter().find(|id| *id != 1).expect("new pane id");
        assert_eq!(terminal_tab_count(&tree, new_pane), 1);

        // 把日志从新窗格移回主窗格中心
        assert!(tree.drop_tab(
            TabDrag {
                pane_id: new_pane,
                panel: PanelKind::Logs
            },
            1,
            DropZone::Center
        ));
        assert_eq!(tree.find_pane(1).map(|p| p.tabs.len()), Some(3));
        assert!(
            tree.find_pane(new_pane).is_none(),
            "empty pane must collapse"
        );
        assert!(matches!(tree.root, DockNode::Tabs(_)));
    }

    #[test]
    fn edge_drop_on_same_single_tab_pane_is_noop() {
        let mut tree = three_tab_tree();
        // 主窗格有 3 个标签，拖 设备 到左侧边缘可拆出；拖唯一标签则不可。
        let drag = TabDrag {
            pane_id: 1,
            panel: PanelKind::Devices,
        };
        assert!(tree.drop_tab(drag, 1, DropZone::Left));
        let split = match &tree.root {
            DockNode::Split(split) => split.clone(),
            _ => panic!("expected split"),
        };
        assert_eq!(split.axis, Axis::Horizontal);
        let new_pane_id = match split.first.as_ref() {
            DockNode::Tabs(pane) => pane.id,
            _ => panic!("left side must be new pane"),
        };
        assert_eq!(terminal_tab_count(&tree, new_pane_id), 1);
        assert_eq!(terminal_tab_count(&tree, 1), 2);

        // 新窗格的唯一标签不能再拆自己
        let drag = TabDrag {
            pane_id: new_pane_id,
            panel: PanelKind::Devices,
        };
        assert!(!tree.drop_tab(drag, new_pane_id, DropZone::Bottom));
        assert_eq!(tree.find_pane(1).map(|p| p.tabs.len()), Some(2));
    }

    #[test]
    fn nested_splits_survive_and_serialize_roundtrip() {
        let mut tree = three_tab_tree();
        assert!(tree.drop_tab(
            TabDrag {
                pane_id: 1,
                panel: PanelKind::Devices
            },
            1,
            DropZone::Right
        ));
        let new_pane_id = match &tree.root {
            DockNode::Split(split) => match split.second.as_ref() {
                DockNode::Tabs(pane) => pane.id,
                _ => panic!("expected tabs"),
            },
            _ => panic!("expected split"),
        };
        assert!(tree.drop_tab(
            TabDrag {
                pane_id: 1,
                panel: PanelKind::Logs
            },
            new_pane_id,
            DropZone::Bottom
        ));
        let json = serde_json::to_string(&tree).expect("serialize");
        let restored: DockTree = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored.sanitized(), tree);
        // 拆分比例可调且夹紧
        let split_id = match &tree.root {
            DockNode::Split(split) => split.id,
            _ => panic!("expected root split"),
        };
        assert!(tree.set_split_ratio(split_id, 0.01));
        assert_eq!(
            tree.find_split(split_id).map(|split| split.ratio),
            Some(MIN_SPLIT_RATIO)
        );
        assert!(tree.set_split_ratio(split_id, f32::NAN));
        assert_eq!(
            tree.find_split(split_id).map(|split| split.ratio),
            Some(0.5)
        );
    }

    #[test]
    fn sanitize_deduplicates_panels_and_drops_empty_panes() {
        let bad = DockTree {
            root: DockNode::Split(SplitNode {
                id: 9,
                axis: Axis::Vertical,
                ratio: 99.0,
                first: Box::new(DockNode::Tabs(TabPane {
                    id: 1,
                    tabs: vec![PanelKind::Terminal, PanelKind::Terminal],
                    active: 5,
                })),
                second: Box::new(DockNode::Tabs(TabPane {
                    id: 2,
                    tabs: vec![PanelKind::Terminal],
                    active: 0,
                })),
            }),
            next_id: 1,
        };
        let cleaned = bad.sanitized();
        let pane = match &cleaned.root {
            DockNode::Tabs(pane) => pane,
            other => panic!("duplicate tabs should collapse to one pane, got {other:?}"),
        };
        assert_eq!(pane.tabs, vec![PanelKind::Terminal]);
        assert_eq!(pane.active, 0);
        assert!(cleaned.next_id > 1);
    }

    #[test]
    fn legacy_dock_layout_migrates_center_and_right_panes() {
        let value = serde_json::json!({
            "panels": {
                "dock": {
                    "center": { "tabs": ["terminal", "logs"], "active": "logs" },
                    "bottom_visible": false,
                    "right_visible": true,
                    "right": { "tabs": ["devices"], "active": "devices" }
                }
            }
        });
        let (tree, sender_visible, _) =
            DockTree::from_legacy_workspace(&value).expect("legacy dock should migrate");
        assert_eq!(sender_visible, Some(false));
        let DockNode::Split(split) = &tree.root else {
            panic!("expected horizontal split for visible right pane");
        };
        assert_eq!(split.axis, Axis::Horizontal);
        let DockNode::Tabs(left) = split.first.as_ref() else {
            panic!("left pane");
        };
        assert_eq!(left.tabs, vec![PanelKind::Terminal, PanelKind::Logs]);
        assert_eq!(left.active_panel(), Some(PanelKind::Logs));
        let DockNode::Tabs(right) = split.second.as_ref() else {
            panic!("right pane");
        };
        assert_eq!(right.tabs, vec![PanelKind::Devices]);
    }

    #[test]
    fn open_plugin_panel_reports_activation_change() {
        let mut tree = DockTree::default();
        assert!(tree.open_plugin_panel(7));
        assert!(tree.active_contains(PanelKind::Plugin(7)));
        assert!(!tree.open_plugin_panel(7));
        assert!(tree.activate(1, PanelKind::Terminal));
        assert!(tree.open_plugin_panel(7));
        assert!(tree.active_contains(PanelKind::Plugin(7)));
    }

    #[test]
    fn without_plugin_panels_drops_dynamic_tabs_and_keeps_builtin_selection() {
        let mut tree = DockTree::default();
        tree.open_plugin_panel(7);
        assert!(tree.active_contains(PanelKind::Plugin(7)));
        let stripped = tree.without_plugin_panels();
        assert!(!stripped.active_contains(PanelKind::Plugin(7)));
        assert!(stripped.contains(PanelKind::Terminal));
        assert!(stripped.contains(PanelKind::Sender));
        let DockNode::Split(split) = &stripped.root else {
            panic!("main and sender panes should remain split");
        };
        let DockNode::Tabs(pane) = split.first.as_ref() else {
            panic!("plugin-only pane should collapse into main");
        };
        assert_eq!(
            pane.tabs,
            vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices]
        );
    }

    #[test]
    fn reset_reopens_open_plugin_panels_in_default_layout() {
        let mut tree = DockTree::default();
        assert!(tree.open_plugin_panel(3));
        assert!(tree.open_plugin_panel(9));
        assert!(tree.drop_tab(
            TabDrag {
                pane_id: 1,
                panel: PanelKind::Devices,
            },
            1,
            DropZone::Right,
        ));
        tree.reset();
        assert!(matches!(tree.root, DockNode::Split(_)));
        let DockNode::Split(split) = &tree.root else {
            panic!("reset must restore split default layout");
        };
        let DockNode::Tabs(pane) = split.first.as_ref() else {
            panic!("main pane");
        };
        assert_eq!(
            pane.tabs,
            vec![
                PanelKind::Terminal,
                PanelKind::Logs,
                PanelKind::Devices,
                PanelKind::Plugin(3),
                PanelKind::Plugin(9),
            ]
        );
        let DockNode::Tabs(sender) = split.second.as_ref() else {
            panic!("sender pane");
        };
        assert_eq!(sender.tabs, vec![PanelKind::Sender]);
    }

    #[test]
    fn legacy_tiles_layout_migrates_tabs_sender_visibility_and_ratio() {
        let value = serde_json::json!({
            "panels": {
                "layout_version": 1,
                "tiles": {
                    "tree": {
                        "id": 99,
                        "root": 7,
                        "tiles": {
                            "next_tile_id": 8,
                            "tiles": {
                                "1": {"Pane": "terminal"},
                                "2": {"Pane": "logs"},
                                "3": {"Pane": "devices"},
                                "4": {"Pane": "sender"},
                                "5": {"Container": {"Tabs": {"children": [1, 2, 3], "active": 2}}},
                                "6": {"Container": {"Tabs": {"children": [4], "active": 4}}},
                                "7": {"Container": {"Linear": {
                                    "children": [5, 6],
                                    "dir": "Vertical",
                                    "shares": {"shares": {"5": 0.72, "6": 0.28}}
                                }}}
                            },
                            "invisible": []
                        },
                        "height": null,
                        "width": null
                    },
                    "main_tabs": 5,
                    "bottom_tabs": 6
                }
            }
        });
        let (tree, sender_visible, main_ratio) =
            DockTree::from_legacy_workspace(&value).expect("tiles layout should migrate");
        assert_eq!(sender_visible, Some(true));
        assert!((main_ratio.expect("ratio") - 0.72).abs() < 0.001);
        let DockNode::Tabs(pane) = &tree.root else {
            panic!("sender-only bottom region must collapse into the main tabs");
        };
        assert_eq!(
            pane.tabs,
            vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices]
        );
        assert_eq!(pane.active_panel(), Some(PanelKind::Logs));
    }

    #[test]
    fn legacy_tiles_hidden_bottom_hides_sender_and_preserves_split_ratio() {
        let value = serde_json::json!({
            "panels": {
                "layout_version": 1,
                "tiles": {
                    "tree": {
                        "root": 9,
                        "tiles": {
                            "tiles": {
                                "1": {"Pane": "terminal"},
                                "2": {"Pane": "logs"},
                                "3": {"Pane": "devices"},
                                "4": {"Pane": "sender"},
                                "5": {"Container": {"Tabs": {"children": [1, 2], "active": 1}}},
                                "6": {"Container": {"Tabs": {"children": [4], "active": 4}}},
                                "7": {"Container": {"Linear": {
                                    "children": [5, 6],
                                    "dir": "Vertical",
                                    "shares": {"shares": {"5": 0.6, "6": 0.4}}
                                }}},
                                "8": {"Container": {"Tabs": {"children": [3], "active": 3}}},
                                "9": {"Container": {"Linear": {
                                    "children": [7, 8],
                                    "dir": "Horizontal",
                                    "shares": {"shares": {"7": 0.4, "8": 0.6}}
                                }}}
                            },
                            "invisible": [6]
                        }
                    }
                }
            }
        });
        let (tree, sender_visible, main_ratio) =
            DockTree::from_legacy_workspace(&value).expect("tiles layout should migrate");
        assert_eq!(sender_visible, Some(false));
        assert!((main_ratio.expect("ratio") - 0.6).abs() < 0.001);
        let DockNode::Split(split) = &tree.root else {
            panic!("root horizontal split should remain");
        };
        assert_eq!(split.axis, Axis::Horizontal);
        assert!((split.ratio - 0.4).abs() < 0.001);
    }

    #[test]
    fn legacy_layout_with_hidden_right_still_exposes_devices_tab() {
        let value = serde_json::json!({
            "panels": {
                "dock": {
                    "center": { "tabs": ["terminal", "logs"], "active": "logs" },
                    "bottom_visible": true,
                    "right_visible": false,
                    "right": { "tabs": ["devices"], "active": "devices" }
                }
            }
        });
        let (tree, sender_visible, _) = DockTree::from_legacy_workspace(&value).unwrap();
        assert_eq!(sender_visible, Some(true));
        let DockNode::Tabs(pane) = &tree.root else {
            panic!("expected one pane");
        };
        assert_eq!(
            pane.tabs,
            vec![PanelKind::Terminal, PanelKind::Logs, PanelKind::Devices]
        );
        assert_eq!(pane.active_panel(), Some(PanelKind::Logs));
    }

    #[test]
    fn tab_reorder_within_pane_updates_order_and_active_tab() {
        let mut tree = three_tab_tree();
        let terminal = TabDrag {
            pane_id: 1,
            panel: PanelKind::Terminal,
        };
        assert!(tree.move_tab_to_index(terminal, 1, 2));
        assert_eq!(
            tree.find_pane(1).unwrap().tabs,
            vec![PanelKind::Logs, PanelKind::Terminal, PanelKind::Devices]
        );
        assert_eq!(tree.find_pane(1).unwrap().active, 1);
        assert!(!tree.move_tab_to_index(terminal, 1, 2));
        assert!(tree.move_tab_to_index(
            TabDrag {
                pane_id: 1,
                panel: PanelKind::Devices,
            },
            1,
            0,
        ));
        assert_eq!(
            tree.find_pane(1).unwrap().tabs,
            vec![PanelKind::Devices, PanelKind::Logs, PanelKind::Terminal]
        );
        assert_eq!(tree.find_pane(1).unwrap().active, 0);
    }

    #[test]
    fn tab_reorder_to_end_and_across_panes_inserts_at_index() {
        let mut tree = three_tab_tree();
        assert!(tree.move_tab_to_end(TabDrag {
            pane_id: 1,
            panel: PanelKind::Terminal,
        }));
        assert_eq!(
            tree.find_pane(1).unwrap().tabs,
            vec![PanelKind::Logs, PanelKind::Devices, PanelKind::Terminal]
        );
        assert!(!tree.move_tab_to_end(TabDrag {
            pane_id: 1,
            panel: PanelKind::Terminal,
        }));
        assert!(tree.drop_tab(
            TabDrag {
                pane_id: 1,
                panel: PanelKind::Logs,
            },
            1,
            DropZone::Right,
        ));
        let other = tree
            .root
            .panes()
            .iter()
            .find(|pane| pane.id != 1)
            .map(|pane| pane.id)
            .expect("new pane");
        assert!(tree.move_tab_to_index(
            TabDrag {
                pane_id: 1,
                panel: PanelKind::Terminal,
            },
            other,
            0,
        ));
        assert_eq!(
            tree.find_pane(other).unwrap().tabs,
            vec![PanelKind::Terminal, PanelKind::Logs]
        );
        assert_eq!(tree.find_pane(other).unwrap().active, 0);
        assert_eq!(tree.find_pane(1).unwrap().tabs, vec![PanelKind::Devices]);
    }
}
