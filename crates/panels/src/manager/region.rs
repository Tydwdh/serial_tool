//! 命名停靠区域（底部/右侧）的重建参数。
//!
//! 输入：区域身份；输出：默认成员、挂载方向与恢复份额。
//! 不变量：重建一个区域不会凭空创建面板；候选面板必须已存在于 tiles 树中，
//! 由 `TilesLayout::restore_region` 统一搬运。

use egui_tiles::LinearDir;

use super::{PANEL_LOGS, PANEL_SENDER, PANEL_TERMINAL, PanelId};

/// 底部/右侧这两个"命名区域"。
///
/// 它们各自只是一个标签容器。用户可以把区域里的面板全部拖走，容器被
/// `prune_empty_tabs` 剪掉后 `bottom_tabs`/`right_tabs` 就悬空了；这个枚举把
/// "重建该区域"需要的默认成员、挂载方向和份额集中在一处。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RegionSlot {
    Bottom,
    Right,
}

impl RegionSlot {
    /// 没有记住任何成员时的默认面板。
    pub(super) fn default_panes(self) -> Vec<PanelId> {
        match self {
            Self::Bottom => vec![
                PanelId::builtin(PANEL_TERMINAL),
                PanelId::builtin(PANEL_LOGS),
                PanelId::builtin(PANEL_SENDER),
            ],
            Self::Right => vec![
                PanelId::builtin(PANEL_LOGS),
                PanelId::builtin(PANEL_TERMINAL),
            ],
        }
    }

    /// 该区域所在的线性容器方向：挂到已有根上时要求根是这个方向，
    /// 方向不合适而新包一层容器时也用它作方向。
    pub(super) fn root_linear_dir(self) -> LinearDir {
        match self {
            Self::Bottom => LinearDir::Vertical,
            Self::Right => LinearDir::Horizontal,
        }
    }

    /// 重建时给新容器的份额（相对于相邻区域，用户仍可拖动调整）。
    pub(super) fn restored_share(self) -> f32 {
        match self {
            Self::Bottom => 0.35,
            Self::Right => 0.5,
        }
    }
}
