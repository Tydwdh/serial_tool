//! Built-in dock panel visibility, removal, and legacy sender injection.

use crate::dock::{
    Axis, DEFAULT_SENDER_RATIO, DockNode, DockNodePanes, DockTree, PanelKind, SplitNode, TabPane,
};

fn alloc_id(tree: &mut DockTree) -> u64 {
    let id = tree.next_id.max(1);
    tree.next_id = id + 1;
    id
}

impl DockTree {
    pub fn panel_count(&self) -> usize {
        self.root.panes().iter().map(|pane| pane.tabs.len()).sum()
    }

    /// 从布局中移除一个面板；最后一个面板不允许移除。
    pub fn remove_panel(&mut self, panel: PanelKind) -> bool {
        if !self.contains(panel) || self.panel_count() <= 1 {
            return false;
        }
        let mut removed = false;
        for pane in self.root.panes_mut() {
            if let Some(index) = pane.tabs.iter().position(|tab| *tab == panel) {
                pane.tabs.remove(index);
                if pane.tabs.is_empty() {
                    pane.active = 0;
                } else if index < pane.active {
                    pane.active -= 1;
                } else if pane.active >= pane.tabs.len() {
                    pane.active = pane.tabs.len() - 1;
                }
                removed = true;
                break;
            }
        }
        if removed {
            self.collapse();
        }
        removed
    }

    /// 把被隐藏的内置面板重新加入布局并激活。
    pub fn ensure_builtin_panel(&mut self, panel: PanelKind) -> bool {
        if !PanelKind::builtin_panels().contains(&panel) {
            return false;
        }
        if self.contains(panel) {
            self.focus_panel_any(panel);
            return true;
        }
        if panel == PanelKind::Sender {
            let old_root = std::mem::replace(
                &mut self.root,
                DockNode::Tabs(TabPane {
                    id: 0,
                    tabs: Vec::new(),
                    active: 0,
                }),
            );
            let pane_id = alloc_id(self);
            let split_id = alloc_id(self);
            let sender = DockNode::Tabs(TabPane {
                id: pane_id,
                tabs: vec![panel],
                active: 0,
            });
            self.root = DockNode::Split(SplitNode {
                id: split_id,
                axis: Axis::Vertical,
                ratio: DEFAULT_SENDER_RATIO,
                first: Box::new(old_root),
                second: Box::new(sender),
            });
            return true;
        }
        let Some(pane) = self.root.panes_mut().into_iter().next() else {
            self.reset();
            return self.contains(panel);
        };
        pane.tabs.push(panel);
        pane.active = pane.tabs.len() - 1;
        true
    }

    /// 迁移旧版独立发送器状态：当前布局没有发送面板时，按旧可见性与比例注入。
    pub fn ensure_sender_panel(&mut self, visible: bool, main_ratio: f32) -> bool {
        if self.contains(PanelKind::Sender) {
            return false;
        }
        if !visible {
            let Some(pane) = self.root.panes_mut().into_iter().next() else {
                return false;
            };
            pane.tabs.push(PanelKind::Sender);
            if pane.tabs.len() == 1 {
                pane.active = 0;
            }
            return true;
        }
        let ratio = if main_ratio.is_finite() {
            main_ratio.clamp(crate::dock::MIN_SPLIT_RATIO, crate::dock::MAX_SPLIT_RATIO)
        } else {
            DEFAULT_SENDER_RATIO
        };
        let old_root = std::mem::replace(
            &mut self.root,
            DockNode::Tabs(TabPane {
                id: 0,
                tabs: Vec::new(),
                active: 0,
            }),
        );
        let pane_id = alloc_id(self);
        let split_id = alloc_id(self);
        let sender = DockNode::Tabs(TabPane {
            id: pane_id,
            tabs: vec![PanelKind::Sender],
            active: 0,
        });
        self.root = DockNode::Split(SplitNode {
            id: split_id,
            axis: Axis::Vertical,
            ratio,
            first: Box::new(old_root),
            second: Box::new(sender),
        });
        true
    }
}
