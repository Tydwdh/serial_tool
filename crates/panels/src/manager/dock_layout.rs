//! 旧版三栏 Dock 模型：`DockArea` / `DockStack` / `DockLayout`。
//!
//! 输入是工作区 JSON 里 v0.7.3 时代的 `dock` 字段；输出是 `TilesLayout::from_legacy`
//! 消费的只读停靠区结构。不变量：同一个面板可同时出现在多个 stack 的配置里，
//! 由 [`DockLayout::normalize_tool_layout`] 收敛，渲染侧只读。

use serde::{Deserialize, Serialize};

use super::{PANEL_DEVICES, PANEL_LOGS, PANEL_SENDER, PANEL_TERMINAL, PanelId};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DockArea {
    Center,
    Bottom,
    Right,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct DockStack {
    pub tabs: Vec<PanelId>,
    pub active: Option<PanelId>,
}

impl DockStack {
    /// 打开面板并把它设为激活标签。
    pub fn open(&mut self, kind: PanelId) {
        if !self.tabs.contains(&kind) {
            self.tabs.push(kind.clone());
        }
        self.active = Some(kind);
    }

    /// 关闭标签，并在它正是激活标签时把焦点交给相邻标签。
    pub fn close(&mut self, kind: &PanelId) {
        // 找到关闭位置，优先选择相邻的 tab 而非最后一个
        let closed_pos = self.tabs.iter().position(|tab| tab == kind);
        self.tabs.retain(|tab| tab != kind);
        if self.active.as_ref() == Some(kind) {
            // 选择紧邻的右侧tab，如果不存在则选择左侧
            let pos = closed_pos.unwrap_or(0);
            self.active = self
                .tabs
                .get(pos)
                .or_else(|| self.tabs.get(pos.saturating_sub(1)))
                .cloned();
        }
    }

    /// 关闭标签并返回它原本是否存在于该 stack。
    pub fn remove(&mut self, kind: &PanelId) -> bool {
        let existed = self.contains(kind);
        self.close(kind);
        existed
    }

    /// 标签是否已在该 stack 中。
    pub fn contains(&self, kind: &PanelId) -> bool {
        self.tabs.contains(kind)
    }

    pub fn active_or_first(&self) -> Option<PanelId> {
        self.active
            .clone()
            .filter(|kind| self.tabs.contains(kind))
            .or_else(|| self.tabs.first().cloned())
    }

    pub(crate) fn discard_dynamic_tabs(&mut self) {
        self.tabs.retain(|kind| !kind.is_dynamic());
        if self.active.as_ref().is_some_and(PanelId::is_dynamic) {
            self.active = self.tabs.last().cloned();
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_bottom_size() -> f32 {
    420.0
}

fn default_right_size() -> f32 {
    320.0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DockLayout {
    #[serde(default = "default_true")]
    pub bottom_visible: bool,
    #[serde(default)]
    pub right_visible: bool,
    #[serde(default = "default_bottom_size")]
    pub bottom_size: f32,
    #[serde(default = "default_right_size")]
    pub right_size: f32,
    #[serde(default)]
    pub center: DockStack,
    #[serde(default)]
    pub bottom: DockStack,
    #[serde(default)]
    pub right: DockStack,
}

impl Default for DockLayout {
    fn default() -> Self {
        let mut center = DockStack::default();
        center.open(PanelId::builtin(PANEL_TERMINAL));
        center.open(PanelId::builtin(PANEL_LOGS));

        let mut bottom = DockStack::default();
        bottom.open(PanelId::builtin(PANEL_SENDER));

        let mut right = DockStack::default();
        right.open(PanelId::builtin(PANEL_DEVICES));

        Self {
            bottom_visible: true,
            right_visible: false,
            bottom_size: default_bottom_size(),
            right_size: default_right_size(),
            center,
            bottom,
            right,
        }
    }
}

impl DockLayout {
    pub fn stack(&self, area: DockArea) -> &DockStack {
        match area {
            DockArea::Center => &self.center,
            DockArea::Bottom => &self.bottom,
            DockArea::Right => &self.right,
        }
    }

    /// 关闭面板时要从三个停靠区同时摘掉它，否则同一个面板可能在两个 stack
    /// 里同时出现。
    pub(super) fn remove_from_all_areas(&mut self, kind: &PanelId) {
        self.center.remove(kind);
        self.bottom.remove(kind);
        self.right.remove(kind);
    }

    pub fn all_tabs(&self) -> Vec<PanelId> {
        self.center
            .tabs
            .iter()
            .chain(self.bottom.tabs.iter())
            .chain(self.right.tabs.iter())
            .cloned()
            .collect()
    }

    pub(super) fn discard_dynamic_tabs(&mut self) {
        self.center.discard_dynamic_tabs();
        self.bottom.discard_dynamic_tabs();
        self.right.discard_dynamic_tabs();
    }

    pub fn normalize_tool_layout(&mut self) {
        // Sender 不允许在 Center stack 中存在；
        // 如果没有在任何区域，默认放到底部。
        let sender = PanelId::builtin(PANEL_SENDER);
        self.center.remove(&sender);
        if !self.bottom.contains(&sender) && !self.right.contains(&sender) {
            self.bottom.open(sender);
        }

        // 激活标签必须真实存在于该 stack 中，否则回落到第一个标签；
        // 旧配置里的 active 可能指向已经被移除的面板。
        for stack in [&mut self.bottom, &mut self.right] {
            let active_is_open = stack
                .active
                .as_ref()
                .is_some_and(|kind| stack.tabs.contains(kind));
            if !active_is_open {
                stack.active = stack.tabs.first().cloned();
            }
        }
    }
}
