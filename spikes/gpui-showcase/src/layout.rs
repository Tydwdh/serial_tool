//! Dock 布局模型、拖拽几何与持久化。
//!
//! 对应原工程 `DockLayout` / `TilesLayout` 的最小骨架：
//! - 主区域与发送器之间是可拖拽的竖向分割（比例 0.35..0.82）；
//! - 发送器可折叠/恢复；
//! - 当前标签页、设备抽屉与分割比例写入 JSON，重启后恢复；
//! - 损坏或越界文件回落到默认布局，不阻塞启动。
//!
//! 所有几何计算与读写都在纯逻辑层，可直接单测；渲染层只消费这里的结果。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dock::DockTree;
#[cfg(test)]
use crate::dock::PanelKind;

/// 顶栏高度（px）。
pub const TOP_BAR_HEIGHT: f32 = 56.0;
/// 状态栏高度（px）。
pub const STATUS_BAR_HEIGHT: f32 = 34.0;
/// 中央 Dock 区的上下内边距（px）。
pub const DOCK_V_PADDING: f32 = 9.0;
/// 主区域与发送器之间的可拖拽分割条高度（px）。
pub const DIVIDER_HEIGHT: f32 = 8.0;
/// 主区域最小占比（发送器最大占比）。
pub const MIN_MAIN_RATIO: f32 = 0.35;
/// 主区域最大占比（发送器最小占比）。
pub const MAX_MAIN_RATIO: f32 = 0.82;
/// 默认主区域占比，与原工程 `TilesLayout::current_default` 的 0.72 对齐。
pub const DEFAULT_MAIN_RATIO: f32 = 0.72;
/// 发送器折叠后的提示条高度（px）。
pub const COLLAPSED_SENDER_HEIGHT: f32 = 34.0;

/// 可持久化的布局快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutState {
    /// 主区域占可用高度的比例，范围为 `MIN_MAIN_RATIO..=MAX_MAIN_RATIO`。
    #[serde(default = "default_ratio")]
    pub main_ratio: f32,
    /// 设备与连接抽屉是否展开。
    #[serde(default)]
    pub devices_open: bool,
    /// 发送器区域是否可见。
    #[serde(default = "default_true")]
    pub sender_visible: bool,
    /// 多窗格 Dock 树（标签、拆分、比例）。
    #[serde(default)]
    pub dock: DockTree,
}

fn default_ratio() -> f32 {
    DEFAULT_MAIN_RATIO
}

fn default_true() -> bool {
    true
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            main_ratio: DEFAULT_MAIN_RATIO,
            devices_open: true,
            sender_visible: true,
            dock: DockTree::default(),
        }
    }
}

impl LayoutState {
    /// 把外部 JSON 或旧文件里的越界值收拢到有效范围。
    pub fn sanitized(mut self) -> Self {
        let ratio = if self.main_ratio.is_finite() {
            self.main_ratio
        } else {
            DEFAULT_MAIN_RATIO
        };
        self.main_ratio = ratio.clamp(MIN_MAIN_RATIO, MAX_MAIN_RATIO);
        self.dock = self.dock.sanitized();
        self
    }
}

/// 供 Dock 列布局使用的竖向几何（窗口视口高度为输入）。
///
/// `available` 是扣除顶栏、状态栏、上下内边距与分割条后，主区域与发送器可分配的高度。
#[allow(dead_code)]
pub struct DockGeometry {
    pub available: f32,
    pub main_height: f32,
    pub sender_height: f32,
}

pub fn dock_geometry(viewport_height: f32, main_ratio: f32, sender_visible: bool) -> DockGeometry {
    let dock_height =
        (viewport_height - TOP_BAR_HEIGHT - STATUS_BAR_HEIGHT - DOCK_V_PADDING * 2.0).max(0.0);
    let available = if sender_visible {
        (dock_height - DIVIDER_HEIGHT).max(0.0)
    } else {
        dock_height
    };
    let ratio = if main_ratio.is_finite() {
        main_ratio.clamp(MIN_MAIN_RATIO, MAX_MAIN_RATIO)
    } else {
        DEFAULT_MAIN_RATIO
    };
    let sender_height = if sender_visible {
        available * (1.0 - ratio)
    } else {
        0.0
    };
    let main_height = if sender_visible {
        available * ratio
    } else {
        available
    };
    DockGeometry {
        available,
        main_height,
        sender_height,
    }
}

/// 拖动分割条时，由窗口内指针 Y 坐标反推主区域占比。
///
/// 分割条中心跟随指针：发送器底边固定在 Dock 底部，因此
/// `sender_height = dock_bottom - (pointer_y + DIVIDER_HEIGHT / 2)`。
pub fn ratio_from_pointer(pointer_y: f32, viewport_height: f32) -> f32 {
    let dock_top = TOP_BAR_HEIGHT + DOCK_V_PADDING;
    let dock_bottom = (viewport_height - STATUS_BAR_HEIGHT - DOCK_V_PADDING).max(dock_top);
    let available = (dock_bottom - dock_top - DIVIDER_HEIGHT).max(1.0);
    let sender_height = (dock_bottom - pointer_y - DIVIDER_HEIGHT * 0.5).clamp(0.0, available);
    let ratio = 1.0 - sender_height / available;
    ratio.clamp(MIN_MAIN_RATIO, MAX_MAIN_RATIO)
}

/// 布局文件路径：`GPUI_SHOWCASE_LAYOUT` 覆盖；Windows 使用 `%APPDATA%`；
/// 其它平台回落临时目录。原型阶段不写入主工程配置目录。
pub fn layout_path() -> PathBuf {
    if let Ok(path) = std::env::var("GPUI_SHOWCASE_LAYOUT")
        && !path.trim().is_empty()
    {
        return PathBuf::from(path);
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return PathBuf::from(appdata)
            .join("HardwareWorkbench")
            .join("gpui-showcase-layout.json");
    }
    std::env::temp_dir().join("gpui-showcase-layout.json")
}

/// 读取并清洗布局；文件不存在、JSON 损坏或权限失败都返回默认布局。
pub fn load_layout(path: &Path) -> LayoutState {
    let Ok(text) = fs::read_to_string(path) else {
        return LayoutState::default();
    };
    match serde_json::from_str::<LayoutState>(&text) {
        Ok(state) => state.sanitized(),
        Err(_) => LayoutState::default(),
    }
}

/// 原子写入布局：先写同目录临时文件，再替换目标文件。
pub fn save_layout(path: &Path, state: &LayoutState) -> std::io::Result<()> {
    let state = state.clone().sanitized();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(&state)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    fs::write(&tmp, bytes)?;
    if fs::rename(&tmp, path).is_err() {
        fs::copy(&tmp, path)?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "gpui-showcase-{tag}-{}-{stamp}.json",
            std::process::id()
        ))
    }

    #[test]
    fn default_matches_original_layout_share() {
        let state = LayoutState::default();
        assert_eq!(state.main_ratio, DEFAULT_MAIN_RATIO);
        assert!(state.devices_open);
        assert!(state.sender_visible);
        assert!(state.dock.active_contains(PanelKind::Terminal));
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = temp_path("roundtrip");
        let mut state = LayoutState {
            main_ratio: 0.58,
            devices_open: false,
            sender_visible: true,
            dock: DockTree::default(),
        };
        state.dock.drop_tab(
            crate::dock::TabDrag {
                pane_id: 1,
                panel: PanelKind::Perf,
            },
            1,
            crate::dock::DropZone::Right,
        );
        save_layout(&path, &state).expect("save should succeed");
        assert_eq!(load_layout(&path), state);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn corrupt_or_missing_file_falls_back_to_default() {
        let missing = temp_path("missing");
        assert_eq!(load_layout(&missing), LayoutState::default());

        let corrupt = temp_path("corrupt");
        fs::write(&corrupt, b"{ not valid json").expect("fixture write");
        assert_eq!(load_layout(&corrupt), LayoutState::default());
        let _ = fs::remove_file(corrupt);
    }

    #[test]
    fn out_of_range_values_are_sanitized() {
        let state = LayoutState {
            main_ratio: 99.0,
            devices_open: true,
            sender_visible: false,
            dock: DockTree::default(),
        }
        .sanitized();
        assert_eq!(state.main_ratio, MAX_MAIN_RATIO);
        assert!(state.dock.active_contains(PanelKind::Terminal));

        let nan = LayoutState {
            main_ratio: f32::NAN,
            devices_open: false,
            sender_visible: true,
            dock: DockTree::default(),
        }
        .sanitized();
        assert_eq!(nan.main_ratio, DEFAULT_MAIN_RATIO);
        assert!(nan.dock.contains(PanelKind::Logs));
    }

    #[test]
    fn geometry_respects_chrome_and_visibility() {
        let visible = dock_geometry(850.0, 0.72, true);
        assert!((visible.available - (850.0 - 56.0 - 34.0 - 18.0 - 8.0)).abs() < 0.01);
        assert!((visible.main_height + visible.sender_height - visible.available).abs() < 0.01);
        assert!(visible.sender_height > 0.0);

        let hidden = dock_geometry(850.0, 0.72, false);
        assert_eq!(hidden.sender_height, 0.0);
        assert!((hidden.available - (850.0 - 56.0 - 34.0 - 18.0)).abs() < 0.01);
        assert!((hidden.main_height - hidden.available).abs() < 0.01);
    }

    #[test]
    fn pointer_ratio_tracks_divider_and_clamps() {
        // 850 视口：dock_top=65，dock_bottom=807，available=734。
        // 指针放在让主区域为 72%、发送器为 28% 的位置。
        let sender = 734.0 * 0.28;
        let pointer = 807.0 - sender - DIVIDER_HEIGHT * 0.5;
        let ratio = ratio_from_pointer(pointer, 850.0);
        assert!((ratio - 0.72).abs() < 0.001, "ratio was {ratio}");

        // 指针越靠上 → 发送器越高 → 主区域占比越小。
        assert_eq!(ratio_from_pointer(0.0, 850.0), MIN_MAIN_RATIO);
        assert_eq!(ratio_from_pointer(10_000.0, 850.0), MAX_MAIN_RATIO);
    }
}
