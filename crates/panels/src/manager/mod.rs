//! Panel identity and the [`PanelManager`] facade.
//!
//! 输入：工作区 JSON 中的 `panels` 字段与运行时面板操作；输出：tiles/dock 布局。
//! 不变量：`PanelId` 的字符串格式与旧版 `PanelKind` 序列化兼容；布局的默认值
//! 只来自 [`TilesLayout::current_default`]，dock 持久化只来自 `tiles_layout`。

mod dock_layout;
mod region;
mod tiles_layout;

use egui_tiles::{Tile, TileId};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use self::dock_layout::{DockArea, DockLayout, DockStack};
pub use self::tiles_layout::{MIN_PANE_SIZE, TilesLayout};

/// 面板标识（布局树中的 pane 类型）。
///
/// 所有面板——内置与插件动态面板——统一为字符串 ID：
///
/// - 内置面板：`"devices"`、`"terminal"` 等（见 `PANEL_*` 常量）；
/// - 插件动态面板：`"dynamic:<id>"` 前缀，与内置 id 空间隔离。
///
/// # 配置兼容
///
/// 旧版 `PanelKind` 枚举序列化为 `"devices"` 或 `{"dynamic": "abc"}`，
/// 本类型反序列化时同时接受这两种旧格式，`workspace.json` 无需迁移。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PanelId(String);

/// 内置面板 ID。与旧版 `PanelKind` 的 snake_case 序列化格式完全一致，
/// 保证旧配置可直接加载。
pub const PANEL_DEVICES: &str = "devices";
pub const PANEL_PLUGINS: &str = "plugins";
pub const PANEL_SETTINGS: &str = "settings";
pub const PANEL_TERMINAL: &str = "terminal";
pub const PANEL_SENDER: &str = "sender";
pub const PANEL_LOGS: &str = "logs";

/// 内置面板 ID 全集（顺序即默认布局顺序）。
pub const PANEL_BUILTIN: [&str; 6] = [
    PANEL_DEVICES,
    PANEL_PLUGINS,
    PANEL_SETTINGS,
    PANEL_TERMINAL,
    PANEL_SENDER,
    PANEL_LOGS,
];

/// 动态面板 ID 前缀，与内置面板 id 空间隔离。
const DYNAMIC_PREFIX: &str = "dynamic:";

impl PanelId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// 内置面板 ID（校验通过内置白名单）。
    pub fn builtin(id: &str) -> Self {
        debug_assert!(
            PANEL_BUILTIN.contains(&id),
            "unknown builtin panel id: {id}"
        );
        Self(id.to_owned())
    }

    /// 插件动态面板 ID：加 `dynamic:` 前缀与内置面板隔离。
    pub fn dynamic(id: &str) -> Self {
        Self(format!("{DYNAMIC_PREFIX}{id}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_dynamic(&self) -> bool {
        self.0.starts_with(DYNAMIC_PREFIX)
    }

    /// 动态面板的裸 id（去掉 `dynamic:` 前缀），供 DynamicPanels 查询。
    pub fn dynamic_suffix(&self) -> Option<&str> {
        self.0.strip_prefix(DYNAMIC_PREFIX)
    }

    /// 是否为内置面板。
    pub fn is_builtin(&self) -> bool {
        PANEL_BUILTIN.contains(&self.0.as_str())
    }
}

impl std::fmt::Display for PanelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for PanelId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PanelId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PanelIdVisitor;

        impl<'de> serde::de::Visitor<'de> for PanelIdVisitor {
            type Value = PanelId;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a panel id string or legacy {\"dynamic\": ...} object")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(PanelId(value.to_owned()))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                // 旧版 PanelKind::Dynamic(String) 序列化为 {"dynamic": "abc"}。
                // 迁移为 "dynamic:abc"，与运行时新生成格式一致。
                while let Some(key) = map.next_key::<String>()? {
                    if key == "dynamic" {
                        let id: String = map.next_value()?;
                        return Ok(PanelId::dynamic(&id));
                    }
                    let _: serde::de::IgnoredAny = map.next_value()?;
                }
                Err(serde::de::Error::custom(
                    "panel id object must have a \"dynamic\" key",
                ))
            }
        }

        deserializer.deserialize_any(PanelIdVisitor)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PanelManager {
    pub active_tab: PanelId,
    /// 布局代际：旧版本的工作区在首次加载时重置为单端口监视布局。
    #[serde(default)]
    pub layout_version: u32,
    #[serde(default)]
    pub dock: DockLayout,
    /// 新版工作区布局。None 表示从旧版 `dock` 字段自动迁移。
    #[serde(default)]
    pub tiles: Option<TilesLayout>,
}

const CURRENT_LAYOUT_VERSION: u32 = 1;

impl Default for PanelManager {
    fn default() -> Self {
        Self {
            active_tab: PanelId::builtin(PANEL_TERMINAL),
            layout_version: CURRENT_LAYOUT_VERSION,
            dock: DockLayout::default(),
            tiles: None,
        }
    }
}

impl PanelManager {
    /// 确保当前管理器拥有 tiles 布局；旧版配置会在首次转换，损坏的布局回退到默认。
    pub fn ensure_tiles_layout(&mut self) -> &mut TilesLayout {
        if self.layout_version < CURRENT_LAYOUT_VERSION {
            self.layout_version = CURRENT_LAYOUT_VERSION;
            self.active_tab = PanelId::builtin(PANEL_TERMINAL);
            self.tiles = None;
            self.dock = DockLayout::default();
        }
        if self
            .tiles
            .as_ref()
            .is_some_and(|layout| !layout.is_usable())
        {
            // 根 tile 已经不在了（配置被写坏，或插件把面板全删光导致容器被剪掉）。
            // 继续用下去只会渲染出一个空白 Dock，这里直接回退到默认布局。
            log::warn!("tiles 布局的根容器已不存在，改用默认布局");
            self.tiles = Some(TilesLayout::current_default());
        }
        if self.tiles.is_none() {
            self.tiles = Some(TilesLayout::current_default());
        }
        self.tiles.get_or_insert_with(TilesLayout::current_default)
    }

    pub fn reset_tiles_layout(&mut self) {
        // 布局重置不等于关闭插件：保留当前运行期动态面板及其插件归属，
        // 在默认布局中重新建立它们，避免用户恢复布局后找不到插件窗口。
        let dynamic_panels: Vec<(PanelId, Option<String>)> = self
            .tiles
            .as_ref()
            .map(|layout| {
                layout
                    .tree
                    .tiles
                    .iter()
                    .filter_map(|(_, tile)| match tile {
                        Tile::Pane(kind) if kind.is_dynamic() => Some((
                            kind.clone(),
                            layout
                                .plugin_panel_owners
                                .get(kind.dynamic_suffix().unwrap_or(""))
                                .cloned(),
                        )),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();

        self.dock = DockLayout::default();
        self.tiles = Some(TilesLayout::current_default());
        if let Some(layout) = self.tiles.as_mut() {
            for (kind, plugin_id) in dynamic_panels {
                if let Some(plugin_id) = plugin_id {
                    layout.add_to_plugin_tabs(kind, &plugin_id);
                } else {
                    layout.add_to_main_tabs(kind, false);
                }
            }
            layout.select_pane(&PanelId::builtin(PANEL_DEVICES));
        }
        self.active_tab = PanelId::builtin(PANEL_TERMINAL);
    }

    /// 创建没有用户配置文件时使用的工作区默认值。
    pub fn default_workspace() -> Self {
        Self {
            active_tab: PanelId::builtin(PANEL_TERMINAL),
            tiles: Some(TilesLayout::current_default()),
            ..Self::default()
        }
    }

    pub fn bottom_visible(&mut self) -> bool {
        self.ensure_tiles_layout().bottom_visible()
    }

    pub fn set_bottom_visible(&mut self, visible: bool) {
        self.ensure_tiles_layout().set_bottom_visible(visible);
    }

    pub fn right_visible(&mut self) -> bool {
        self.ensure_tiles_layout().right_visible()
    }

    pub fn set_right_visible(&mut self, visible: bool) {
        self.ensure_tiles_layout().set_right_visible(visible);
    }

    pub fn plugin_group_id(&self, tile_id: TileId) -> Option<&str> {
        self.tiles.as_ref()?.plugin_group_id(tile_id)
    }

    /// 当前布局中的全部面板：优先取 tiles 树的窗格，尚未迁移时回落到 dock 的三个 stack。
    pub fn tabs(&self) -> Vec<PanelId> {
        if let Some(tiles) = self.tiles.as_ref() {
            return tiles
                .tree
                .tiles
                .iter()
                .filter_map(|(_, tile)| match tile {
                    Tile::Pane(kind) => Some(kind.clone()),
                    Tile::Container(_) => None,
                })
                .collect();
        }
        self.dock.all_tabs()
    }

    pub fn open_tab(&mut self, kind: PanelId) {
        self.active_tab = kind.clone();
        self.ensure_tiles_layout().add_to_main_tabs(kind, true);
    }

    pub fn open_plugin_tab(&mut self, kind: PanelId, plugin_id: &str) {
        self.active_tab = kind.clone();
        self.ensure_tiles_layout()
            .add_to_plugin_tabs(kind, plugin_id);
    }

    pub fn is_panel_visible(&self, kind: &PanelId) -> bool {
        if let Some(tiles) = self.tiles.as_ref() {
            return tiles.is_pane_visible(kind);
        }
        self.dock.center.active_or_first().as_ref() == Some(kind)
            || (self.dock.bottom_visible
                && self.dock.bottom.active_or_first().as_ref() == Some(kind))
            || (self.dock.right_visible && self.dock.right.active_or_first().as_ref() == Some(kind))
    }

    pub fn close_tab(&mut self, kind: PanelId) {
        if self.tiles.is_some() {
            let fallback = self
                .tiles
                .as_ref()
                .and_then(|layout| {
                    layout.tree.tiles.iter().find_map(|(_, tile)| match tile {
                        Tile::Pane(candidate) if candidate != &kind && candidate.is_dynamic() => {
                            Some(candidate.clone())
                        }
                        _ => None,
                    })
                })
                .unwrap_or_else(|| PanelId::builtin(PANEL_DEVICES));
            self.ensure_tiles_layout().remove_pane(&kind);
            if self.active_tab == kind {
                self.active_tab = fallback;
            }
            return;
        }
        // 确定关闭的 tab 在哪个 dock area，在该 stack 中查找回退
        let area = if self.dock.center.contains(&kind) {
            DockArea::Center
        } else if self.dock.bottom.contains(&kind) {
            DockArea::Bottom
        } else if self.dock.right.contains(&kind) {
            DockArea::Right
        } else {
            return; // tab 不在任何 dock 中
        };

        if self.active_tab == kind {
            // 在同一 dock stack 中查找最近的非关闭 tab
            let stack_tabs = &self.dock.stack(area).tabs;
            self.active_tab = stack_tabs
                .iter()
                .rev()
                .find(|candidate| *candidate != &kind)
                .cloned()
                .or_else(|| self.dock.all_tabs().first().cloned())
                .unwrap_or_else(|| PanelId::builtin(PANEL_DEVICES));
        }
        self.dock.remove_from_all_areas(&kind);
    }

    pub fn active_dynamic_id(&self) -> Option<&str> {
        self.active_tab.dynamic_suffix()
    }

    /// 丢弃插件动态面板：它们只在插件运行期间存在，因此既不写入工作区配置，
    /// 也不从配置恢复（关闭插件本身由运行时另行负责）。
    pub fn discard_dynamic_tabs(&mut self) {
        if let Some(tiles) = self.tiles.as_mut() {
            tiles.discard_dynamic_panes();
        }
        if self.active_tab.is_dynamic() {
            self.active_tab = self
                .dock
                .center
                .tabs
                .iter()
                .find(|k| !k.is_dynamic())
                .cloned()
                .unwrap_or_else(|| PanelId::builtin(PANEL_DEVICES));
        }
        self.dock.discard_dynamic_tabs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn corrupt_layout_falls_back_to_the_default() {
        let mut layout = TilesLayout::current_default();
        // 根容器被删掉（配置被写坏）：继续用会渲染成空白 Dock。
        assert!(layout.tree.root.is_some(), "默认布局本应有根容器");
        layout.tree.root = Some(TileId::from_u64(9_999));
        assert!(!layout.is_usable());

        let mut manager = PanelManager {
            tiles: Some(layout),
            ..PanelManager::default()
        };
        let repaired = manager.ensure_tiles_layout();
        assert!(repaired.is_usable(), "损坏的布局应当回退到可用的默认布局");
        assert_no_dangling_children(repaired);
        assert!(
            repaired
                .tree
                .tiles
                .find_pane(&PanelId::builtin(PANEL_TERMINAL))
                .is_some(),
            "默认布局应当包含接收面板"
        );
    }

    #[test]
    fn closing_active_dynamic_falls_back_to_previous_dynamic() {
        let mut manager = PanelManager::default();
        let first = PanelId::dynamic("a");
        let second = PanelId::dynamic("b");
        manager.open_tab(first.clone());
        manager.open_tab(second.clone());

        manager.close_tab(second);

        assert_eq!(manager.active_tab, first);
    }

    #[test]
    fn discard_dynamic_tabs_removes_transient_state() {
        let mut manager = PanelManager::default();
        manager.open_tab(PanelId::dynamic("runtime"));

        manager.discard_dynamic_tabs();

        assert!(!manager.tabs().iter().any(|k| k.is_dynamic()));
        assert!(manager.active_dynamic_id().is_none());
    }

    #[test]
    fn is_panel_visible_checks_active_dock_stacks() {
        let mut manager = PanelManager::default();
        manager.dock.center.open(PanelId::builtin(PANEL_SETTINGS));
        manager.dock.bottom_visible = true;
        manager.dock.bottom.open(PanelId::builtin(PANEL_LOGS));
        manager.dock.right_visible = false;
        manager.dock.right.open(PanelId::builtin(PANEL_TERMINAL));

        assert!(manager.is_panel_visible(&PanelId::builtin(PANEL_SETTINGS)));
        assert!(manager.is_panel_visible(&PanelId::builtin(PANEL_LOGS)));
        assert!(!manager.is_panel_visible(&PanelId::builtin(PANEL_TERMINAL)));
    }

    #[test]
    fn legacy_dock_is_reset_to_monitor_layout() {
        let mut manager = PanelManager {
            layout_version: 0,
            ..Default::default()
        };
        manager.dock.bottom_visible = false;
        manager.dock.right_visible = true;
        manager.dock.right.open(PanelId::builtin(PANEL_LOGS));

        let layout = manager.ensure_tiles_layout();

        assert!(layout.bottom_visible(), "发送器区域默认可见");
        assert!(!layout.right_visible(), "设备抽屉默认隐藏");
        for pane in [PANEL_DEVICES, PANEL_TERMINAL, PANEL_LOGS] {
            assert!(
                layout
                    .tree
                    .tiles
                    .find_pane(&PanelId::builtin(pane))
                    .is_some(),
                "{pane} 必须存在于监视布局"
            );
        }
    }

    #[test]
    fn dynamic_pane_is_added_to_and_removed_from_tiles() {
        let mut manager = PanelManager::default();
        let dynamic = PanelId::dynamic("runtime");

        manager.open_tab(dynamic.clone());
        assert!(
            manager
                .ensure_tiles_layout()
                .tree
                .tiles
                .find_pane(&dynamic)
                .is_some()
        );

        manager.close_tab(dynamic.clone());
        assert!(
            manager
                .ensure_tiles_layout()
                .tree
                .tiles
                .find_pane(&dynamic)
                .is_none()
        );
    }

    #[test]
    fn opening_dynamic_pane_recovers_when_main_tabs_was_pruned() {
        let mut manager = PanelManager::default();
        let removed_main_tabs = manager.ensure_tiles_layout().main_tabs;
        manager
            .ensure_tiles_layout()
            .tree
            .remove_recursively(removed_main_tabs);

        let dynamic = PanelId::dynamic("runtime");
        manager.open_tab(dynamic.clone());
        assert_eq!(manager.active_tab, dynamic);

        let layout = manager.ensure_tiles_layout();
        let pane_id = layout
            .tree
            .tiles
            .find_pane(&dynamic)
            .expect("dynamic pane should be inserted");
        assert!(layout.tree.active_tiles().contains(&pane_id));
    }

    #[test]
    fn plugin_dynamic_panes_group_and_collapse_back_to_one_pane() {
        let mut manager = PanelManager::default();
        let first = PanelId::dynamic("demo.chart");
        let second = PanelId::dynamic("demo.form");
        let third = PanelId::dynamic("demo.gauge");

        manager.open_plugin_tab(first.clone(), "demo");
        manager.open_plugin_tab(second.clone(), "demo");
        manager.open_plugin_tab(third.clone(), "demo");

        {
            let layout = manager.ensure_tiles_layout();
            let group_id = *layout
                .plugin_groups
                .get("demo")
                .expect("second plugin pane should create a group");
            let first_id = layout.tree.tiles.find_pane(&first).expect("first pane");
            let second_id = layout.tree.tiles.find_pane(&second).expect("second pane");
            let Some(Tile::Container(egui_tiles::Container::Tabs(tabs))) =
                layout.tree.tiles.get(group_id)
            else {
                panic!("plugin group should be a tab container");
            };
            assert_eq!(tabs.children.len(), 3);
            assert_eq!(tabs.children[..2], [first_id, second_id]);
        }

        manager.close_tab(third);
        manager.close_tab(second);

        let layout = manager.ensure_tiles_layout();
        assert!(!layout.plugin_groups.contains_key("demo"));
        assert!(layout.tree.tiles.find_pane(&first).is_some());
    }

    #[test]
    fn dragging_a_plugin_panel_out_clears_the_automatic_group_label() {
        let mut manager = PanelManager::default();
        let first = PanelId::dynamic("demo.chart");
        let second = PanelId::dynamic("demo.form");
        manager.open_plugin_tab(first.clone(), "demo");
        manager.open_plugin_tab(second.clone(), "demo");

        let layout = manager.ensure_tiles_layout();
        let group_id = *layout.plugin_groups.get("demo").expect("plugin group");
        let second_id = layout.tree.tiles.find_pane(&second).expect("second pane");
        layout.tree.remove_recursively(second_id);

        assert!(layout.reconcile_plugin_groups());
        assert!(!layout.plugin_groups.contains_key("demo"));
        assert_eq!(layout.plugin_group_id(group_id), None);
    }

    #[test]
    fn tiles_layout_round_trips_through_workspace_json() {
        let mut manager = PanelManager::default();
        manager.ensure_tiles_layout().set_right_visible(true);

        let json = serde_json::to_string(&manager).expect("serialize tiles layout");
        let restored: PanelManager = serde_json::from_str(&json).expect("deserialize tiles layout");

        assert!(restored.tiles.is_some());
        assert!(restored.tiles.expect("tiles layout").right_visible());
    }

    #[test]
    fn resetting_layout_preserves_running_plugin_panels() {
        let mut manager = PanelManager::default();
        let first = PanelId::dynamic("demo.chart");
        let second = PanelId::dynamic("demo.form");
        manager.open_plugin_tab(first.clone(), "demo");
        manager.open_plugin_tab(second.clone(), "demo");

        manager.reset_tiles_layout();

        let layout = manager.ensure_tiles_layout();
        assert!(layout.tree.tiles.find_pane(&first).is_some());
        assert!(layout.tree.tiles.find_pane(&second).is_some());
        assert_eq!(
            layout
                .plugin_panel_owners
                .get("demo.chart")
                .map(String::as_str),
            Some("demo")
        );
        assert!(layout.plugin_groups.contains_key("demo"));
        assert_eq!(manager.active_tab, PanelId::builtin(PANEL_TERMINAL));
    }

    #[test]
    fn panel_id_accepts_legacy_dynamic_object() {
        // 旧版 PanelKind::Dynamic("abc") 序列化为 {"dynamic":"abc"}
        let restored: PanelId = serde_json::from_str(r#"{"dynamic":"abc"}"#).unwrap();
        assert_eq!(restored, PanelId::dynamic("abc"));
        assert!(restored.is_dynamic());
        assert_eq!(restored.dynamic_suffix(), Some("abc"));
    }

    #[test]
    fn panel_id_accepts_plain_string() {
        let restored: PanelId = serde_json::from_str(r#""devices""#).unwrap();
        assert_eq!(restored, PanelId::builtin(PANEL_DEVICES));
        assert!(restored.is_builtin());
    }

    #[test]
    fn panel_id_round_trips_as_plain_string() {
        let id = PanelId::dynamic("abc");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, r#""dynamic:abc""#);
        let restored: PanelId = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, id);
    }
}
