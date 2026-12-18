//! 基础组件层：按钮、标签、输入框、复选框与面板容器。
//!
//! 视觉语言对齐原硬件调试工作台的信息架构（顶栏 / Dock / 发送器 / 设备抽屉 / 状态栏），
//! 但用 GPUI 自绘实现更精细的层级、状态与过渡。

use gpui::{App, ClickEvent, Div, FontWeight, Stateful, Window, div, prelude::*, px};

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
        .overflow_hidden()
}

pub fn icon_button(
    id: &'static str,
    icon_src: &'static str,
    tooltip_hint: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_color(theme::c(theme::TEXT_MUTED))
        .hover(|style| {
            style
                .bg(theme::c(theme::BG_HOVER))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .active(|style| style.bg(theme::c(theme::BG_SELECTED)))
        .when(tooltip_hint, |el| el.bg(theme::a(0xFFFFFF0A)))
        .on_click(on_click)
        .child(icons::icon(icon_src, 15.0, theme::c(theme::TEXT_SECONDARY)))
}

pub fn primary_button(
    id: &'static str,
    icon_src: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(13.))
        .py(px(7.))
        .rounded(px(7.))
        .cursor_pointer()
        .bg(theme::c(theme::ACCENT))
        .text_color(theme::c(0x0A0C14))
        .font(theme::ui_font(FontWeight::SEMIBOLD))
        .text_size(px(12.))
        .shadow(vec![gpui::BoxShadow::new(
            px(0.),
            px(4.),
            theme::a(0x7C8CFF44).into(),
        )
        .blur_radius(px(12.))])
        .hover(|style| style.bg(theme::c(theme::ACCENT_SOFT)))
        .active(|style| style.bg(theme::c(0x6878F0)))
        .on_click(on_click)
        .child(icons::icon(icon_src, 13.0, theme::c(0x0A0C14)))
        .child(label)
}

pub fn ghost_button(
    id: &'static str,
    icon_src: Option<&'static str>,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .cursor_pointer()
        .border_1()
        .border_color(theme::c(theme::BORDER))
        .bg(theme::c(theme::BG_ELEVATED))
        .text_color(theme::c(theme::TEXT_SECONDARY))
        .font(theme::ui_font(FontWeight::MEDIUM))
        .text_size(px(12.))
        .hover(|style| {
            style
                .bg(theme::c(theme::BG_HOVER))
                .border_color(theme::c(theme::BORDER_STRONG))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .active(|style| style.bg(theme::c(theme::BG_SELECTED)))
        .on_click(on_click)
        .when_some(icon_src, |el, src| {
            el.child(icons::icon(src, 13.0, theme::c(theme::TEXT_SECONDARY)))
        })
        .child(label)
}

/// 无边框文字按钮（工具栏里的「暂停跟随 / 导出 / 清空」）。
pub fn link_button(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(7.))
        .py(px(4.))
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(11.5))
        .text_color(theme::c(theme::TEXT_MUTED))
        .font(theme::ui_font(FontWeight::MEDIUM))
        .hover(|style| {
            style
                .bg(theme::a(0xFFFFFF0A))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .active(|style| style.bg(theme::c(theme::BG_SELECTED)))
        .on_click(on_click)
        .child(label)
}

pub fn chip(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            theme::a(0x7C8CFF4D)
        } else {
            theme::c(theme::BORDER)
        })
        .bg(if active {
            theme::a(0x7C8CFF1F)
        } else {
            theme::c(theme::BG_ELEVATED)
        })
        .text_color(if active {
            theme::c(theme::ACCENT_SOFT)
        } else {
            theme::c(theme::TEXT_MUTED)
        })
        .font(theme::ui_font(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        }))
        .text_size(px(11.))
        .hover(|style| {
            style
                .bg(theme::c(theme::BG_HOVER))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .on_click(on_click)
        .child(label)
}

pub fn tab_button(
    id: &'static str,
    label: &'static str,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(10.))
        .relative()
        .cursor_pointer()
        .font(theme::ui_font(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        }))
        .text_size(px(12.))
        .text_color(if active {
            theme::c(theme::TEXT_PRIMARY)
        } else {
            theme::c(theme::TEXT_MUTED)
        })
        .hover(|style| style.text_color(theme::c(theme::TEXT_PRIMARY)))
        .on_click(on_click)
        .when(active, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom(px(0.))
                    .left(px(10.))
                    .right(px(10.))
                    .h(px(2.))
                    .rounded_full()
                    .bg(theme::c(theme::ACCENT)),
            )
        })
        .child(label)
}

pub fn checkbox(
    id: &'static str,
    label: &'static str,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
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
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(13.))
                .rounded(px(4.))
                .border_1()
                .border_color(if checked {
                    theme::c(theme::ACCENT)
                } else {
                    theme::c(theme::BORDER_STRONG)
                })
                .bg(if checked {
                    theme::c(theme::ACCENT)
                } else {
                    theme::c(theme::BG_INPUT)
                })
                .text_color(theme::c(0x0A0C14))
                .when(checked, |el| {
                    el.child(icons::icon(icons::CHECK, 9.0, theme::c(0x0A0C14)))
                }),
        )
        .child(label)
}

pub fn badge(label: &'static str, fg: u32, bg: u32) -> Div {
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
        .text_size(px(10.))
        .child(label)
}

pub fn mini_button(
    id: &'static str,
    label: &'static str,
    warn: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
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
        .bg(theme::c(0x00000000))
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
                .child(icons::icon(icons::CHEVRON_DOWN, 10.0, theme::c(theme::TEXT_MUTED))),
        )
}

pub fn section_title(label: &'static str) -> Div {
    div()
        .font(theme::ui_font(FontWeight::SEMIBOLD))
        .text_size(px(10.))
        .text_color(theme::c(theme::TEXT_FAINT))
        .child(label)
}
