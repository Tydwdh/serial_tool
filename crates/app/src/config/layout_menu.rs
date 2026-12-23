//! 顶栏“布局”菜单：面板显隐开关与恢复默认布局。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, Div, FontWeight, IntoElement, ParentElement, Pixels, Role,
    SharedString, Stateful, Styled, Window, anchored, deferred, div, point, prelude::*, px,
};
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::{
    ACCENT, AMBER, BG_ELEVATED, BG_HOVER, BG_INPUT, BG_SELECTED, BORDER, BORDER_STRONG,
    BORDER_SUBTLE, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use crate::WorkbenchApp;
use crate::app::helpers::fade_in_element;
use crate::app::types::WindowConfirm;
use crate::dock::PanelKind;

#[derive(Default)]
pub(crate) struct LayoutMenuState {
    pub(crate) open: bool,
    pub(crate) closed_at: Option<Instant>,
    pub(crate) button_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

pub(crate) fn panel_icon(panel: PanelKind) -> &'static str {
    match panel {
        PanelKind::Terminal => icons::TERMINAL,
        PanelKind::Logs => icons::ACTIVITY,
        PanelKind::Devices => icons::SLIDERS,
        PanelKind::Ssh => icons::TERMINAL,
        PanelKind::Sender => icons::SEND,
        PanelKind::Plugin(_) => icons::PLUG,
    }
}

impl WorkbenchApp {
    pub(crate) fn top_layout_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.layout_menu.open;
        let store = self.layout_menu.button_bounds.clone();
        div()
            .relative()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(bounds) = bounds.first() {
                    *store.borrow_mut() = Some(*bounds);
                }
            })
            .child(
                div()
                    .id("top-layout-menu")
                    .role(Role::Button)
                    .aria_label("布局与面板")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_color(tool_ui::theme::c(if open {
                        TEXT_PRIMARY
                    } else {
                        TEXT_SECONDARY
                    }))
                    .when(open, |el| el.bg(tool_ui::theme::c(BG_SELECTED)))
                    .hover(|style| {
                        style
                            .bg(tool_ui::theme::c(BG_HOVER))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        let just_closed = this
                            .layout_menu
                            .closed_at
                            .take()
                            .is_some_and(|at| at.elapsed() < Duration::from_millis(250));
                        if just_closed {
                            this.restore_focus_before_pointer_down(window, cx);
                            cx.notify();
                            return;
                        }
                        let next_open = !this.layout_menu.open;
                        this.layout_menu.open = next_open;
                        if next_open {
                            this.layout_menu.closed_at = None;
                            this.remember_return_focus(window, cx);
                            this.focus_root(window, cx);
                        } else {
                            this.restore_return_focus(window, cx);
                        }
                        cx.notify();
                    }))
                    .child(icon(
                        icons::LAYERS,
                        13.0,
                        tool_ui::theme::c(if open { ACCENT } else { TEXT_MUTED }),
                    ))
                    .child("布局")
                    .child(icon(
                        icons::CHEVRON_DOWN,
                        10.0,
                        tool_ui::theme::c(TEXT_MUTED),
                    )),
            )
            .when(open, |el| el.child(self.layout_menu_popover(cx)))
    }

    fn layout_menu_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let width = 260.0;
        let bounds = *self.layout_menu.button_bounds.borrow();
        let (x, y) = match bounds {
            Some(bounds) => (
                (bounds.origin.x.as_f32() + bounds.size.width.as_f32() - width).max(8.0),
                bounds.origin.y.as_f32() + bounds.size.height.as_f32() + 6.0,
            ),
            None => (1080.0 - width, 46.0),
        };
        deferred(
            anchored()
                .position(point(px(x), px(y)))
                .snap_to_window_with_margin(px(8.))
                .child(self.layout_menu_body(cx)),
        )
    }

    fn layout_menu_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = PanelKind::builtin_panels()
            .into_iter()
            .map(|panel| self.layout_menu_panel_row(panel, cx).into_any_element())
            .collect();
        fade_in_element(
            "layout-menu-in",
            div()
                .occlude()
                .flex()
                .flex_col()
                .w(px(260.))
                .p(px(6.))
                .rounded(px(tool_ui::theme::RADIUS_LG))
                .bg(tool_ui::theme::c(BG_ELEVATED))
                .border_1()
                .border_color(tool_ui::theme::c(BORDER))
                .shadow(vec![
                    gpui::BoxShadow::new(px(0.), px(12.), tool_ui::theme::a(0x000000AA).into())
                        .blur_radius(px(32.)),
                ])
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.dismiss_layout_menu(cx);
                }))
                .child(
                    div()
                        .px(px(8.))
                        .pt(px(4.))
                        .pb(px(5.))
                        .text_size(px(10.))
                        .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                        .text_color(tool_ui::theme::c(TEXT_FAINT))
                        .child("面板"),
                )
                .children(rows)
                .child(
                    div()
                        .h(px(1.))
                        .mx(px(6.))
                        .my(px(5.))
                        .bg(tool_ui::theme::c(BORDER_SUBTLE)),
                )
                .child(self.layout_menu_reset_row(cx))
                .child(
                    div()
                        .px(px(8.))
                        .pt(px(5.))
                        .text_size(px(10.5))
                        .text_color(tool_ui::theme::c(TEXT_FAINT))
                        .child("拖拽标签可拆分、合并或移动窗格"),
                ),
            130,
        )
    }

    fn layout_menu_panel_row(&self, panel: PanelKind, cx: &mut Context<Self>) -> impl IntoElement {
        let present = self.dock.contains(panel);
        let title = self.panel_title(panel);
        let meta = self.panel_meta(panel);
        let icon_color = if present { ACCENT } else { TEXT_MUTED };
        div()
            .id(SharedString::from(format!(
                "layout-panel-row-{}",
                panel.title_id()
            )))
            .role(Role::Button)
            .aria_label(format!(
                "{}面板，{}",
                title,
                if present {
                    "已显示，点击隐藏"
                } else {
                    "已隐藏，点击显示"
                }
            ))
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(38.))
            .px(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|style| style.bg(tool_ui::theme::c(BG_HOVER)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.toggle_layout_panel(panel, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded(px(7.))
                    .bg(if present {
                        tool_ui::theme::accent_with_alpha(0.12)
                    } else {
                        tool_ui::theme::c(BG_INPUT)
                    })
                    .child(icon(panel_icon(panel), 14.0, tool_ui::theme::c(icon_color))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .truncate()
                            .child(meta),
                    ),
            )
            .child(Self::layout_menu_check(present))
    }

    fn layout_menu_check(present: bool) -> Div {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(16.))
            .rounded(px(5.))
            .border_1()
            .border_color(tool_ui::theme::c(if present {
                ACCENT
            } else {
                BORDER_STRONG
            }))
            .when(present, |el| {
                el.bg(tool_ui::theme::accent_with_alpha(0.18)).child(icon(
                    icons::CHECK,
                    10.0,
                    tool_ui::theme::c(ACCENT),
                ))
            })
    }

    fn layout_menu_reset_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let reset_armed = self.window_confirm_armed(WindowConfirm::ResetLayout);
        div()
            .id("layout-reset-row")
            .role(Role::Button)
            .aria_label("恢复默认布局")
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(36.))
            .px(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .when(reset_armed, |el| {
                el.bg(tool_ui::theme::accent_with_alpha(0.12))
            })
            .hover(|style| style.bg(tool_ui::theme::c(BG_HOVER)))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.arm_or_confirm_window_action(
                    WindowConfirm::ResetLayout,
                    "再次点击“恢复默认布局”以重置面板位置",
                ) {
                    this.reset_workspace_layout(cx);
                    this.layout_menu.open = false;
                    this.layout_menu.closed_at = Some(Instant::now());
                    this.restore_return_focus(window, cx);
                }
                cx.notify();
            }))
            .child(icon(
                if reset_armed {
                    icons::CHECK
                } else {
                    icons::REFRESH
                },
                13.0,
                tool_ui::theme::c(if reset_armed { ACCENT } else { TEXT_MUTED }),
            ))
            .child(
                div()
                    .text_size(px(12.))
                    .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                    .text_color(tool_ui::theme::c(if reset_armed {
                        AMBER
                    } else {
                        TEXT_PRIMARY
                    }))
                    .child(if reset_armed {
                        "再点一次确认恢复默认布局"
                    } else {
                        "恢复默认布局"
                    }),
            )
    }

    pub(crate) fn close_layout_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.layout_menu.open {
            return;
        }
        self.layout_menu.open = false;
        self.layout_menu.closed_at = Some(Instant::now());
        self.clear_pending_confirmations(cx);
        self.restore_return_focus(window, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_layout_menu(&mut self, cx: &mut Context<Self>) {
        if !self.layout_menu.open {
            return;
        }
        self.layout_menu.open = false;
        self.layout_menu.closed_at = Some(Instant::now());
        self.clear_pending_confirmations(cx);
        if let Some(focus) = self.return_focus.take() {
            self.focus_before_pointer_down = Some(focus);
        }
        cx.notify();
    }

    pub(crate) fn toggle_layout_panel(
        &mut self,
        panel: PanelKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_pending_confirmations(cx);
        if self.dock.contains(panel) {
            if self.dock.remove_panel(panel) {
                self.clear_hidden_panel_focus_returns(panel, cx);
                self.reconcile_focus_after_layout_change(window, cx);
                if panel == PanelKind::Sender {
                    self.close_sender_history(cx);
                }
                if panel == PanelKind::Devices {
                    self.serial.port_meta_editor = None;
                }
                if panel == PanelKind::Logs {
                    self.log_export_menu = false;
                    self.logs.source_menu = false;
                }
                if panel == PanelKind::Terminal {
                    self.term_export_menu = false;
                }
                if panel == PanelKind::Ssh {
                    self.ssh_panel
                        .update(cx, |panel, cx| panel.disconnect_panel(cx));
                    self.apply_ssh_deferred(cx);
                    self.leave_ssh_mode_after_hide();
                }
                self.dragging_tab = None;
                self.resize = None;
                self.status_message = format!("已隐藏“{}”面板，可在布局菜单中恢复", panel.title());
                self.persist();
            } else {
                self.status_message = "至少保留一个面板".to_owned();
            }
        } else if self.dock.ensure_builtin_panel(panel) {
            if panel == PanelKind::Sender {
                self.follow_activated_panel(panel, cx);
            } else if panel == PanelKind::Ssh && !self.serial_connection_busy() {
                self.remember_ssh_context(cx);
            }
            self.status_message = format!("已显示“{}”面板", panel.title());
            self.persist();
        }
        self.reconcile_focus_after_layout_change(window, cx);
        cx.notify();
    }
}
