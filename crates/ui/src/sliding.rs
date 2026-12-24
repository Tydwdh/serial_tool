//! 可变宽度选项组的物理弹簧滑动指示器。

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, BorderStyle, Bounds, BoxShadow, Div, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement as _, LayoutId, ParentElement, Refineable as _, Rgba,
    SpringConfig, SpringState, Stateful, Style, StyleRefinement, Styled, Window, point, px, size,
};

use crate::theme;

const SPRING_STIFFNESS: f32 = 420.0;
const SPRING_DAMPING: f32 = 31.0;
const SETTLE_EPSILON: f32 = 0.2;
const MAX_STEP_SECS: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlidingRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SlidingTarget {
    key: u64,
    rect: SlidingRect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlidingStyle {
    pub fill: Rgba,
    pub border: Rgba,
    pub border_width: f32,
    pub corner_radius: f32,
    pub underline_height: Option<f32>,
    pub underline_inset: f32,
    pub underline_color: Rgba,
    pub underline_glow: Option<Rgba>,
}

impl SlidingStyle {
    pub fn segmented() -> Self {
        Self {
            fill: theme::accent_with_alpha(0.16),
            border: theme::accent_with_alpha(0.42),
            border_width: 1.0,
            corner_radius: 6.0,
            underline_height: None,
            underline_inset: 0.0,
            underline_color: theme::a(0x00000000),
            underline_glow: None,
        }
    }

    pub fn dock_tab() -> Self {
        Self {
            fill: theme::accent_with_alpha(0.12),
            border: theme::a(0x00000000),
            border_width: 0.0,
            corner_radius: 7.0,
            underline_height: Some(2.5),
            underline_inset: 6.0,
            underline_color: theme::c(theme::ACCENT),
            underline_glow: Some(theme::accent_with_alpha(0.45)),
        }
    }

    pub fn nav_pill() -> Self {
        Self {
            fill: theme::c(theme::BG_SELECTED),
            border: theme::a(0x00000000),
            border_width: 0.0,
            corner_radius: 7.0,
            underline_height: None,
            underline_inset: 0.0,
            underline_color: theme::a(0x00000000),
            underline_glow: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SlidingState {
    key: u64,
    x: SpringState,
    y: SpringState,
    w: SpringState,
    h: SpringState,
    settled: bool,
    updated_at: Instant,
}

impl SlidingState {
    fn at(key: u64, rect: SlidingRect, now: Instant) -> Self {
        Self {
            key,
            x: SpringState {
                position: rect.x,
                velocity: 0.0,
            },
            y: SpringState {
                position: rect.y,
                velocity: 0.0,
            },
            w: SpringState {
                position: rect.w,
                velocity: 0.0,
            },
            h: SpringState {
                position: rect.h,
                velocity: 0.0,
            },
            settled: true,
            updated_at: now,
        }
    }

    fn current(&self) -> SlidingRect {
        SlidingRect {
            x: self.x.position,
            y: self.y.position,
            w: self.w.position.max(1.0),
            h: self.h.position.max(1.0),
        }
    }

    fn advance(
        prev: Option<Self>,
        target: SlidingTarget,
        now: Instant,
        reduce_motion: bool,
        config: SpringConfig,
    ) -> (SlidingRect, Self) {
        let Some(mut state) = prev else {
            return (target.rect, Self::at(target.key, target.rect, now));
        };
        if reduce_motion || (state.key == target.key && state.settled) {
            return (target.rect, Self::at(target.key, target.rect, now));
        }
        let dt = now
            .saturating_duration_since(state.updated_at)
            .as_secs_f32()
            .clamp(0.0, MAX_STEP_SECS);
        state.key = target.key;
        state.updated_at = now;
        let sx = step_axis(config, &mut state.x, target.rect.x, dt);
        let sy = step_axis(config, &mut state.y, target.rect.y, dt);
        let sw = step_axis(config, &mut state.w, target.rect.w, dt);
        let sh = step_axis(config, &mut state.h, target.rect.h, dt);
        state.settled = sx && sy && sw && sh;
        (state.current(), state)
    }
}

fn step_axis(config: SpringConfig, state: &mut SpringState, target: f32, dt: f32) -> bool {
    *state = config.step(*state, target, dt);
    let settled = config.is_settled(*state, target, SETTLE_EPSILON);
    if settled {
        *state = SpringState {
            position: target,
            velocity: 0.0,
        };
    }
    settled
}

struct SlidingThumbElement {
    target_slot: Rc<Cell<Option<SlidingTarget>>>,
    style: SlidingStyle,
    layout_style: StyleRefinement,
}

impl Styled for SlidingThumbElement {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.layout_style
    }
}

impl Element for SlidingThumbElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("sliding-thumb".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.layout_style);
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: gpui::Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Some(target), Some(global_id)) = (self.target_slot.get(), global_id) else {
            return;
        };
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let config = SpringConfig::new(SPRING_STIFFNESS, SPRING_DAMPING, 1.0);
        let (rect, settled) = window.with_element_state(global_id, |prev, _| {
            let (rect, next) = SlidingState::advance(prev, target, now, reduce_motion, config);
            let done = next.settled;
            ((rect, done), next)
        });
        paint_sliding_quad(window, bounds, rect, self.style);
        if !settled {
            window.request_animation_frame();
        }
    }
}

fn paint_sliding_quad(
    window: &mut Window,
    origin_bounds: Bounds<gpui::Pixels>,
    rect: SlidingRect,
    style: SlidingStyle,
) {
    let pill = Bounds {
        origin: point(
            origin_bounds.origin.x + px(rect.x),
            origin_bounds.origin.y + px(rect.y),
        ),
        size: size(px(rect.w), px(rect.h)),
    };
    if style.fill.a > 0.0 || (style.border.a > 0.0 && style.border_width > 0.0) {
        window.paint_quad(gpui::quad(
            pill,
            px(style.corner_radius),
            style.fill,
            px(style.border_width),
            style.border,
            BorderStyle::Solid,
        ));
    }
    if let Some(bar_h) = style.underline_height {
        let inset = style.underline_inset.min((rect.w - 2.0).max(0.0) * 0.5);
        let bar = Bounds {
            origin: point(
                pill.origin.x + px(inset),
                pill.origin.y + px((rect.h - bar_h).max(0.0)),
            ),
            size: size(px((rect.w - inset * 2.0).max(2.0)), px(bar_h)),
        };
        if let Some(glow) = style.underline_glow {
            window.paint_drop_shadows(
                bar,
                px(bar_h * 0.5).into(),
                &[BoxShadow::new(px(0.), px(0.), glow.into()).blur_radius(px(6.))],
            );
        }
        window.paint_quad(gpui::fill(bar, style.underline_color).corner_radii(px(bar_h * 0.5)));
    }
}

/// 为包含若干选项的容器挂载物理滑动指示器。
pub fn attach_sliding_indicator(
    id: impl Into<ElementId>,
    container: Div,
    active: Option<(usize, u64)>,
    style: SlidingStyle,
    children: impl IntoIterator<Item = AnyElement>,
) -> Stateful<Div> {
    let target_slot: Rc<Cell<Option<SlidingTarget>>> = Rc::new(Cell::new(None));
    let capture_slot = target_slot.clone();
    let thumb = SlidingThumbElement {
        target_slot,
        style,
        layout_style: StyleRefinement::default(),
    }
    .absolute()
    .inset_0();
    container
        .on_children_prepainted(move |bounds, _, _| {
            let Some((idx, key)) = active else {
                capture_slot.set(None);
                return;
            };
            let Some(track) = bounds.first().copied() else {
                return;
            };
            let Some(item) = bounds.get(1 + idx).copied() else {
                return;
            };
            if item.size.width <= px(0.5) || item.size.height <= px(0.5) {
                return;
            }
            capture_slot.set(Some(SlidingTarget {
                key,
                rect: SlidingRect {
                    x: (item.origin.x - track.origin.x).as_f32(),
                    y: (item.origin.y - track.origin.y).as_f32(),
                    w: item.size.width.as_f32(),
                    h: item.size.height.as_f32(),
                },
            }));
        })
        .id(id)
        .child(thumb)
        .children(children)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn sliding_state_mounts_settled_and_interpolates_on_switch() {
        let t0 = Instant::now();
        let config = SpringConfig::new(SPRING_STIFFNESS, SPRING_DAMPING, 1.0);
        let first = SlidingTarget {
            key: 0,
            rect: SlidingRect {
                x: 2.0,
                y: 2.0,
                w: 44.0,
                h: 24.0,
            },
        };
        let (rect0, state0) = SlidingState::advance(None, first, t0, false, config);
        assert_eq!(rect0, first.rect);
        assert!(state0.settled);

        let second = SlidingTarget {
            key: 2,
            rect: SlidingRect {
                x: 92.0,
                y: 2.0,
                w: 36.0,
                h: 24.0,
            },
        };
        let (rect1, state1) = SlidingState::advance(
            Some(state0),
            second,
            t0 + Duration::from_millis(16),
            false,
            config,
        );
        assert!(!state1.settled);
        assert!(rect1.x > 2.0 && rect1.x < 92.0);
        assert!(rect1.w < 44.0 && rect1.w >= 36.0);
    }

    #[test]
    fn reduce_motion_and_stationary_resize_snap_immediately() {
        let t0 = Instant::now();
        let config = SpringConfig::new(SPRING_STIFFNESS, SPRING_DAMPING, 1.0);
        let first = SlidingTarget {
            key: 1,
            rect: SlidingRect {
                x: 10.0,
                y: 2.0,
                w: 40.0,
                h: 24.0,
            },
        };
        let (_, settled) = SlidingState::advance(None, first, t0, false, config);
        let resized = SlidingTarget {
            key: 1,
            rect: SlidingRect {
                x: 14.0,
                y: 2.0,
                w: 48.0,
                h: 26.0,
            },
        };
        let (snapped, next) = SlidingState::advance(
            Some(settled),
            resized,
            t0 + Duration::from_millis(16),
            false,
            config,
        );
        assert_eq!(snapped, resized.rect);
        assert!(next.settled);

        let target_b = SlidingTarget {
            key: 3,
            rect: SlidingRect {
                x: 100.0,
                y: 2.0,
                w: 50.0,
                h: 26.0,
            },
        };
        let (reduced, reduced_state) = SlidingState::advance(
            Some(next),
            target_b,
            t0 + Duration::from_millis(32),
            true,
            config,
        );
        assert_eq!(reduced, target_b.rect);
        assert!(reduced_state.settled);
    }
}
