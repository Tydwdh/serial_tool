//! 统一精细滚动条原语：几何计算、搜索命中刻度分桶与悬停加宽轨道。

use gpui::{Div, ElementId, Pixels, SharedString, Stateful, Styled, div, prelude::*, px};
use tool_ui::theme;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScrollbarGeometry {
    pub(crate) track_height: f32,
    pub(crate) thumb_top: f32,
    pub(crate) thumb_height: f32,
}

pub(crate) fn compute_scrollbar_geometry(
    viewport: f32,
    total: f32,
    offset: f32,
    min_thumb: f32,
    padding: f32,
) -> Option<ScrollbarGeometry> {
    if viewport <= 0.0 || total <= viewport + 0.5 {
        return None;
    }
    let max = (total - viewport).max(1e-3);
    let track_height = (viewport - padding * 2.0).max(1.0);
    let thumb_height =
        (track_height * viewport / total).clamp(min_thumb.min(track_height), track_height);
    let ratio = (offset / max).clamp(0.0, 1.0);
    let thumb_top =
        ((track_height - thumb_height) * ratio).clamp(0.0, (track_height - thumb_height).max(0.0));
    Some(ScrollbarGeometry {
        track_height,
        thumb_top,
        thumb_height,
    })
}

pub(crate) fn scrollable_offset_from_y(
    pointer_y: Pixels,
    list_top: f32,
    list_height: f32,
    max_offset: f32,
    padding: f32,
) -> f32 {
    let top = list_top + padding;
    let track = (list_height - padding * 2.0).max(1.0);
    let ratio = ((pointer_y.as_f32() - top) / track).clamp(0.0, 1.0);
    ratio * max_offset.max(0.0)
}

/// 将全量列表里的匹配索引量化到有限数量的垂直刻度，避免渲染上万 DOM 节点。
pub(crate) fn bucket_marker_fractions(
    total: usize,
    matches: impl Iterator<Item = usize>,
    max_buckets: usize,
) -> Vec<f32> {
    if total == 0 || max_buckets == 0 {
        return Vec::new();
    }
    let buckets = max_buckets.min(total);
    let mut occupied = vec![false; buckets];
    let last = total.saturating_sub(1).max(1) as f32;
    for index in matches {
        if index >= total {
            continue;
        }
        let ratio = if total == 1 { 0.5 } else { index as f32 / last };
        let slot = ((ratio * (buckets.saturating_sub(1) as f32)).round() as usize)
            .min(buckets.saturating_sub(1));
        occupied[slot] = true;
    }
    occupied
        .into_iter()
        .enumerate()
        .filter(|&(_, active)| active)
        .map(|(slot, _)| {
            if buckets <= 1 {
                0.5
            } else {
                slot as f32 / (buckets - 1) as f32
            }
        })
        .collect()
}

pub(crate) fn fine_scrollbar_shell(
    id: impl Into<ElementId>,
    group_name: &'static str,
    padding: f32,
    geometry: ScrollbarGeometry,
    following_tail: bool,
    dragging: bool,
    markers: &[f32],
) -> Stateful<Div> {
    let thumb_alpha = if dragging {
        0.78
    } else if following_tail {
        0.26
    } else {
        0.56
    };
    let group: SharedString = group_name.into();
    let max_marker_top = (geometry.track_height - 2.0).max(0.0);
    div()
        .id(id)
        .group(group.clone())
        .absolute()
        .top(px(padding))
        .bottom(px(padding))
        .right(px(0.))
        .w(px(12.))
        .cursor_pointer()
        .rounded(px(4.))
        .hover(|style| style.bg(theme::accent_with_alpha(0.07)))
        .when(dragging, |el| el.bg(theme::accent_with_alpha(0.09)))
        .children(markers.iter().map(|fraction| {
            let y = (geometry.track_height * fraction).clamp(0.0, max_marker_top);
            div()
                .absolute()
                .right(px(2.))
                .top(px(y))
                .w(px(5.))
                .h(px(2.))
                .rounded_full()
                .bg(theme::a(0xFF9F0ACC))
        }))
        .child(
            div()
                .absolute()
                .top(px(geometry.thumb_top))
                .right(px(2.5))
                .w(px(if dragging { 7. } else { 4. }))
                .group_hover(group, |style| {
                    style.w(px(7.)).bg(theme::accent_with_alpha(0.72))
                })
                .h(px(geometry.thumb_height))
                .rounded_full()
                .bg(theme::accent_with_alpha(thumb_alpha)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_geometry_returns_none_when_content_fits_viewport() {
        assert!(compute_scrollbar_geometry(400.0, 400.0, 0.0, 24.0, 4.0).is_none());
        assert!(compute_scrollbar_geometry(0.0, 800.0, 0.0, 24.0, 4.0).is_none());
    }

    #[test]
    fn scrollbar_geometry_tracks_min_thumb_and_bottom_edge() {
        let geom = compute_scrollbar_geometry(200.0, 2000.0, 1800.0, 24.0, 4.0).unwrap();
        assert_eq!(geom.track_height, 192.0);
        assert_eq!(geom.thumb_height, 24.0);
        assert!((geom.thumb_top - (192.0 - 24.0)).abs() < 0.01);
    }

    #[test]
    fn marker_buckets_deduplicate_dense_matches() {
        let markers = bucket_marker_fractions(1000, [0, 1, 2, 500, 999].into_iter(), 20);
        assert_eq!(markers.len(), 3);
        assert_eq!(markers[0], 0.0);
        assert_eq!(markers[2], 1.0);
    }
}
