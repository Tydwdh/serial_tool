//! 从旧 eframe 3.0 的 `panels.tiles`（egui_tiles）迁移到 GPUI Dock 树。
//!
//! 旧布局把 sender 也放在 tiles 里，而 GPUI 的 sender 是独立底部区域：
//! 迁移时跳过 sender 面板、还原底部可见性，并由 sender 所在拆分推导 `main_ratio`。

use crate::dock::{
    Axis, DockNode, DockTree, MAX_SPLIT_RATIO, MIN_SPLIT_RATIO, PanelKind, SplitNode, TabPane,
};
use serde_json::Value;
use std::collections::HashSet;

struct TilesDocument<'a> {
    tiles: &'a serde_json::Map<String, Value>,
    invisible: HashSet<u64>,
    next_synthetic: u64,
    sender_visible: Option<bool>,
    main_ratio: Option<f32>,
}

struct Converted {
    node: Option<DockNode>,
    contains_sender: bool,
}

struct WeightedNode {
    node: DockNode,
    share: f32,
}

pub(crate) fn migrate_tiles(panels: &Value) -> Option<(DockTree, Option<bool>, Option<f32>)> {
    let layout_version = panels
        .get("layout_version")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if layout_version == 0 {
        return None;
    }
    let layout = panels.get("tiles")?;
    let tree = layout.get("tree")?;
    let root_id = parse_tile_id(tree.get("root")?)?;
    let tile_store = tree.get("tiles")?;
    let tiles = tile_store.get("tiles")?.as_object()?;
    let invisible: HashSet<u64> = tile_store
        .get("invisible")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_tile_id).collect())
        .unwrap_or_default();
    let max_id = tiles
        .keys()
        .filter_map(|key| key.parse::<u64>().ok())
        .max()
        .unwrap_or(root_id);
    let mut document = TilesDocument {
        tiles,
        invisible,
        next_synthetic: max_id.saturating_add(1),
        sender_visible: None,
        main_ratio: None,
    };
    let converted = document.convert(root_id, true)?;
    let node = converted.node?;
    let dock = DockTree {
        root: node,
        next_id: 1,
    }
    .sanitized();
    Some((dock, document.sender_visible, document.main_ratio))
}

fn parse_tile_id(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
}

fn panel_name(value: &Value) -> Option<&str> {
    value.as_str()
}

fn builtin_panel(name: &str) -> Option<PanelKind> {
    match name {
        "terminal" => Some(PanelKind::Terminal),
        "logs" => Some(PanelKind::Logs),
        "devices" => Some(PanelKind::Devices),
        "ssh" => Some(PanelKind::Ssh),
        _ => None,
    }
}

impl TilesDocument<'_> {
    fn tile(&self, id: u64) -> Option<&Value> {
        let key = id.to_string();
        self.tiles.get(&key).or_else(|| {
            self.tiles
                .iter()
                .find(|(candidate, _)| candidate.parse::<u64>().ok() == Some(id))
                .map(|(_, value)| value)
        })
    }

    fn allocate_split_id(&mut self) -> u64 {
        let id = self.next_synthetic.max(1);
        self.next_synthetic = id.saturating_add(1);
        id
    }

    fn convert(&mut self, id: u64, parent_visible: bool) -> Option<Converted> {
        let tile = self.tile(id)?.clone();
        let visible = parent_visible && !self.invisible.contains(&id);
        if let Some(panel) = tile.get("Pane") {
            let name = panel_name(panel)?;
            let contains_sender = name == "sender";
            if contains_sender {
                if visible {
                    self.sender_visible = Some(true);
                } else if self.sender_visible.is_none() {
                    self.sender_visible = Some(false);
                }
                return Some(Converted {
                    node: None,
                    contains_sender: true,
                });
            }
            let node = builtin_panel(name).map(|kind| {
                DockNode::Tabs(TabPane {
                    id,
                    tabs: vec![kind],
                    active: 0,
                })
            });
            return Some(Converted {
                node,
                contains_sender: false,
            });
        }
        let container = tile.get("Container")?;
        if let Some(tabs) = container.get("Tabs") {
            return Some(self.convert_tabs(id, tabs, visible));
        }
        if let Some(linear) = container.get("Linear") {
            return Some(self.convert_linear(id, linear, visible));
        }
        if let Some(grid) = container.get("Grid") {
            return Some(self.convert_grid(id, grid, visible));
        }
        None
    }

    fn convert_tabs(&mut self, id: u64, tabs: &Value, visible: bool) -> Converted {
        let children = child_ids(tabs.get("children"));
        let active_id = tabs.get("active").and_then(parse_tile_id);
        let mut mapped = Vec::new();
        let mut active_kind = None;
        let mut contains_sender = false;
        for (index, child) in children.iter().copied().enumerate() {
            let selected = active_id.map_or(index == 0, |active| active == child);
            let converted = self
                .convert(child, visible && selected)
                .unwrap_or(Converted {
                    node: None,
                    contains_sender: false,
                });
            contains_sender |= converted.contains_sender;
            if let Some(DockNode::Tabs(pane)) = converted.node {
                if selected {
                    active_kind = pane.active_panel();
                }
                mapped.extend(pane.tabs);
            }
        }
        let node = (!mapped.is_empty()).then(|| {
            let active = active_kind
                .and_then(|kind| mapped.iter().position(|tab| *tab == kind))
                .unwrap_or(0);
            DockNode::Tabs(TabPane {
                id,
                tabs: mapped,
                active,
            })
        });
        Converted {
            node,
            contains_sender,
        }
    }

    fn convert_linear(&mut self, id: u64, linear: &Value, visible: bool) -> Converted {
        let axis = match linear.get("dir").and_then(Value::as_str) {
            Some("Vertical") => Axis::Vertical,
            _ => Axis::Horizontal,
        };
        let shares = linear
            .get("shares")
            .and_then(|shares| shares.get("shares"))
            .and_then(Value::as_object);
        let children = child_ids(linear.get("children"));
        let mut nodes = Vec::new();
        let mut skipped_sender_share = 0.0_f32;
        let mut non_sender_share = 0.0_f32;
        let mut contains_sender = false;
        for child in children {
            let share = shares
                .and_then(|map| map.get(&child.to_string()))
                .and_then(Value::as_f64)
                .map(|value| value as f32)
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(1.0);
            let converted = self.convert(child, visible).unwrap_or(Converted {
                node: None,
                contains_sender: false,
            });
            contains_sender |= converted.contains_sender;
            match converted.node {
                Some(node) => {
                    non_sender_share += share;
                    nodes.push(WeightedNode { node, share });
                }
                None if converted.contains_sender => skipped_sender_share += share,
                None => {}
            }
        }
        if nodes.len() == 1 && skipped_sender_share > 0.0 && non_sender_share > 0.0 {
            if axis == Axis::Vertical {
                let ratio = non_sender_share / (non_sender_share + skipped_sender_share);
                if ratio.is_finite() {
                    self.main_ratio = Some(ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO));
                }
            }
            return Converted {
                node: nodes.into_iter().next().map(|weighted| weighted.node),
                contains_sender,
            };
        }
        let node = self.combine_linear(axis, nodes, Some(id));
        Converted {
            node,
            contains_sender,
        }
    }

    fn combine_linear(
        &mut self,
        axis: Axis,
        mut nodes: Vec<WeightedNode>,
        container_id: Option<u64>,
    ) -> Option<DockNode> {
        if nodes.len() == 1 {
            return nodes.pop().map(|weighted| weighted.node);
        }
        if nodes.len() < 2 {
            return None;
        }
        let first = nodes.remove(0);
        let rest_share: f32 = nodes.iter().map(|item| item.share).sum();
        let second = if nodes.len() == 1 {
            nodes.pop().map(|weighted| weighted.node)?
        } else {
            self.combine_linear(axis, nodes, None)?
        };
        let ratio = if first.share + rest_share > 0.0 {
            (first.share / (first.share + rest_share)).clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
        } else {
            0.5
        };
        let id = container_id.unwrap_or_else(|| self.allocate_split_id());
        Some(DockNode::Split(SplitNode {
            id,
            axis,
            ratio,
            first: Box::new(first.node),
            second: Box::new(second),
        }))
    }

    fn convert_grid(&mut self, id: u64, grid: &Value, visible: bool) -> Converted {
        let mut mapped = Vec::new();
        let mut contains_sender = false;
        for child in child_ids_optional(grid.get("children")) {
            let converted = self.convert(child, visible).unwrap_or(Converted {
                node: None,
                contains_sender: false,
            });
            contains_sender |= converted.contains_sender;
            if let Some(DockNode::Tabs(pane)) = converted.node {
                mapped.extend(pane.tabs);
            }
        }
        let node = (!mapped.is_empty()).then_some(DockNode::Tabs(TabPane {
            id,
            tabs: mapped,
            active: 0,
        }));
        Converted {
            node,
            contains_sender,
        }
    }
}

fn child_ids(value: Option<&Value>) -> Vec<u64> {
    child_ids_optional(value)
}

fn child_ids_optional(value: Option<&Value>) -> Vec<u64> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_tile_id).collect())
        .unwrap_or_default()
}
