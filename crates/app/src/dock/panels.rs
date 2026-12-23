//! Built-in dock panel visibility, removal, and legacy sender injection.

use crate::dock::{
    Axis, DEFAULT_SENDER_RATIO, DockNode, DockNodePanes, DockTree, PanelKind, SplitNode, TabDrag,
    TabPane,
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

    /// 将标签移动到目标窗格指定插入位置；同窗格内即重排顺序。
    pub fn move_tab_to_index(
        &mut self,
        drag: TabDrag,
        target_pane: u64,
        insert_index: usize,
    ) -> bool {
        if drag.pane_id == target_pane {
            let Some(pane) = self
                .root
                .panes_mut()
                .into_iter()
                .find(|pane| pane.id == target_pane)
            else {
                return false;
            };
            let Some(old_index) = pane.tabs.iter().position(|tab| *tab == drag.panel) else {
                return false;
            };
            let len = pane.tabs.len();
            let mut dest = insert_index.min(len);
            if old_index < dest {
                dest -= 1;
            }
            if dest == old_index {
                return false;
            }
            pane.tabs.remove(old_index);
            pane.tabs.insert(dest, drag.panel);
            pane.active = dest;
            return true;
        }
        if self.find_pane(target_pane).is_none() || self.find_pane(drag.pane_id).is_none() {
            return false;
        }
        let source_emptied = {
            let Some(source) = self
                .root
                .panes_mut()
                .into_iter()
                .find(|pane| pane.id == drag.pane_id)
            else {
                return false;
            };
            let Some(old_index) = source.tabs.iter().position(|tab| *tab == drag.panel) else {
                return false;
            };
            source.tabs.remove(old_index);
            if source.tabs.is_empty() {
                source.active = 0;
            } else if old_index < source.active {
                source.active -= 1;
            } else if source.active >= source.tabs.len() {
                source.active = source.tabs.len() - 1;
            }
            source.tabs.is_empty()
        };
        if source_emptied {
            self.collapse();
        }
        let Some(target) = self
            .root
            .panes_mut()
            .into_iter()
            .find(|pane| pane.id == target_pane)
        else {
            return false;
        };
        if target.tabs.contains(&drag.panel) {
            return false;
        }
        let index = insert_index.min(target.tabs.len());
        target.tabs.insert(index, drag.panel);
        target.active = index;
        true
    }

    /// 将标签移动到所在窗格末尾。
    pub fn move_tab_to_end(&mut self, drag: TabDrag) -> bool {
        let Some(len) = self
            .root
            .panes()
            .into_iter()
            .find(|pane| pane.id == drag.pane_id)
            .map(|pane| pane.tabs.len())
        else {
            return false;
        };
        self.move_tab_to_index(drag, drag.pane_id, len)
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
