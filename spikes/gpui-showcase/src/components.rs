//! 基础组件层：按钮、标签、输入框、复选框与面板容器。
//!
//! 视觉语言对齐原硬件调试工作台的信息架构（顶栏 / Dock / 发送器 / 设备抽屉 / 状态栏），
//! 但用 GPUI 自绘实现更精细的层级、状态与过渡。

use gpui::{
    App, Bounds, ClickEvent, Div, FontWeight, PathBuilder, Rgba, Stateful, Window, canvas, div,
    fill, linear_color_stop, linear_gradient, point, prelude::*, px, quad, size, transparent_black,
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
        .shadow(vec![
            gpui::BoxShadow::new(px(0.), px(4.), theme::a(0x7C8CFF44).into()).blur_radius(px(12.)),
        ])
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

/// 实时波形：网格 + 渐变面积 + 两条叠加曲线，全部由 canvas 自绘。
///
/// `phase` 每帧变化即可获得 60Hz 动画；只绘制当前尺寸下的采样点，
/// 不分配中间顶点缓冲。
pub fn waveform(phase: f32, accent: Rgba, secondary: Rgba) -> impl IntoElement {
    canvas(
        move |bounds, _, _| bounds,
        move |bounds, _, window, _| {
            let accent: gpui::Hsla = accent.into();
            let secondary: gpui::Hsla = secondary.into();
            let x0 = bounds.origin.x;
            let y0 = bounds.origin.y;
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            let pad_top = 8.0;
            let pad_bottom = 8.0;
            let plot_h = (h - pad_top - pad_bottom).max(1.0);
            let base_y = h - pad_bottom;

            for i in 0..=4 {
                let y = y0.as_f32() + pad_top + plot_h * i as f32 / 4.0;
                window.paint_quad(fill(
                    Bounds {
                        origin: point(px(x0.as_f32()), px(y)),
                        size: size(bounds.size.width, px(1.)),
                    },
                    theme::a(0xFFFFFF0A),
                ));
            }
            for i in 1..8 {
                let x = x0.as_f32() + w * i as f32 / 8.0;
                window.paint_quad(fill(
                    Bounds {
                        origin: point(px(x), px(y0.as_f32() + pad_top)),
                        size: size(px(1.), px(plot_h)),
                    },
                    theme::a(0xFFFFFF08),
                ));
            }

            let samples = 140usize;
            let sample_at = |i: usize, channel: f32| -> f32 {
                let t = i as f32 / (samples - 1) as f32;
                let envelope = 0.55 + 0.45 * (t * std::f32::consts::PI).sin();
                let v = if channel < 0.5 {
                    (t * 16.0 + phase).sin() * 0.42
                        + (t * 33.0 + phase * 1.7).sin() * 0.18
                        + (t * 6.0 + phase * 0.4).cos() * 0.16
                } else {
                    (t * 24.0 + phase * 1.3).sin() * 0.24 + (t * 49.0 + phase * 0.6).cos() * 0.10
                };
                (v * envelope * 0.5 + 0.5).clamp(0.08, 0.92)
            };

            let mut area = PathBuilder::fill();
            area.move_to(point(px(x0.as_f32()), px(y0.as_f32() + base_y)));
            for i in 0..=samples {
                let x = x0.as_f32() + w * i as f32 / samples as f32;
                let y = y0.as_f32() + pad_top + (1.0 - sample_at(i, 0.0)) * plot_h;
                area.line_to(point(px(x), px(y)));
            }
            area.line_to(point(px(x0.as_f32() + w), px(y0.as_f32() + base_y)));
            area.close();
            if let Ok(path) = area.build() {
                window.paint_path(
                    path,
                    linear_gradient(
                        180.,
                        linear_color_stop(accent.opacity(0.30), 0.0),
                        linear_color_stop(accent.opacity(0.0), 1.0),
                    ),
                );
            }

            for (width, color) in [(px(6.), accent.opacity(0.16)), (px(2.), accent)] {
                let mut line = PathBuilder::stroke(width);
                for i in 0..=samples {
                    let x = x0.as_f32() + w * i as f32 / samples as f32;
                    let y = y0.as_f32() + pad_top + (1.0 - sample_at(i, 0.0)) * plot_h;
                    if i == 0 {
                        line.move_to(point(px(x), px(y)));
                    } else {
                        line.line_to(point(px(x), px(y)));
                    }
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, color);
                }
            }

            let mut line = PathBuilder::stroke(px(1.4));
            for i in 0..=samples {
                let x = x0.as_f32() + w * i as f32 / samples as f32;
                let y = y0.as_f32() + pad_top + (1.0 - sample_at(i, 1.0)) * plot_h;
                if i == 0 {
                    line.move_to(point(px(x), px(y)));
                } else {
                    line.line_to(point(px(x), px(y)));
                }
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, secondary.opacity(0.85));
            }

            let last_y = y0.as_f32() + pad_top + (1.0 - sample_at(samples, 0.0)) * plot_h;
            window.paint_quad(quad(
                Bounds {
                    origin: point(px(x0.as_f32() + w - 4.0), px(last_y - 4.0)),
                    size: size(px(8.), px(8.)),
                },
                px(4.),
                accent,
                px(0.),
                transparent_black(),
                Default::default(),
            ));
        },
    )
    .size_full()
}
