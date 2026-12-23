//! 跨模块共享的界面枚举、窗口 ui 状态与变高列表同步规则。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, FollowMode, IntoElement, ListAlignment, ListState, Pixels, Styled, canvas, px};
use tool_core::{Direction, LogLevel};
use tool_ui::controls::SliderHandle;

use crate::app::helpers::{format_raw_visible, format_terminal_text, strip_terminal_line_ending};
use crate::config::layout::WindowGeometry;
use crate::dock::Axis;
use crate::terminal::state::TermRow;

pub(crate) fn new_follow_list() -> ListState {
    let state = ListState::new(0, ListAlignment::Top, px(400.));
    state.set_follow_mode(FollowMode::Tail);
    state
}

pub(crate) fn sync_variable_list(
    scroll: &ListState,
    old_keys: &[u64],
    new_keys: &[u64],
    auto_follow: bool,
) {
    if old_keys == new_keys {
        return;
    }
    let old_len = old_keys.len();
    let new_len = new_keys.len();
    if new_len >= old_len && new_keys.starts_with(old_keys) {
        scroll.splice(old_len..old_len, new_len - old_len);
        return;
    }
    if old_len > 0 && new_len > 0 {
        for removed in 1..=old_len {
            let common = old_len - removed;
            if new_len >= common && new_keys[..common] == old_keys[removed..] {
                scroll.splice(0..removed, 0);
                if new_len > common {
                    scroll.splice(common..common, new_len - common);
                }
                return;
            }
        }
    }
    scroll.reset(new_len);
    scroll.set_follow_mode(if auto_follow {
        FollowMode::Tail
    } else {
        FollowMode::Normal
    });
}

pub(crate) fn record_row_bounds(
    row_id: u64,
    bounds_map: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            bounds_map.borrow_mut().insert(row_id, bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

pub(crate) fn center_pending_row(
    pending: &mut Option<u64>,
    row_bounds: &Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    list_top: &Rc<Cell<f32>>,
    list_height: &Rc<Cell<f32>>,
    scroll: &ListState,
) {
    let Some(row_id) = *pending else {
        return;
    };
    let Some(bounds) = row_bounds.borrow().get(&row_id).copied() else {
        return;
    };
    let height = list_height.get();
    if height <= 0.0 || bounds.size.height.as_f32() <= 0.0 {
        return;
    }
    let row_center = (bounds.top().as_f32() + bounds.bottom().as_f32()) * 0.5;
    let viewport_center = list_top.get() + height * 0.5;
    let delta = row_center - viewport_center;
    if delta.abs() > 0.5 {
        scroll.scroll_by(px(delta));
    }
    *pending = None;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TerminalMode {
    Text,
    Hex,
    Raw,
}

impl TerminalMode {
    pub(crate) fn content<'a>(self, row: &'a TermRow) -> std::borrow::Cow<'a, str> {
        use std::borrow::Cow;
        match self {
            Self::Hex => Cow::Borrowed(&row.hex),
            Self::Raw => Cow::Owned(format_raw_visible(&row.text)),
            Self::Text => Cow::Owned(format_terminal_text(strip_terminal_line_ending(&row.text))),
        }
    }

    pub(crate) fn column_name(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Raw => "raw",
            Self::Text => "text",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TermFilter {
    All,
    Rx,
    Tx,
}

impl TermFilter {
    pub(crate) fn accepts(self, direction: Direction) -> bool {
        match self {
            Self::All => true,
            Self::Rx => direction == Direction::Rx,
            Self::Tx => direction == Direction::Tx,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Rx => "RX",
            Self::Tx => "TX",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogFilter {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogFilter {
    pub(crate) fn min_level(self) -> LogLevel {
        match self {
            Self::Trace => LogLevel::Trace,
            Self::Debug => LogLevel::Debug,
            Self::Info => LogLevel::Info,
            Self::Warn => LogLevel::Warn,
            Self::Error => LogLevel::Error,
        }
    }

    pub(crate) fn accepts(self, level: LogLevel) -> bool {
        level >= self.min_level()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverlayPage {
    Settings,
    Plugins,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClosedEventAction {
    Reconnect,
    DeviceLost,
    ConnectFailed,
    UserClose,
}

/// 端口关闭事件如何影响界面。
///
/// `DeviceLost` 只由已经完成打开的 worker 退出产生；不要再用当前视图里端口是否仍
/// 显示为 open 反推，因为状态刷新可能先于事件被界面消费，导致设备失联被误判为首次连接失败。
pub(crate) fn classify_closed_event(reason: &str, auto_reconnect: bool) -> ClosedEventAction {
    match reason {
        "device_lost" if auto_reconnect => ClosedEventAction::Reconnect,
        "device_lost" => ClosedEventAction::DeviceLost,
        "connect_failed" => ClosedEventAction::ConnectFailed,
        _ => ClosedEventAction::UserClose,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SettingsCategory {
    Workspace,
    Appearance,
    Network,
    Data,
    Plugins,
    About,
}

impl SettingsCategory {
    pub(crate) const ALL: [Self; 6] = [
        Self::Workspace,
        Self::Appearance,
        Self::Network,
        Self::Data,
        Self::Plugins,
        Self::About,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Workspace => "工作区",
            Self::Appearance => "外观",
            Self::Network => "网络",
            Self::Data => "数据",
            Self::Plugins => "插件",
            Self::About => "关于",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ResizeTarget {
    Split { id: u64, axis: Axis },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowConfirm {
    ResetLayout,
    RestoreDefaults,
}

pub(crate) struct WindowUiState {
    pub(crate) geometry: Option<WindowGeometry>,
    pub(crate) dirty: bool,
    pub(crate) last_persist: Instant,
    pub(crate) confirm: Option<(WindowConfirm, Instant)>,
    pub(crate) layout_read_only: bool,
    pub(crate) merge_window_slider: SliderHandle,
    pub(crate) mono_font_slider: SliderHandle,
    pub(crate) ui_font_slider: SliderHandle,
}

impl WindowUiState {
    pub(crate) fn new(geometry: Option<WindowGeometry>, layout_read_only: bool) -> Self {
        Self {
            geometry,
            dirty: false,
            last_persist: Instant::now(),
            confirm: None,
            layout_read_only,
            merge_window_slider: SliderHandle::new(),
            mono_font_slider: SliderHandle::new(),
            ui_font_slider: SliderHandle::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_lost_reconnect_does_not_depend_on_stale_transport_view() {
        assert_eq!(
            classify_closed_event("device_lost", true),
            ClosedEventAction::Reconnect
        );
        assert_eq!(
            classify_closed_event("device_lost", false),
            ClosedEventAction::DeviceLost
        );
        assert_eq!(
            classify_closed_event("connect_failed", true),
            ClosedEventAction::ConnectFailed
        );
        assert_eq!(
            classify_closed_event("user_close", true),
            ClosedEventAction::UserClose
        );
    }

    #[test]
    fn variable_list_syncs_append_eviction_and_filter_changes() {
        let list = new_follow_list();
        sync_variable_list(&list, &[], &[1, 2], true);
        assert_eq!(list.item_count(), 2);
        sync_variable_list(&list, &[1, 2], &[1, 2, 3, 4], true);
        assert_eq!(list.item_count(), 4);
        sync_variable_list(&list, &[1, 2, 3, 4], &[2, 3, 4, 5], true);
        assert_eq!(list.item_count(), 4);
        sync_variable_list(&list, &[2, 3, 4, 5], &[3], false);
        assert_eq!(list.item_count(), 1);
        sync_variable_list(&list, &[3], &[], false);
        assert_eq!(list.item_count(), 0);
    }
}
