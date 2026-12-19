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

use crate::config::AppSettings;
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
/// 发送器输入框随内容增长的最少行数。
pub const SENDER_INPUT_MIN_LINES: usize = 1;
/// 发送器输入框最多显示行数，超过后框内滚动。
pub const SENDER_INPUT_MAX_LINES: usize = 12;
/// 发送器标题栏高度（px）。
pub const SENDER_HEADER_HEIGHT: f32 = 40.0;
/// 发送器底栏最小高度（px）。
pub const SENDER_FOOTER_HEIGHT: f32 = 42.0;
/// 发送器输入框上下外边距合计（px）。
pub const SENDER_INPUT_MARGIN_Y: f32 = 16.0;
/// 发送器输入框上下内边距合计（px）。
pub const SENDER_INPUT_PADDING_Y: f32 = 16.0;
/// 发送器输入框上下描边合计（px）。
pub const SENDER_INPUT_BORDER_Y: f32 = 2.0;
/// 发送历史列表单行高度（px）。
pub const SENDER_HISTORY_ROW_HEIGHT: f32 = 26.0;
/// 发送历史列表最大高度（px）。
pub const SENDER_HISTORY_MAX_HEIGHT: f32 = 92.0;

/// 可持久化的布局快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutState {
    /// 主区域占可用高度的比例，范围为 `MIN_MAIN_RATIO..=MAX_MAIN_RATIO`。
    #[serde(default = "default_ratio")]
    pub main_ratio: f32,
    /// 发送器区域是否可见。
    #[serde(default = "default_true")]
    pub sender_visible: bool,
    /// 发送器是否被用户拖动锁定为固定占比；为 false 时高度完全贴合内容。
    #[serde(default)]
    pub sender_pinned: bool,
    /// 多窗格 Dock 树（标签、拆分、比例）。
    #[serde(default)]
    pub dock: DockTree,
    /// 串口、发送、主题与限流等应用设置。
    #[serde(default)]
    pub settings: AppSettings,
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
            sender_visible: true,
            sender_pinned: false,
            dock: DockTree::default(),
            settings: AppSettings::default(),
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
        self.settings = self.settings.sanitized();
        self
    }
}

/// 供 Dock 列布局使用的竖向几何（窗口视口高度为输入）。
///
/// `available` 是扣除顶栏、状态栏、上下内边距与分割条后，主区域与发送器可分配的高度。
#[derive(Debug, Clone, Copy, PartialEq)]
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

/// 发送历史列表在给定条目数下的占用高度。
pub fn sender_history_height(count: usize) -> f32 {
    if count == 0 {
        0.0
    } else {
        (count as f32 * SENDER_HISTORY_ROW_HEIGHT).min(SENDER_HISTORY_MAX_HEIGHT)
    }
}

/// 发送器输入框按内容行数所需的高度（含内边距）。
pub fn sender_input_required_height(line_count: usize, line_height: f32) -> f32 {
    let lines = line_count
        .max(1)
        .clamp(SENDER_INPUT_MIN_LINES, SENDER_INPUT_MAX_LINES) as f32;
    let line_height = if line_height.is_finite() && line_height > 0.0 {
        line_height
    } else {
        17.5
    };
    line_height * lines + SENDER_INPUT_PADDING_Y + SENDER_INPUT_BORDER_Y
}

/// 发送器整体所需的最小高度：标题栏、输入框、外边距与底栏。
pub fn sender_required_height(line_count: usize, line_height: f32, history_height: f32) -> f32 {
    let history = if history_height.is_finite() {
        history_height.clamp(0.0, SENDER_HISTORY_MAX_HEIGHT)
    } else {
        0.0
    };
    SENDER_HEADER_HEIGHT
        + SENDER_FOOTER_HEIGHT
        + SENDER_INPUT_MARGIN_Y
        + sender_input_required_height(line_count, line_height)
        + history
}

/// 未手动锁定发送器高度时，发送器完全贴合内容并随内容增减；上限仍受主区域最小占比约束。
pub fn auto_sender_geometry(
    viewport_height: f32,
    sender_visible: bool,
    required_sender_height: f32,
) -> DockGeometry {
    let mut geometry = dock_geometry(viewport_height, DEFAULT_MAIN_RATIO, sender_visible);
    if geometry.sender_height <= 0.0 || geometry.available <= 0.0 {
        return geometry;
    }
    let max_sender = geometry.available * (1.0 - MIN_MAIN_RATIO);
    let required = if required_sender_height.is_finite() {
        required_sender_height.max(0.0)
    } else {
        0.0
    };
    let sender_height = required.min(max_sender);
    geometry.sender_height = sender_height;
    geometry.main_height = (geometry.available - sender_height).max(0.0);
    geometry
}

/// 应用发送器内容所需的最小高度：从主区域借用空间，且不把主区域压到最小占比以下。
pub fn apply_sender_min_height(mut geometry: DockGeometry, min_sender_height: f32) -> DockGeometry {
    if geometry.sender_height <= 0.0 || geometry.available <= 0.0 {
        return geometry;
    }
    let max_sender = geometry.available * (1.0 - MIN_MAIN_RATIO);
    let required = if min_sender_height.is_finite() {
        min_sender_height.max(0.0)
    } else {
        0.0
    };
    let sender_height = geometry.sender_height.max(required).min(max_sender);
    geometry.sender_height = sender_height;
    geometry.main_height = (geometry.available - sender_height).max(0.0);
    geometry
}

/// 拖动分割条时，主区域占比不得大到把发送器压到内容所需高度以下。
pub fn max_main_ratio_for_sender(available_height: f32, min_sender_height: f32) -> f32 {
    if !available_height.is_finite() || available_height <= 0.0 {
        return MAX_MAIN_RATIO;
    }
    let required = if min_sender_height.is_finite() {
        min_sender_height.max(0.0)
    } else {
        0.0
    };
    (1.0 - required / available_height).clamp(MIN_MAIN_RATIO, MAX_MAIN_RATIO)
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

/// 布局文件路径：`HARDWARE_WORKBENCH_GPUI_LAYOUT` 覆盖；默认写入平台配置目录的
/// `HardwareWorkbench/gpui-workspace.json`，与 egui 的 `workspace.json` 分开保存。
pub fn layout_path() -> PathBuf {
    if let Ok(path) = std::env::var("HARDWARE_WORKBENCH_GPUI_LAYOUT")
        && !path.trim().is_empty()
    {
        return PathBuf::from(path);
    }
    if let Some(dir) = dirs_next::config_dir() {
        return dir.join("HardwareWorkbench").join("gpui-workspace.json");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("gpui-workspace.json")
}

/// 读取并清洗布局；文件不存在、JSON 损坏或权限失败都返回默认布局。
/// 加载 GPUI 工作区；首次运行时从旧 `workspace.json` 迁移可识别字段与 Dock 布局。
pub fn load_layout_with_legacy() -> LayoutState {
    let path = layout_path();
    if path.exists() {
        return load_layout(&path);
    }
    let Some(legacy) = crate::config::legacy_workspace_path()
        .and_then(|legacy| fs::read_to_string(legacy).ok())
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    else {
        return LayoutState::default();
    };
    let mut state = LayoutState {
        settings: AppSettings::from_legacy_workspace(&legacy),
        ..LayoutState::default()
    };
    if let Some((dock, sender_visible)) = DockTree::from_legacy_workspace(&legacy) {
        state.dock = dock;
        if let Some(visible) = sender_visible {
            state.sender_visible = visible;
        }
    }
    state.sanitized()
}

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
        assert!(state.sender_visible);
        assert!(!state.sender_pinned);
        assert!(state.dock.active_contains(PanelKind::Terminal));
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = temp_path("roundtrip");
        let mut state = LayoutState {
            main_ratio: 0.58,
            sender_visible: true,
            sender_pinned: true,
            dock: DockTree::default(),
            settings: AppSettings::default(),
        };
        state.dock.drop_tab(
            crate::dock::TabDrag {
                pane_id: 1,
                panel: PanelKind::Devices,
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
            sender_visible: false,
            sender_pinned: false,
            dock: DockTree::default(),
            settings: AppSettings::default(),
        }
        .sanitized();
        assert_eq!(state.main_ratio, MAX_MAIN_RATIO);
        assert!(state.dock.active_contains(PanelKind::Terminal));

        let nan = LayoutState {
            main_ratio: f32::NAN,
            sender_visible: true,
            sender_pinned: false,
            dock: DockTree::default(),
            settings: AppSettings::default(),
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

    #[test]
    fn sender_required_height_tracks_lines_and_history() {
        let empty = sender_required_height(1, 17.5, 0.0);
        let four = sender_required_height(4, 17.5, 0.0);
        let twelve = sender_required_height(12, 17.5, 0.0);
        let overflow = sender_required_height(30, 17.5, 0.0);
        assert!(four > empty, "内容行数增加时输入框高度逐行增长");
        assert_eq!(twelve, overflow, "超过 12 行后高度封顶");
        assert!(twelve > four);
        assert!((sender_input_required_height(6, 17.5) - (6.0 * 17.5 + 18.0)).abs() < 0.01);
        assert_eq!(
            sender_input_required_height(0, 17.5),
            sender_input_required_height(1, 17.5)
        );

        let with_history = sender_required_height(4, 17.5, sender_history_height(2));
        assert!(with_history > four);
        assert_eq!(sender_history_height(9), SENDER_HISTORY_MAX_HEIGHT);
    }

    #[test]
    fn sender_min_height_borrows_space_and_clamps() {
        let geometry = dock_geometry(850.0, 0.72, true);
        let required = sender_required_height(12, 17.5, 0.0);
        let fitted = apply_sender_min_height(geometry, required);
        assert!((fitted.sender_height - required).abs() < 0.01);
        assert!((fitted.main_height + fitted.sender_height - fitted.available).abs() < 0.01);
        assert!(fitted.main_height < geometry.main_height);

        let huge = apply_sender_min_height(geometry, 10_000.0);
        let max_sender = geometry.available * (1.0 - MIN_MAIN_RATIO);
        assert!((huge.sender_height - max_sender).abs() < 0.01);
        assert!((huge.main_height - geometry.available * MIN_MAIN_RATIO).abs() < 0.01);

        let hidden = apply_sender_min_height(dock_geometry(850.0, 0.72, false), required);
        assert_eq!(hidden.sender_height, 0.0);

        let one_line = sender_required_height(1, 18.0, 0.0);
        let auto = auto_sender_geometry(850.0, true, one_line);
        assert!((auto.sender_height - one_line).abs() < 0.01);
        assert!((auto.main_height + auto.sender_height - auto.available).abs() < 0.01);

        let auto_grown = auto_sender_geometry(850.0, true, required);
        assert!(auto_grown.sender_height > auto.sender_height);
        let auto_huge = auto_sender_geometry(850.0, true, 10_000.0);
        assert!((auto_huge.sender_height - max_sender).abs() < 0.01);

        let ratio = max_main_ratio_for_sender(geometry.available, required);
        assert!((ratio - (1.0 - required / geometry.available)).abs() < 0.001);
        assert_eq!(
            max_main_ratio_for_sender(geometry.available, 10_000.0),
            MIN_MAIN_RATIO
        );
    }
}
