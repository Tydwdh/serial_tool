//! Dock tab strip, close buttons, drag ghost hooks, and drop-zone rendering.

use gpui::{
    AnyElement, Context, Div, FollowMode, FontWeight, IntoElement, ParentElement, Role,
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
            PanelKind::Plugin(id) => format!("plugin-{id}"),
        }
    }

    fn pane_tab_underline() -> Div {
        div()
            .absolute()
            .bottom(px(0.))
            .left(px(6.))
            .right(px(6.))
            .h(px(2.))
            .rounded_full()
            .bg(tool_ui::theme::c(ACCENT))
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
        let closable = !matches!(panel, PanelKind::Plugin(_));
        div()
            .relative()
            .group(group.clone())
            .flex()
            .items_center()
            .child(Self::pane_tab_inner(
                pane_id, panel, active, &tab_key, &title, cx,
            ))
            .when(closable, |el| {
                el.child(Self::pane_tab_close_button(
                    pane_id, &tab_key, group, &title, panel, cx,
                ))
            })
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
        let closable = !matches!(panel, PanelKind::Plugin(_));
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
            .when(closable, |el| el.pr(px(22.)))
            .when(!closable, |el| el.pr(px(8.)))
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
        if matches!(panel, PanelKind::Plugin(_)) || !self.dock.remove_panel(panel) {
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
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .rounded(px(9.))
            .border_1()
            .border_color(tool_ui::theme::accent_with_alpha(0.24))
            .bg(tool_ui::theme::accent_with_alpha(0.05))
            .text_size(px(11.))
            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
            .text_color(tool_ui::theme::accent_with_alpha(0.85))
            .truncate()
            .drag_over::<TabDrag>(|style, _, _, _| {
                style
                    .bg(tool_ui::theme::accent_with_alpha(0.32))
                    .border_color(tool_ui::theme::c(ACCENT))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            })
            .on_drop(cx.listener(move |this, drag: &TabDrag, window, cx| {
                this.handle_tab_drop(*drag, pane_id, zone, window, cx);
            }))
            .child(label)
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
}
