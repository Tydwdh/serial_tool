//! 扩展表单与专业交互控件：分段选择器、开关、步进器、滑块与带动作空状态。

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnimationExt as _, App, Bounds, ClickEvent, Div, ElementId, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, SharedString, SpringAnimation,
    SpringConfig, Stateful, Window, canvas, div, prelude::*, px, relative,
};

use crate::icons;
use crate::theme;

pub type SliderCallback = Rc<dyn Fn(f32, &mut Window, &mut App)>;

#[derive(Clone, Default)]
pub struct SliderHandle {
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    dragging: Rc<Cell<bool>>,
}

impl SliderHandle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging.get()
    }

    fn value_at(&self, x: Pixels, min: f32, max: f32, step: f32) -> Option<f32> {
        let bounds = self.bounds.get()?;
        let width = bounds.size.width.as_f32();
        if width <= 1.0 {
            return None;
        }
        let fraction = ((x.as_f32() - bounds.origin.x.as_f32()) / width).clamp(0.0, 1.0);
        Some(snap_slider_value(fraction, min, max, step))
    }
}

pub fn snap_slider_value(fraction: f32, min: f32, max: f32, step: f32) -> f32 {
    let lo = min.min(max);
    let hi = min.max(max);
    let fraction = fraction.clamp(0.0, 1.0);
    let raw = lo + (hi - lo) * fraction;
    if step > 0.0 && step.is_finite() {
        let steps = ((raw - lo) / step).round();
        (lo + steps * step).clamp(lo, hi)
    } else {
        raw.clamp(lo, hi)
    }
}

pub fn slider_fraction(value: f32, min: f32, max: f32) -> f32 {
    let span = (max - min).abs();
    if span <= f32::EPSILON {
        0.0
    } else {
        ((value - min.min(max)) / span).clamp(0.0, 1.0)
    }
}

/// 供 `segmented_group` 收集选中状态与布局边界的单个分段项。
pub struct SegmentItem {
    element: Stateful<Div>,
    active: bool,
}

impl SegmentItem {
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.element = self.element.aria_label(label);
        self
    }
}

impl IntoElement for SegmentItem {
    type Element = Stateful<Div>;

    fn into_element(self) -> Self::Element {
        self.element
    }
}

/// 分段选择器容器，包裹若干 `segmented_option` 并用物理弹簧滑块衔接切换。
pub fn segmented_group(
    id: impl Into<ElementId>,
    options: impl IntoIterator<Item = SegmentItem>,
) -> Stateful<Div> {
    let items: Vec<SegmentItem> = options.into_iter().collect();
    let active = items
        .iter()
        .position(|item| item.active)
        .map(|idx| (idx, idx as u64));
    let track = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(theme::a(0xFFFFFF06))
        .border_1()
        .border_color(theme::c(theme::BORDER_SUBTLE));
    crate::sliding::attach_sliding_indicator(
        id,
        track,
        active,
        crate::sliding::SlidingStyle::segmented(),
        items.into_iter().map(IntoElement::into_any_element),
    )
}

/// 分段选择器单选项（高亮背景由外层 `segmented_group` 的滑动胶囊统一承载）。
pub fn segmented_option(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> SegmentItem {
    let label = label.into();
    let aria_label = label.clone();
    let spring = SpringConfig::new(420.0, 31.0, 1.0);
    let target = if active { 1.0 } else { 0.0 };
    let element = div()
        .id(id)
        .role(Role::Button)
        .aria_label(aria_label)
        .flex()
        .items_center()
        .justify_center()
        .px(theme::density_px(9.))
        .py(theme::density_px(3.5))
        .rounded(px(6.))
        .cursor_pointer()
        .border_1()
        .border_color(theme::a(0x00000000))
        .font(theme::ui_font(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        }))
        .text_size(theme::ui_text_px(11.5))
        .when(!active, |el| {
            el.hover(|style| {
                style
                    .bg(theme::c(theme::BG_HOVER))
                    .text_color(theme::c(theme::TEXT_PRIMARY))
            })
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(
            div()
                .relative()
                .with_spring(
                    "seg-label",
                    SpringAnimation::new(spring).to(target).with_epsilon(0.01),
                    |el, progress| {
                        el.text_color(theme::lerp_rgba(
                            theme::c(theme::TEXT_MUTED),
                            theme::c(theme::TEXT_PRIMARY),
                            progress,
                        ))
                    },
                )
                .child(label),
        );
    SegmentItem { element, active }
}

/// 胶囊拨动开关（带弹性滑块与轨道渐变）。
pub fn toggle_switch(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let aria_label = label.clone();
    let target = if checked { 1.0 } else { 0.0 };
    let knob_target = if checked { 16.0 } else { 2.0 };
    let track_spring = SpringConfig::new(360.0, 30.0, 1.0);
    let knob_spring = SpringConfig::new(380.0, 25.0, 1.0);
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(aria_label)
        .aria_toggled(if checked {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .text_size(px(11.5))
        .text_color(theme::c(if checked {
            theme::TEXT_PRIMARY
        } else {
            theme::TEXT_MUTED
        }))
        .hover(|style| style.text_color(theme::c(theme::TEXT_PRIMARY)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(
            div()
                .relative()
                .w(px(32.))
                .h(px(18.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .with_spring(
                    "switch-track",
                    SpringAnimation::new(track_spring)
                        .to(target)
                        .with_epsilon(0.01),
                    |el, progress| {
                        let bg = theme::lerp_rgba(
                            theme::c(theme::BG_INPUT),
                            theme::c(theme::ACCENT),
                            progress,
                        );
                        let border = theme::lerp_rgba(
                            theme::c(theme::BORDER_STRONG),
                            theme::c(theme::ACCENT),
                            progress,
                        );
                        el.bg(bg).border_color(border)
                    },
                )
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(theme::c(0xFFFFFF))
                        .with_spring(
                            "switch-knob",
                            SpringAnimation::new(knob_spring)
                                .to(knob_target)
                                .with_epsilon(0.15),
                            |el, left_px| el.left(px(left_px.clamp(1.0, 17.0))),
                        ),
                ),
        )
        .child(label)
}

/// 一体化数值步进器：`[ − | value | + ]`。
pub fn stepper(
    id_prefix: &str,
    subject: &str,
    value_text: impl Into<SharedString>,
    can_dec: bool,
    can_inc: bool,
    on_dec: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_inc: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let dec = stepper_segment(
        format!("{id_prefix}-dec"),
        "−",
        format!("减小{subject}"),
        can_dec,
        on_dec,
    );
    let inc = stepper_segment(
        format!("{id_prefix}-inc"),
        "+",
        format!("增大{subject}"),
        can_inc,
        on_inc,
    );
    div()
        .flex()
        .items_center()
        .h(px(28.))
        .rounded(px(7.))
        .overflow_hidden()
        .bg(theme::c(theme::BG_INPUT))
        .border_1()
        .border_color(theme::c(theme::BORDER))
        .child(dec)
        .child(div().w(px(1.)).h_full().bg(theme::c(theme::BORDER_SUBTLE)))
        .child(
            div()
                .px(px(10.))
                .font(theme::mono_font(FontWeight::SEMIBOLD))
                .text_size(px(11.5))
                .text_color(theme::c(theme::TEXT_PRIMARY))
                .child(value_text.into()),
        )
        .child(div().w(px(1.)).h_full().bg(theme::c(theme::BORDER_SUBTLE)))
        .child(inc)
}

fn stepper_segment(
    id: String,
    glyph: &'static str,
    aria_label: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(aria_label)
        .flex()
        .items_center()
        .justify_center()
        .w(px(26.))
        .h_full()
        .when(enabled, |el| {
            el.cursor_pointer()
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .hover(|style| {
                    style
                        .bg(theme::c(theme::BG_HOVER))
                        .text_color(theme::c(theme::TEXT_PRIMARY))
                })
                .active(|style| style.bg(theme::c(theme::BG_SELECTED)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(on_click)
        })
        .when(!enabled, |el| el.text_color(theme::c(theme::TEXT_FAINT)))
        .font(theme::mono_font(FontWeight::SEMIBOLD))
        .text_size(px(12.))
        .child(glyph)
}

/// 可点击/拖动的横向滑块。`bounds` 为 `(min, max, step)`。
pub fn slider(
    id: impl Into<ElementId>,
    handle: SliderHandle,
    value: f32,
    bounds: (f32, f32, f32),
    width: Pixels,
    on_change: SliderCallback,
) -> Stateful<Div> {
    let (min, max, step) = bounds;
    let fraction = slider_fraction(value, min, max);
    let bounds_store = handle.bounds.clone();
    let down_handle = handle.clone();
    let move_handle = handle.clone();
    let up_handle = handle.clone();
    let out_handle = handle.clone();
    let on_down = on_change.clone();
    let on_move = on_change.clone();
    let on_up = on_change;
    let dragging = handle.is_dragging();
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .w(width)
        .h(px(24.))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                down_handle.dragging.set(true);
                if let Some(next) = down_handle.value_at(event.position.x, min, max, step) {
                    on_down(next, window, cx);
                }
            },
        )
        .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
            if !move_handle.dragging.get() {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                move_handle.dragging.set(false);
                return;
            }
            if let Some(next) = move_handle.value_at(event.position.x, min, max, step) {
                on_move(next, window, cx);
            }
        })
        .on_mouse_up(
            MouseButton::Left,
            move |event: &MouseUpEvent, window, cx| {
                if up_handle.dragging.get() {
                    if let Some(next) = up_handle.value_at(event.position.x, min, max, step) {
                        on_up(next, window, cx);
                    }
                    up_handle.dragging.set(false);
                }
            },
        )
        .on_mouse_up_out(MouseButton::Left, move |_, _, _| {
            out_handle.dragging.set(false);
        })
        .child(slider_track(bounds_store, fraction, dragging))
}

fn slider_track(
    bounds_store: Rc<Cell<Option<Bounds<Pixels>>>>,
    fraction: f32,
    dragging: bool,
) -> Div {
    let spring = if dragging {
        SpringConfig::new(1100.0, 66.0, 1.0)
    } else {
        SpringConfig::new(420.0, 32.0, 1.0)
    };
    let knob_target = if dragging { 15.0 } else { 12.0 };
    div()
        .relative()
        .flex()
        .items_center()
        .size_full()
        .child(
            canvas(
                move |bounds, _, _| bounds_store.set(Some(bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(5.))
                .rounded_full()
                .bg(theme::c(theme::BG_INPUT))
                .border_1()
                .border_color(theme::c(theme::BORDER_SUBTLE))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(theme::c(theme::ACCENT))
                        .with_spring(
                            "slider-fill",
                            SpringAnimation::new(spring)
                                .to(fraction)
                                .with_epsilon(0.002),
                            |el, progress| el.w(relative(progress.clamp(0.0, 1.0))),
                        ),
                ),
        )
        .child(
            div()
                .absolute()
                .flex()
                .items_center()
                .with_spring(
                    "slider-thumb",
                    SpringAnimation::new(spring)
                        .to(fraction)
                        .with_epsilon(0.002),
                    |el, progress| el.left(relative(progress.clamp(0.0, 1.0))),
                )
                .child(
                    div()
                        .rounded_full()
                        .bg(theme::c(0xFFFFFF))
                        .border_2()
                        .border_color(theme::c(theme::ACCENT))
                        .with_spring(
                            "slider-knob-size",
                            SpringAnimation::new(SpringConfig::new(420.0, 28.0, 1.0))
                                .to(knob_target)
                                .with_epsilon(0.1),
                            |el, size| {
                                let clamped = size.clamp(10.0, 18.0);
                                el.ml(px(-clamped / 2.0)).size(px(clamped))
                            },
                        ),
                ),
        )
}

/// 带柔和光环与可选操作按钮的空状态卡片。
pub fn empty_state_with_action(
    icon_src: &'static str,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    action: Option<Stateful<Div>>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .min_h(px(140.))
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(54.))
                .rounded(px(18.))
                .bg(theme::accent_with_alpha(0.08))
                .border_1()
                .border_color(theme::accent_with_alpha(0.20))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(38.))
                        .rounded(px(12.))
                        .bg(theme::c(theme::BG_ELEVATED))
                        .border_1()
                        .border_color(theme::c(theme::BORDER_SUBTLE))
                        .child(icons::icon(icon_src, 18.0, theme::c(theme::TEXT_MUTED))),
                ),
        )
        .child(
            div()
                .font(theme::ui_font(FontWeight::SEMIBOLD))
                .text_size(px(12.5))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme::c(theme::TEXT_FAINT))
                .child(hint.into()),
        )
        .when_some(action, |el, button| {
            el.child(div().pt(px(4.)).child(button))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_slider_value_clamps_and_aligns_to_step() {
        assert_eq!(snap_slider_value(-0.5, 10.0, 24.0, 1.0), 10.0);
        assert_eq!(snap_slider_value(1.5, 10.0, 24.0, 1.0), 24.0);
        assert!((snap_slider_value(0.5, 0.0, 100.0, 5.0) - 50.0).abs() < 1e-4);
        assert!((snap_slider_value(0.23, 0.0, 100.0, 5.0) - 25.0).abs() < 1e-4);
        assert!((slider_fraction(17.0, 10.0, 24.0) - 0.5).abs() < 1e-4);
    }
}
