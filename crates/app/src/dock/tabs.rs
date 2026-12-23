//! Dock tab strip, close buttons, drag ghost hooks, and drop-zone rendering.

use gpui::{
    AnyElement, BoxShadow, Context, Div, FollowMode, FontWeight, IntoElement, ParentElement, Role,
    SharedString, Stateful, Styled, Window, div, prelude::*, px, relative,
};
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::{ACCENT, BG_SELECTED, TEXT_MUTED, TEXT_PRIMARY};

use crate::WorkbenchApp;
use crate::app::helpers::TabDragGhost;
use crate::config::layout_menu::panel_icon;
use crate::dock::{DropZone, PanelKind, TabDrag};

impl WorkbenchApp {
    fn pane_tab_key(panel: PanelKind) -> String {
        match panel {
            PanelKind::Terminal => "terminal".to_owned(),
            PanelKind::Logs => "logs".to_owned(),
            PanelKind::Devices => "devices".to_owned(),
            PanelKind::Ssh => "ssh".to_owned(),
            PanelKind::Sender => "sender".to_owned(),
        }
    }

    pub(crate) fn drop_zone_group(pane_id: u64, zone: DropZone) -> String {
        format!("dock-drop-{pane_id}-{}", zone as u64)
    }

    fn pane_tab_underline() -> Div {
        div()
            .absolute()
            .bottom(px(0.))
            .left(px(6.))
            .right(px(6.))
            .h(px(2.5))
            .rounded_full()
            .bg(tool_ui::theme::c(ACCENT))
            .shadow(vec![
                BoxShadow::new(
                    px(0.),
                    px(0.),
                    tool_ui::theme::accent_with_alpha(0.45).into(),
                )
                .blur_radius(px(6.)),
            ])
    }

    pub(crate) fn pane_tab(
        &self,
        pane_id: u64,
        tab_index: usize,
        panel: PanelKind,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab_key = Self::pane_tab_key(panel);
        let group = format!("dock-tab-group-{pane_id}-{tab_key}");
        let title = self.panel_title(panel);
        div()
            .relative()
            .group(group.clone())
            .flex()
            .items_center()
            .child(Self::pane_tab_inner(
                pane_id, panel, active, &tab_key, &title, cx,
            ))
            .child(Self::pane_tab_close_button(
                pane_id, &tab_key, group, &title, panel, cx,
            ))
            .when(self.dragging_tab.is_some(), |el| {
                el.child(self.tab_reorder_zone(pane_id, tab_index, false, cx))
                    .child(self.tab_reorder_zone(pane_id, tab_index + 1, true, cx))
            })
            .into_any_element()
    }

    fn tab_reorder_zone(
        &self,
        pane_id: u64,
        insert_index: usize,
        right_half: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = if right_half {
            "dock-tab-reorder-right"
        } else {
            "dock-tab-reorder-left"
        };
        div()
            .id(SharedString::from(format!("{id}-{pane_id}-{insert_index}")))
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .when(right_half, |el| el.right(px(0.)))
            .when(!right_half, |el| el.left(px(0.)))
            .w(relative(0.5))
            .rounded(px(6.))
            .border_1()
            .border_color(tool_ui::theme::a(0x00000000))
            .drag_over::<TabDrag>(|style, _, _, _| {
                style
                    .bg(tool_ui::theme::accent_with_alpha(0.16))
                    .border_color(tool_ui::theme::c(ACCENT))
            })
            .on_drop(cx.listener(move |this, drag: &TabDrag, window, cx| {
                this.handle_tab_reorder_drop(*drag, pane_id, insert_index, window, cx);
            }))
    }

    fn pane_tab_inner(
        pane_id: u64,
        panel: PanelKind,
        active: bool,
        tab_key: &str,
        tab_title: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let drag = TabDrag { pane_id, panel };
        let weak = cx.weak_entity();
        let ghost_title = tab_title.to_owned();
        let aria_label = if active {
            format!("{tab_title}面板，当前")
        } else {
            format!("切换到{tab_title}面板")
        };
        div()
            .id(SharedString::from(format!("dock-tab-{pane_id}-{tab_key}")))
            .role(Role::Button)
            .aria_label(aria_label)
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .pr(px(22.))
            .pl(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font(tool_ui::theme::ui_font(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            }))
            .when(active, |el| {
                el.bg(tool_ui::theme::accent_with_alpha(0.12))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            })
            .when(!active, |el| el.text_color(tool_ui::theme::c(TEXT_MUTED)))
            .hover(|style| {
                style
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.handle_pane_tab_click(pane_id, panel, window, cx);
            }))
            .on_drag(drag, move |info: &TabDrag, position, _, cx| {
                weak.update(cx, |this, cx| {
                    this.clear_pending_confirmations(cx);
                    this.close_sender_history(cx);
                    this.ssh_panel
                        .update(cx, |panel, cx| panel.mask_password(cx));
                    this.dragging_tab = Some(*info);
                    cx.notify();
                })
                .ok();
                cx.new(|_| TabDragGhost {
                    label: ghost_title.clone(),
                    position,
                })
            })
            .when(active, |el| el.child(Self::pane_tab_underline()))
            .child(icon(
                panel_icon(panel),
                13.0,
                tool_ui::theme::c(if active { ACCENT } else { TEXT_MUTED }),
            ))
            .child(tab_title.to_owned())
    }

    fn pane_tab_close_button(
        pane_id: u64,
        tab_key: &str,
        group: String,
        title: &str,
        panel: PanelKind,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!(
                "dock-tab-close-{pane_id}-{tab_key}"
            )))
            .role(Role::Button)
            .aria_label(format!("关闭{title}"))
            .absolute()
            .right(px(3.))
            .top(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(5.))
            .cursor_pointer()
            .opacity(0.0)
            .group_hover(group, |style| style.opacity(1.0))
            .hover(|style| style.bg(tool_ui::theme::c(BG_SELECTED)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_dock_panel(panel, window, cx);
            }))
            .child(icon(icons::CLOSE, 9.5, tool_ui::theme::c(TEXT_MUTED)))
    }

    fn close_dock_panel(&mut self, panel: PanelKind, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_pending_confirmations(cx);
        if !self.dock.remove_panel(panel) {
            if self.dock.panel_count() <= 1 {
                self.status_message = "至少保留一个面板".to_owned();
                cx.notify();
            }
            return;
        }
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
        self.reconcile_focus_after_layout_change(window, cx);
        cx.notify();
    }

    fn handle_pane_tab_click(
        &mut self,
        pane_id: u64,
        panel: PanelKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dock.activate(pane_id, panel) {
            self.follow_activated_panel(panel, cx);
            self.persist();
        }
        if panel != PanelKind::Sender {
            self.close_sender_history(cx);
        }
        self.dragging_tab = None;
        self.reconcile_focus_after_layout_change(window, cx);
        cx.notify();
    }

    pub(crate) fn follow_activated_panel(&mut self, panel: PanelKind, cx: &mut Context<Self>) {
        self.clear_pending_confirmations(cx);
        if panel != PanelKind::Terminal {
            self.term_export_menu = false;
        }
        if panel != PanelKind::Logs {
            self.log_export_menu = false;
            self.logs.source_menu = false;
        }
        if panel != PanelKind::Devices {
            self.serial.port_meta_editor = None;
        }
        if panel != PanelKind::Ssh {
            self.ssh_panel
                .update(cx, |panel, cx| panel.mask_password(cx));
        }
        match panel {
            PanelKind::Terminal if self.terminal.auto_follow => {
                self.terminal.scroll.set_follow_mode(FollowMode::Tail);
                self.terminal.scroll.scroll_to_end();
            }
            PanelKind::Logs if self.logs.auto_follow => {
                self.logs.scroll.set_follow_mode(FollowMode::Tail);
                self.logs.scroll.scroll_to_end();
            }
            PanelKind::Ssh if !self.serial_connection_busy() => {
                self.remember_ssh_context(cx);
            }
            _ => {}
        }
    }

    pub(crate) fn drop_zone(
        &self,
        pane_id: u64,
        zone: DropZone,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = pane_id * 10 + zone as u64;
        div()
            .id(("dock-drop-zone", key))
            .group(Self::drop_zone_group(pane_id, zone))
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .rounded(px(9.))
            .border_1()
            .border_color(tool_ui::theme::accent_with_alpha(0.20))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .text_size(px(11.))
            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
            .text_color(tool_ui::theme::c(TEXT_MUTED))
            .truncate()
            .drag_over::<TabDrag>(|style, _, _, _| {
                style
                    .bg(tool_ui::theme::accent_with_alpha(0.16))
                    .border_color(tool_ui::theme::accent_with_alpha(0.85))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            })
            .on_drop(cx.listener(move |this, drag: &TabDrag, window, cx| {
                this.handle_tab_drop(*drag, pane_id, zone, window, cx);
            }))
            .child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(99.))
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                    .border_1()
                    .border_color(tool_ui::theme::accent_with_alpha(0.32))
                    .child(label),
            )
    }

    pub(crate) fn handle_tab_reorder_drop(
        &mut self,
        drag: TabDrag,
        target_pane: u64,
        insert_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_sender_history(cx);
        if self.dock.move_tab_to_index(drag, target_pane, insert_index) {
            self.follow_activated_panel(drag.panel, cx);
            self.persist();
        }
        self.dragging_tab = None;
        self.reconcile_focus_after_layout_change(window, cx);
        cx.notify();
    }

    pub(crate) fn handle_pane_header_drop(
        &mut self,
        drag: TabDrag,
        target_pane: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.pane_id != target_pane {
            self.handle_tab_drop(drag, target_pane, DropZone::Center, window, cx);
            return;
        }
        self.close_sender_history(cx);
        if self.dock.move_tab_to_end(drag) {
            self.follow_activated_panel(drag.panel, cx);
            self.persist();
        }
        self.dragging_tab = None;
        self.reconcile_focus_after_layout_change(window, cx);
        cx.notify();
    }

    pub(crate) fn handle_tab_drop(
        &mut self,
        drag: TabDrag,
        target_pane: u64,
        zone: DropZone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_sender_history(cx);
        if self.dock.drop_tab(drag, target_pane, zone) {
            self.follow_activated_panel(drag.panel, cx);
            self.persist();
        }
        self.dragging_tab = None;
        self.reconcile_focus_after_layout_change(window, cx);
        cx.notify();
    }

    pub(crate) fn pane_drop_zones(&self, pane_id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .inset_0()
            .bg(tool_ui::theme::a(0x0000007A))
            .child(drop_zone_ghost_layers(pane_id))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_row()
                    .gap(px(6.))
                    .p(px(8.))
                    .child(
                        self.drop_zone(pane_id, DropZone::Left, "左侧拆分", cx)
                            .w(relative(0.24))
                            .h_full(),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(6.))
                            .child(
                                self.drop_zone(pane_id, DropZone::Top, "上方拆分", cx)
                                    .flex_1()
                                    .w_full(),
                            )
                            .child(
                                self.drop_zone(pane_id, DropZone::Center, "合并为标签页", cx)
                                    .flex_1()
                                    .w_full(),
                            )
                            .child(
                                self.drop_zone(pane_id, DropZone::Bottom, "下方拆分", cx)
                                    .flex_1()
                                    .w_full(),
                            ),
                    )
                    .child(
                        self.drop_zone(pane_id, DropZone::Right, "右侧拆分", cx)
                            .w(relative(0.24))
                            .h_full(),
                    ),
            )
    }
}

fn drop_zone_ghost_layers(pane_id: u64) -> Div {
    div()
        .absolute()
        .inset_0()
        .child(
            drop_zone_ghost(pane_id, DropZone::Left)
                .left(px(8.))
                .top(px(8.))
                .bottom(px(8.))
                .w(relative(0.49)),
        )
        .child(
            drop_zone_ghost(pane_id, DropZone::Right)
                .right(px(8.))
                .top(px(8.))
                .bottom(px(8.))
                .w(relative(0.49)),
        )
        .child(
            drop_zone_ghost(pane_id, DropZone::Top)
                .left(px(8.))
                .right(px(8.))
                .top(px(8.))
                .h(relative(0.48)),
        )
        .child(
            drop_zone_ghost(pane_id, DropZone::Bottom)
                .left(px(8.))
                .right(px(8.))
                .bottom(px(8.))
                .h(relative(0.48)),
        )
        .child(drop_zone_ghost(pane_id, DropZone::Center).inset(px(8.)))
}

fn drop_zone_ghost(pane_id: u64, zone: DropZone) -> Div {
    div()
        .absolute()
        .rounded(px(9.))
        .border_2()
        .border_color(tool_ui::theme::c(ACCENT))
        .bg(tool_ui::theme::accent_with_alpha(0.22))
        .opacity(0.0)
        .group_drag_over::<TabDrag>(WorkbenchApp::drop_zone_group(pane_id, zone), |style| {
            style.opacity(1.0)
        })
}
