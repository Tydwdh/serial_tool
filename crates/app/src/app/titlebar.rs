use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, ParentElement,
    Role, Stateful, Styled, Window, WindowBackgroundAppearance, div, prelude::*, px,
};
use tool_ui::icons::{self, icon};
use tool_ui::theme::{
    ACCENT_SOFT, ACCENT_SOFT_BG, AMBER, AMBER_SOFT_BG, BG_HOVER, BORDER_SUBTLE, CYAN, CYAN_SOFT_BG,
    GREEN, GREEN_SOFT_BG, PINK, PURPLE, PURPLE_SOFT_BG, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

use crate::app::helpers::pulse_dot;
#[cfg(target_os = "windows")]
use crate::app::window_chrome;
use crate::config::WindowMaterial;
use crate::{CUSTOM_TITLEBAR_HEIGHT, WorkbenchApp};

#[derive(Clone, Copy)]
enum WindowButtonAction {
    Minimize,
    Maximize { restore: bool },
    Close,
}

pub(crate) fn resolve_window_appearance(
    material: WindowMaterial,
    is_dark: bool,
    is_windows: bool,
) -> (WindowBackgroundAppearance, bool) {
    match material {
        WindowMaterial::Solid => (WindowBackgroundAppearance::Opaque, false),
        WindowMaterial::Mica if is_windows && is_dark => {
            (WindowBackgroundAppearance::MicaBackdrop, true)
        }
        WindowMaterial::Mica => (WindowBackgroundAppearance::Opaque, false),
    }
}

pub(crate) fn should_render_custom_titlebar(
    is_windows: bool,
    linux_client_decorated: bool,
) -> bool {
    is_windows || linux_client_decorated
}

pub(crate) fn custom_titlebar_visible(window: &Window) -> bool {
    should_render_custom_titlebar(
        cfg!(target_os = "windows"),
        cfg!(target_os = "linux")
            && matches!(
                window.window_decorations(),
                gpui::Decorations::Client { .. }
            ),
    )
}

pub(crate) fn effective_titlebar_height(window: &Window) -> f32 {
    if custom_titlebar_visible(window) {
        CUSTOM_TITLEBAR_HEIGHT
    } else {
        0.0
    }
}

pub(crate) fn format_window_title(slot: Option<u32>) -> String {
    match slot {
        Some(slot) => format!("[#{slot}] 硬件调试工作台"),
        None => "硬件调试工作台".to_string(),
    }
}

pub(crate) fn instance_slot_palette(slot: u32) -> (u32, u32) {
    match slot.saturating_sub(1) % 6 {
        0 => (ACCENT_SOFT, ACCENT_SOFT_BG),
        1 => (CYAN, CYAN_SOFT_BG),
        2 => (GREEN, GREEN_SOFT_BG),
        3 => (AMBER, AMBER_SOFT_BG),
        4 => (PURPLE, PURPLE_SOFT_BG),
        _ => (PINK, 0xFF37_5F1F),
    }
}

fn toggle_window_maximize(window: &Window, maximized: bool) {
    #[cfg(target_os = "windows")]
    if maximized {
        window_chrome::restore_maximized_window();
    } else {
        window.zoom_window();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = maximized;
        window.zoom_window();
    }
}

impl WorkbenchApp {
    pub(crate) fn window_translucent(&self) -> bool {
        resolve_window_appearance(
            self.settings.window_material,
            tool_ui::theme::active_theme_is_dark(),
            cfg!(target_os = "windows"),
        )
        .1
    }

    pub(crate) fn apply_window_material(&self, window: &Window) {
        let (appearance, _) = resolve_window_appearance(
            self.settings.window_material,
            tool_ui::theme::active_theme_is_dark(),
            cfg!(target_os = "windows"),
        );
        window.set_background_appearance(appearance);
    }

    pub(crate) fn window_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if !custom_titlebar_visible(window) {
            return div().into_any_element();
        }
        let maximized = window.is_maximized();
        let active = window.is_window_active();
        let translucent = self.window_translucent();
        div()
            .flex()
            .items_center()
            .h(px(CUSTOM_TITLEBAR_HEIGHT))
            .flex_shrink_0()
            .bg(tool_ui::theme::titlebar_bg(translucent))
            .border_t_1()
            .border_color(if active {
                tool_ui::theme::a(0xFFFFFF14)
            } else {
                tool_ui::theme::c(BORDER_SUBTLE)
            })
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.titlebar_drag_area(active, cx))
            .child(self.window_control_button(WindowButtonAction::Minimize, active, cx))
            .child(self.window_control_button(
                WindowButtonAction::Maximize { restore: maximized },
                active,
                cx,
            ))
            .child(self.window_control_button(WindowButtonAction::Close, active, cx))
            .into_any_element()
    }

    fn titlebar_drag_area(&self, active: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let slot_badge = self.titlebar_slot_badge();
        let conn_chip = self.titlebar_connection_chip(cx);
        div()
            .id("window-titlebar-drag")
            .flex()
            .items_center()
            .gap(px(8.))
            .h_full()
            .flex_1()
            .min_w(px(0.))
            .pl(px(12.))
            .pr(px(8.))
            .window_control_area(gpui::WindowControlArea::Drag)
            .on_click(cx.listener(|_, event: &ClickEvent, window, _| {
                if event.click_count() == 2 {
                    toggle_window_maximize(window, window.is_maximized());
                }
            }))
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    toggle_window_maximize(window, window.is_maximized());
                }
            })
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                window.show_window_menu(event.position);
            })
            .child(icon(
                icons::LOGO,
                14.0,
                tool_ui::theme::accent_with_alpha(if active { 1.0 } else { 0.55 }),
            ))
            .child(
                div()
                    .text_size(px(11.5))
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_color(tool_ui::theme::c(if active {
                        TEXT_SECONDARY
                    } else {
                        TEXT_FAINT
                    }))
                    .child("硬件调试工作台"),
            )
            .when_some(slot_badge, |el, badge| el.child(badge))
            .child(conn_chip)
    }

    fn titlebar_slot_badge(&self) -> Option<Div> {
        let slot = self
            .config_session
            .borrow()
            .instance_info()
            .map(|(slot, _)| slot)?;
        let (fg, bg) = instance_slot_palette(slot);
        Some(
            div()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(5.))
                .bg(tool_ui::theme::a(bg))
                .border_1()
                .border_color(tool_ui::theme::color_with_alpha(fg, 0.35))
                .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                .text_size(px(10.))
                .text_color(tool_ui::theme::c(fg))
                .child(format!("#{slot}")),
        )
    }

    fn titlebar_connection_chip(&self, cx: &gpui::App) -> Div {
        let (connected, connecting, failed, port_label, detail) =
            self.top_connection_pill_state(cx);
        let color = if connected {
            GREEN
        } else if connecting {
            AMBER
        } else if failed {
            RED
        } else {
            TEXT_FAINT
        };
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .max_w(px(280.))
            .px(px(7.))
            .py(px(2.))
            .rounded(px(99.))
            .bg(tool_ui::theme::a(0xFFFFFF06))
            .border_1()
            .border_color(if connected {
                tool_ui::theme::color_with_alpha(GREEN, 0.25)
            } else {
                tool_ui::theme::c(BORDER_SUBTLE)
            })
            .child(pulse_dot("titlebar-conn-dot", connecting, color, 5.5))
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .font(tool_ui::theme::mono_font(FontWeight::MEDIUM))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(if connected {
                        TEXT_PRIMARY
                    } else {
                        TEXT_MUTED
                    }))
                    .child(format!("{port_label} · {detail}")),
            )
    }

    fn window_control_button(
        &self,
        action: WindowButtonAction,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, icon_src, label, close) = match action {
            WindowButtonAction::Minimize => ("window-minimize", icons::MINUS, "最小化窗口", false),
            WindowButtonAction::Maximize { restore } => (
                "window-maximize",
                if restore { icons::COPY } else { icons::SQUARE },
                if restore {
                    "还原窗口"
                } else {
                    "最大化窗口"
                },
                false,
            ),
            WindowButtonAction::Close => ("window-close", icons::CLOSE, "关闭窗口", true),
        };
        let close_hovered = close && active && self.titlebar_close_hovered;
        let icon_color = if close_hovered {
            tool_ui::theme::c(0xFFFFFF)
        } else if active {
            tool_ui::theme::c(TEXT_SECONDARY)
        } else {
            tool_ui::theme::c(TEXT_FAINT)
        };
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.))
            .h_full()
            .cursor_pointer()
            .text_color(tool_ui::theme::c(if active {
                TEXT_SECONDARY
            } else {
                TEXT_FAINT
            }))
            .hover(move |style| {
                if close {
                    style
                        .bg(tool_ui::theme::c(0xE81123))
                        .text_color(tool_ui::theme::c(0xFFFFFF))
                } else {
                    style
                        .bg(tool_ui::theme::c(BG_HOVER))
                        .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                }
            })
            .when(close, |el| {
                el.on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if this.titlebar_close_hovered != *hovered {
                        this.titlebar_close_hovered = *hovered;
                        cx.notify();
                    }
                }))
            })
            .on_click(cx.listener(move |_, _, window, _| match action {
                WindowButtonAction::Minimize => window.minimize_window(),
                WindowButtonAction::Maximize { restore } => toggle_window_maximize(window, restore),
                WindowButtonAction::Close => window.remove_window(),
            }))
            .child(icon(icon_src, 12.5, icon_color))
    }
}

#[cfg(test)]
mod tests {
    use gpui::WindowBackgroundAppearance;

    use super::*;

    #[test]
    fn resolve_window_appearance_handles_mica_and_solid_fallbacks() {
        assert_eq!(
            resolve_window_appearance(WindowMaterial::Solid, true, true),
            (WindowBackgroundAppearance::Opaque, false)
        );
        assert_eq!(
            resolve_window_appearance(WindowMaterial::Mica, true, true),
            (WindowBackgroundAppearance::MicaBackdrop, true)
        );
        assert_eq!(
            resolve_window_appearance(WindowMaterial::Mica, false, true),
            (WindowBackgroundAppearance::Opaque, false)
        );
        assert_eq!(
            resolve_window_appearance(WindowMaterial::Mica, true, false),
            (WindowBackgroundAppearance::Opaque, false)
        );
    }

    #[test]
    fn instance_slot_palette_assigns_distinct_colors_for_initial_slots() {
        let p1 = instance_slot_palette(1);
        let p2 = instance_slot_palette(2);
        let p3 = instance_slot_palette(3);
        let p4 = instance_slot_palette(4);
        assert_ne!(p1, p2);
        assert_ne!(p2, p3);
        assert_ne!(p3, p4);
        assert_eq!(p1, instance_slot_palette(7));
    }

    #[test]
    fn should_render_custom_titlebar_skips_linux_server_fallback() {
        assert!(should_render_custom_titlebar(true, false));
        assert!(should_render_custom_titlebar(false, true));
        assert!(!should_render_custom_titlebar(false, false));
    }

    #[test]
    fn format_window_title_includes_slot_when_present() {
        assert_eq!(format_window_title(None), "硬件调试工作台");
        assert_eq!(format_window_title(Some(2)), "[#2] 硬件调试工作台");
    }
}
