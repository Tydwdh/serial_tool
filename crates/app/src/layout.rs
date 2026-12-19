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

use gpui::{Bounds, Pixels, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

use crate::config::AppSettings;
use crate::dock::DockTree;
#[cfg(test)]
use crate::dock::PanelKind;

/// GPUI 工作区配置当前 schema 版本。
pub const SCHEMA_VERSION: u32 = 1;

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
/// 默认/最小窗口尺寸（逻辑像素）。
pub const DEFAULT_WINDOW_WIDTH: f32 = 1320.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 850.0;
pub const MIN_WINDOW_WIDTH: f32 = 1080.0;
pub const MIN_WINDOW_HEIGHT: f32 = 700.0;
const MAX_WINDOW_DIMENSION: f32 = 16_384.0;

/// 上次关闭/移动时的窗口位置与尺寸（逻辑像素）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowGeometry {
    pub fn from_window_bounds(bounds: WindowBounds) -> Option<Self> {
        let maximized = !matches!(bounds, WindowBounds::Windowed(_));
        let bounds = bounds.get_bounds();
        Self {
            x: bounds.origin.x.as_f32(),
            y: bounds.origin.y.as_f32(),
            width: bounds.size.width.as_f32(),
            height: bounds.size.height.as_f32(),
            maximized,
        }
        .sanitized()
    }

    pub fn sanitized(self) -> Option<Self> {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
        {
            return None;
        }
        Some(Self {
            width: self.width.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_DIMENSION),
            height: self.height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_DIMENSION),
            ..self
        })
    }

    /// 与指定显示器可见区域的交集面积，用于选择要恢复到的显示器。
    pub fn overlap_area(&self, visible: Bounds<Pixels>) -> f64 {
        let left = visible.origin.x.as_f32();
        let top = visible.origin.y.as_f32();
        let right = left + visible.size.width.as_f32();
        let bottom = top + visible.size.height.as_f32();
        let overlap_x = (self.x + self.width).min(right) - self.x.max(left);
        let overlap_y = (self.y + self.height).min(bottom) - self.y.max(top);
        if overlap_x <= 0.0 || overlap_y <= 0.0 {
            0.0
        } else {
            f64::from(overlap_x) * f64::from(overlap_y)
        }
    }

    /// 把保存的几何约束到一块显示器的可见区域内，避免显示器拔掉后窗口落到屏幕外。
    pub fn fit_to_visible(&self, visible: Bounds<Pixels>) -> WindowBounds {
        let left = visible.origin.x.as_f32();
        let top = visible.origin.y.as_f32();
        let max_width = visible.size.width.as_f32().max(320.0);
        let max_height = visible.size.height.as_f32().max(240.0);
        let width = self.width.clamp(MIN_WINDOW_WIDTH.min(max_width), max_width);
        let height = self
            .height
            .clamp(MIN_WINDOW_HEIGHT.min(max_height), max_height);
        let x = self.x.clamp(left, (left + max_width - width).max(left));
        let y = self.y.clamp(top, (top + max_height - height).max(top));
        let bounds = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
        if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        }
    }
}

/// 可持久化的布局快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutState {
    /// 配置 schema 版本；写入时使用当前版本，读取未来版本时只读保护。
    #[serde(default)]
    pub schema_version: u32,
    /// 主区域占可用高度的比例，范围为 `MIN_MAIN_RATIO..=MAX_MAIN_RATIO`。
    #[serde(default = "default_ratio")]
    pub main_ratio: f32,
    /// 发送器区域是否可见。
    #[serde(default = "default_true")]
    pub sender_visible: bool,
    /// 多窗格 Dock 树（标签、拆分、比例）。
    #[serde(default)]
    pub dock: DockTree,
    /// 串口、发送、主题与限流等应用设置。
    #[serde(default)]
    pub settings: AppSettings,
    /// 上次窗口位置与尺寸；缺失时由平台居中打开默认尺寸。
    #[serde(default)]
    pub window: Option<WindowGeometry>,
    /// 来自更高版本配置时为 true：本次以默认值运行，但绝不写回原文件。
    #[serde(skip)]
    pub read_only: bool,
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
            schema_version: SCHEMA_VERSION,
            main_ratio: DEFAULT_MAIN_RATIO,
            sender_visible: true,
            dock: DockTree::default(),
            settings: AppSettings::default(),
            window: None,
            read_only: false,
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
        self.schema_version = SCHEMA_VERSION;
        self.main_ratio = ratio.clamp(MIN_MAIN_RATIO, MAX_MAIN_RATIO);
        self.dock = self.dock.sanitized();
        self.settings = self.settings.sanitized();
        self.window = self.window.and_then(WindowGeometry::sanitized);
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

fn quarantine_layout(path: &Path, reason: &str) {
    match tool_core::config::quarantine_corrupt_file(path) {
        Ok(Some(backup)) => {
            log::warn!("GPUI 配置损坏（{reason}），已隔离到 {}", backup.display());
        }
        Ok(None) => {}
        Err(error) => log::warn!("隔离损坏的 GPUI 配置失败：{error}"),
    }
}

/// 读取并清洗布局；JSON 损坏时隔离为 `.corrupt-*.backup` 并回落默认。
/// 更高 schema 版本的文件按只读处理，保留原文件不覆盖。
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
    if let Some((dock, sender_visible, main_ratio)) = DockTree::from_legacy_workspace(&legacy) {
        state.dock = dock;
        if let Some(visible) = sender_visible {
            state.sender_visible = visible;
        }
        if let Some(ratio) = main_ratio {
            state.main_ratio = ratio;
        }
    }
    state.sanitized()
}

pub fn load_layout(path: &Path) -> LayoutState {
    let Ok(text) = fs::read_to_string(path) else {
        return LayoutState::default();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        quarantine_layout(path, "JSON 解析失败");
        return LayoutState::default();
    };
    let Some(object) = value.as_object() else {
        quarantine_layout(path, "根节点不是 JSON 对象");
        return LayoutState::default();
    };
    let version = tool_core::config::declared_schema_version(object).unwrap_or(0);
    if version > SCHEMA_VERSION {
        log::warn!(
            "GPUI 配置版本 {version} 高于当前支持的 {SCHEMA_VERSION}，以只读模式使用默认布局：{}",
            path.display()
        );
        return LayoutState {
            read_only: true,
            ..Default::default()
        };
    }
    match serde_json::from_value::<LayoutState>(value) {
        Ok(mut state) => {
            state = state.sanitized();
            state.dock = state.dock.without_plugin_panels();
            state
        }
        Err(error) => {
            quarantine_layout(path, &format!("配置字段无效：{error}"));
            LayoutState::default()
        }
    }
}

/// 原子写入布局：先写同目录临时文件，备份旧文件后替换目标文件。
pub fn save_layout(path: &Path, state: &LayoutState) -> std::io::Result<()> {
    if state.read_only {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "更高版本的配置文件为只读，拒绝覆盖",
        ));
    }
    let state = state.clone().sanitized();
    let text = serde_json::to_string_pretty(&state)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    tool_core::config::atomic_write_text(path, &text).map_err(std::io::Error::other)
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
        assert!(state.dock.active_contains(PanelKind::Terminal));
    }

    #[test]
    fn save_and_load_round_trip() {
        let path = temp_path("roundtrip");
        let mut state = LayoutState {
            main_ratio: 0.58,
            sender_visible: true,
            window: Some(WindowGeometry {
                x: 120.0,
                y: 80.0,
                width: 1400.0,
                height: 900.0,
                maximized: false,
            }),
            ..Default::default()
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

        let corrupt = temp_path("corrupt-file.json");
        fs::write(&corrupt, b"{ not valid json").expect("fixture write");
        assert_eq!(load_layout(&corrupt), LayoutState::default());
        assert!(!corrupt.exists(), "损坏文件必须被移走隔离");
        let prefix = format!(
            "{}.corrupt-",
            corrupt.file_name().unwrap().to_string_lossy()
        );
        let backup = corrupt
            .parent()
            .unwrap()
            .read_dir()
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
            })
            .expect("corrupt quarantine backup");
        assert!(backup.to_string_lossy().ends_with(".backup"));
        assert_eq!(
            fs::read_to_string(&backup).unwrap(),
            "{ not valid json",
            "隔离副本必须保留原内容"
        );
        let _ = fs::remove_file(backup);
    }

    #[test]
    fn save_creates_backup_before_overwriting() {
        let path = temp_path("backup.json");
        let first = LayoutState {
            main_ratio: 0.51,
            ..Default::default()
        };
        save_layout(&path, &first).expect("first save");
        let backup = path.with_extension("json.backup");
        assert!(!backup.exists(), "首次保存没有旧文件可备份");

        let second = LayoutState {
            main_ratio: 0.64,
            ..Default::default()
        };
        save_layout(&path, &second).expect("second save");
        let backup_text = fs::read_to_string(&backup).expect("backup written");
        let backup_state: LayoutState = serde_json::from_str(&backup_text).expect("backup JSON");
        assert_eq!(backup_state.main_ratio, 0.51);
        assert_eq!(load_layout(&path).main_ratio, 0.64);
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(backup);
    }

    #[test]
    fn future_schema_is_read_only_and_never_overwritten() {
        let path = temp_path("future.json");
        let original = r#"{"schema_version": 999, "main_ratio": 0.5, "future_data": true}"#;
        fs::write(&path, original).expect("fixture write");
        let state = load_layout(&path);
        assert!(state.read_only);
        assert_eq!(state.main_ratio, DEFAULT_MAIN_RATIO);
        assert!(save_layout(&path, &state).is_err(), "只读布局必须拒绝写回");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn legacy_version_key_is_accepted_as_schema() {
        let path = temp_path("v0.json");
        fs::write(&path, r#"{"version": 0, "main_ratio": 0.6}"#).expect("fixture write");
        let state = load_layout(&path);
        assert!(!state.read_only);
        assert_eq!(state.schema_version, SCHEMA_VERSION);
        assert_eq!(state.main_ratio, 0.6);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn out_of_range_values_are_sanitized() {
        let state = LayoutState {
            main_ratio: 99.0,
            sender_visible: false,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(state.main_ratio, MAX_MAIN_RATIO);
        assert!(state.dock.active_contains(PanelKind::Terminal));

        let nan = LayoutState {
            main_ratio: f32::NAN,
            sender_visible: true,
            ..Default::default()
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
    fn window_geometry_is_sanitized_and_fitted_to_display() {
        let display = Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)));
        let geometry = WindowGeometry {
            x: -400.0,
            y: 950.0,
            width: 300.0,
            height: 120.0,
            maximized: false,
        }
        .sanitized()
        .expect("finite geometry should sanitize");
        assert_eq!(geometry.width, MIN_WINDOW_WIDTH);
        assert_eq!(geometry.height, MIN_WINDOW_HEIGHT);

        match geometry.fit_to_visible(display) {
            WindowBounds::Windowed(bounds) => {
                assert!(bounds.origin.x >= px(0.));
                assert!(bounds.origin.y >= px(0.));
                assert!(bounds.origin.x + bounds.size.width <= px(1920.));
                assert!(bounds.origin.y + bounds.size.height <= px(1080.));
                assert!(bounds.size.width >= px(MIN_WINDOW_WIDTH));
            }
            other => panic!("expected windowed bounds, got {other:?}"),
        }

        let saved = WindowGeometry {
            x: 100.0,
            y: 100.0,
            width: 1320.0,
            height: 850.0,
            maximized: true,
        };
        assert!(saved.overlap_area(display) > 0.0);
        assert!(matches!(
            saved.fit_to_visible(display),
            WindowBounds::Maximized(_)
        ));
        let offscreen = WindowGeometry {
            x: -4000.0,
            ..saved
        };
        assert_eq!(offscreen.overlap_area(display), 0.0);
    }

    #[test]
    fn non_finite_window_geometry_is_dropped() {
        let bad = WindowGeometry {
            x: f32::NAN,
            y: 0.0,
            width: 1200.0,
            height: 800.0,
            maximized: false,
        };
        assert!(bad.sanitized().is_none());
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
