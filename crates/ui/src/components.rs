//! 基础组件层：按钮、标签、输入框、复选框与面板容器。
//!
//! 视觉语言对齐原硬件调试工作台的信息架构（顶栏 / Dock / 发送器 / 设备抽屉 / 状态栏），
//! 但用 GPUI 自绘实现更精细的层级、状态与过渡。

use gpui::{
    AnimationExt as _, App, ClickEvent, Div, FontWeight, MouseButton, Pixels, Role, SharedString,
    SpringAnimation, SpringConfig, Stateful, Toggled, Window, div, prelude::*, px,
};

use crate::icons;
use crate::theme;

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .bg(theme::c(theme::BG_PANEL))
        .border_1()
        .border_color(theme::c(theme::BORDER_SUBTLE))
        .rounded(px(theme::RADIUS_MD))
        .shadow(vec![theme::card_shadow()])
        .overflow_hidden()
}

/// 面板空状态 / 无匹配状态：克制的居中图标、标题与提示。
pub fn empty_state(
    icon_src: &'static str,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .min_h(px(120.))
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(42.))
                .rounded(px(13.))
                .bg(theme::c(theme::BG_ELEVATED))
                .border_1()
                .border_color(theme::c(theme::BORDER_SUBTLE))
                .child(icons::icon(icon_src, 19.0, theme::c(theme::TEXT_FAINT))),
        )
        .child(
            div()
                .font(theme::ui_font(FontWeight::SEMIBOLD))
                .text_size(theme::ui_text_px(12.5))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(title.into()),
        )
        .child(
            div()
                .text_size(theme::ui_text_px(11.5))
                .text_color(theme::c(theme::TEXT_FAINT))
                .child(hint.into()),
        )
}

pub fn icon_button(
    id: impl Into<gpui::ElementId>,
    icon_src: &'static str,
    tooltip_hint: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(theme::c(theme::TEXT_MUTED))
        .hover(|style| {
            style
                .bg(theme::c(theme::BG_HOVER))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .active(|style| style.bg(theme::c(theme::BG_SELECTED)))
        .when(tooltip_hint, |el| el.bg(theme::a(0xFFFFFF0A)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(icons::icon(icon_src, 15.0, theme::c(theme::TEXT_SECONDARY)))
}

pub fn primary_button(
    id: impl Into<gpui::ElementId>,
    icon_src: &'static str,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let a11y_label = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(a11y_label)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(theme::density_px(13.))
        .py(theme::density_px(7.))
        .rounded(px(8.))
        .cursor_pointer()
        .bg(theme::c(theme::ACCENT))
        .text_color(theme::c(0xFFFFFF))
        .font(theme::ui_font(FontWeight::SEMIBOLD))
        .text_size(theme::ui_text_px(12.5))
        .hover(|style| style.bg(theme::c(theme::ACCENT_SOFT)))
        .active(|style| style.bg(theme::c(theme::ACCENT_DEEP)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(icons::icon(icon_src, 13.0, theme::c(0xFFFFFF)))
        .child(label)
}

pub fn ghost_button(
    id: impl Into<gpui::ElementId>,
    icon_src: Option<&'static str>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let a11y_label = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(a11y_label)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(theme::density_px(12.))
        .py(theme::density_px(7.))
        .rounded(px(8.))
        .cursor_pointer()
        .bg(theme::c(theme::BG_ELEVATED))
        .text_color(theme::c(theme::TEXT_PRIMARY))
        .font(theme::ui_font(FontWeight::MEDIUM))
        .text_size(theme::ui_text_px(12.))
        .hover(|style| {
            style
                .bg(theme::c(theme::BG_HOVER))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .active(|style| style.bg(theme::c(theme::BG_SELECTED)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .when_some(icon_src, |el, src| {
            el.child(icons::icon(src, 13.0, theme::c(theme::TEXT_SECONDARY)))
        })
        .child(label)
}

/// 无边框文字按钮（工具栏里的「暂停跟随 / 导出 / 清空」）。
pub fn link_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let a11y_label = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(a11y_label)
        .px(px(8.))
        .py(px(5.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(theme::c(theme::ACCENT))
        .font(theme::ui_font(FontWeight::MEDIUM))
        .hover(|style| {
            style
                .bg(theme::accent_with_alpha(0.12))
                .text_color(theme::c(theme::ACCENT_SOFT))
        })
        .active(|style| style.bg(theme::accent_with_alpha(0.22)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(label)
}

pub fn chip(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let a11y_label = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(a11y_label)
        .flex()
        .items_center()
        .justify_center()
        .px(theme::density_px(9.))
        .py(theme::density_px(4.))
        .rounded(px(7.))
        .cursor_pointer()
        .bg(if active {
            theme::c(theme::BG_SELECTED)
        } else {
            theme::a(0xFFFFFF0A)
        })
        .text_color(if active {
            theme::c(theme::TEXT_PRIMARY)
        } else {
            theme::c(theme::TEXT_SECONDARY)
        })
        .font(theme::ui_font(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        }))
        .text_size(theme::ui_text_px(11.5))
        .hover(move |style| {
            style
                .bg(theme::c(if active {
                    theme::BG_SELECTED
                } else {
                    theme::BG_HOVER
                }))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(label)
}

pub fn checkbox(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let a11y_label = label.clone();
    let target = if checked { 1.0 } else { 0.0 };
    let spring = SpringConfig::new(420.0, 32.0, 1.0);
    div()
        .id(id)
        .role(Role::Switch)
        .aria_label(a11y_label)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(11.))
        .text_color(theme::c(if checked {
            theme::TEXT_SECONDARY
        } else {
            theme::TEXT_MUTED
        }))
        .hover(|style| style.text_color(theme::c(theme::TEXT_PRIMARY)))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(14.))
                .rounded(px(4.))
                .border_1()
                .text_color(theme::c(0xFFFFFF))
                .with_spring(
                    "checkbox-box",
                    SpringAnimation::new(spring).to(target).with_epsilon(0.01),
                    |el, p| {
                        el.bg(theme::lerp_rgba(
                            theme::c(theme::BG_INPUT),
                            theme::c(theme::ACCENT),
                            p,
                        ))
                        .border_color(theme::lerp_rgba(
                            theme::c(theme::BORDER_STRONG),
                            theme::c(theme::ACCENT),
                            p,
                        ))
                    },
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .with_spring(
                            "checkbox-check",
                            SpringAnimation::new(spring).to(target).with_epsilon(0.01),
                            |el, p| el.opacity(p.clamp(0.0, 1.0)),
                        )
                        .child(icons::icon(icons::CHECK, 9.0, theme::c(0xFFFFFF))),
                ),
        )
        .child(label)
}

pub fn badge(label: &'static str, fg: u32, bg: u32) -> Div {
    badge_sized(label, fg, bg, px(10.))
}

pub fn badge_sized(label: &'static str, fg: u32, bg: u32, text_size: Pixels) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(5.))
        .bg(theme::a(bg))
        .text_color(theme::c(fg))
        .font(theme::mono_font(FontWeight::SEMIBOLD))
        .text_size(text_size)
        .child(label)
}

pub fn mini_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    warn: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let a11y_label = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(a11y_label)
        .px(px(7.))
        .py(px(3.))
        .rounded(px(5.))
        .cursor_pointer()
        .border_1()
        .border_color(if warn {
            theme::a(0xF6C4534D)
        } else {
            theme::c(theme::BORDER)
        })
        .bg(theme::a(0x00000000))
        .text_color(theme::c(if warn {
            theme::AMBER
        } else {
            theme::TEXT_MUTED
        }))
        .font(theme::ui_font(FontWeight::MEDIUM))
        .text_size(px(10.))
        .hover(|style| {
            style
                .bg(theme::c(theme::BG_HOVER))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(on_click)
        .child(label)
}

pub fn field(label: &'static str, value: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(theme::c(theme::TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(9.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(theme::c(theme::BG_INPUT))
                .border_1()
                .border_color(theme::c(theme::BORDER))
                .font(theme::mono_font(FontWeight::MEDIUM))
                .text_size(px(11.5))
                .text_color(theme::c(theme::TEXT_PRIMARY))
                .child(value)
                .child(icons::icon(
                    icons::CHEVRON_DOWN,
                    10.0,
                    theme::c(theme::TEXT_MUTED),
                )),
        )
}

pub fn section_title(label: &'static str) -> Div {
    div()
        .font(theme::ui_font(FontWeight::SEMIBOLD))
        .text_size(px(10.))
        .text_color(theme::c(theme::TEXT_FAINT))
        .child(label)
}
