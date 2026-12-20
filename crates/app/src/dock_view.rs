use super::*;

use gpui::{anchored, deferred, point};

fn connection_dot(connected: bool, connecting: bool) -> Div {
    div()
        .size(px(7.))
        .rounded_full()
        .bg(tool_ui::theme::c(if connected {
            GREEN
        } else if connecting {
            AMBER
        } else {
            TEXT_FAINT
        }))
}

impl Showcase {
    pub(crate) fn connecting_in_progress(&self) -> bool {
        self.view.connecting
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str())
    }

    pub(crate) fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self
            .view
            .open_ports
            .iter()
            .any(|port| self.port_is_open(port));
        let connecting = self.connecting_in_progress();
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(56.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_PANEL))
            .border_b_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.top_connection_pill(connected, connecting, cx))
            .child(self.top_connect_button(connected, connecting, cx))
            .child(self.top_reconnect_controls(cx))
            .child(self.top_serial_controls(cx))
            .child(self.contributions_row("top_bar.left", cx))
            .child(div().flex_1())
            .child(ghost_button(
                "top-ssh-window",
                Some(icons::TERMINAL),
                "SSH",
                cx.listener(|this, _, window, cx| {
                    this.open_ssh_window(window, cx);
                }),
            ))
            .child(self.top_layout_button(cx))
            .child(self.top_overlay_button("top-plugins", "插件", OverlayPage::Plugins, cx))
            .child(self.top_overlay_button("top-settings", "设置", OverlayPage::Settings, cx))
            .child(self.contributions_row("top_bar.right", cx))
            .when_some(self.top_param_menu, |el, param| {
                el.child(self.top_serial_param_popover(param, cx))
            })
            .on_children_prepainted({
                let store = self.port_pill_bounds.clone();
                move |bounds, _, _| {
                    if let Some(bounds) = bounds.first() {
                        *store.borrow_mut() = Some(*bounds);
                    }
                }
            })
    }

    fn top_connection_pill(
        &self,
        connected: bool,
        connecting: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let port_label = self.top_port_label();
        let settings = self.serial_settings();
        let network_port = self.active_port_is_network();
        div()
            .id("top-connection")
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .hover(|style| style.border_color(tool_ui::theme::c(BORDER_STRONG)))
            .on_click(cx.listener(|this, _, _, cx| {
                let just_closed = this
                    .port_menu_closed_at
                    .take()
                    .is_some_and(|at| at.elapsed() < Duration::from_millis(250));
                this.port_menu_open = !just_closed && !this.port_menu_open;
                if this.port_menu_open {
                    this.port_menu_closed_at = None;
                    this.close_layout_menu(cx);
                }
                cx.notify();
            }))
            .child(connection_dot(connected, connecting))
            .child(
                div()
                    .max_w(px(220.))
                    .truncate()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(12.))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(port_label),
            )
            .child(
                div()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(if network_port {
                        "WebSocket".to_owned()
                    } else {
                        format!(
                            "{} {}{}{}",
                            settings.baud_rate,
                            settings.data_bits,
                            parity_label(settings.parity),
                            settings.stop_bits
                        )
                    }),
            )
            .child(icon(
                icons::CHEVRON_DOWN,
                11.0,
                tool_ui::theme::c(TEXT_MUTED),
            ))
            .when(self.port_menu_open, |el| {
                el.child(self.port_menu_popover(cx))
            })
    }

    fn top_port_label(&self) -> String {
        self.connected_port()
            .or_else(|| self.selected_port.clone())
            .map(|id| self.port_friendly_name(&id))
            .unwrap_or_else(|| "未选择端口".to_owned())
    }

    fn port_menu_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = *self.port_pill_bounds.borrow();
        let (position, width) = match bounds {
            Some(bounds) => (
                point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height + px(4.),
                ),
                bounds.size.width.as_f32().max(220.0),
            ),
            None => (point(px(14.), px(44.)), 230.0),
        };
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(self.port_menu(cx, px(width))),
        )
    }

    fn top_connect_button(
        &self,
        connected: bool,
        connecting: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        ghost_button(
            "top-connect",
            None,
            if connected {
                "断开"
            } else if connecting {
                "连接中…"
            } else {
                "连接"
            },
            cx.listener(move |this, _, _, cx| {
                if connecting || this.connecting_in_progress() {
                    this.status_message = "正在连接，请稍候…".to_owned();
                } else if this.connected_port().is_some() {
                    this.disconnect_current();
                } else if let Some(port) = this.selected_or_first_port() {
                    this.connect_port(port);
                } else {
                    this.status_message = "未发现可用串口".to_owned();
                }
                cx.notify();
            }),
        )
    }

    fn top_reconnect_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let reconnect_button = self.connected_port().map(|_| {
            ghost_button(
                "top-reconnect",
                None,
                "重连",
                cx.listener(|this, _, _, cx| {
                    this.reconnect_current();
                    cx.notify();
                }),
            )
        });
        let reconnect_chip = self.reconnect.as_ref().map(|state| {
            let remaining = state
                .next
                .saturating_duration_since(Instant::now())
                .as_secs_f64();
            let attempt = (state.attempts + 1).min(RECONNECT_MAX_ATTEMPTS);
            div()
                .id("top-reconnect-chip")
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(26.))
                .px(px(7.))
                .rounded(px(7.))
                .border_1()
                .border_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                .text_size(px(10.))
                .text_color(tool_ui::theme::c(tool_ui::theme::AMBER))
                .child(format!(
                    "重连中 {} {remaining:.1}s ({attempt}/{RECONNECT_MAX_ATTEMPTS})",
                    state.port
                ))
                .child(mini_button(
                    "top-cancel-reconnect",
                    "取消",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.cancel_auto_reconnect(cx);
                    }),
                ))
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .when_some(reconnect_button, |el, button| el.child(button))
            .when_some(reconnect_chip, |el, chip| el.child(chip))
    }

    fn top_overlay_button(
        &self,
        id: &'static str,
        label: &'static str,
        page: OverlayPage,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        ghost_button(
            id,
            None,
            label,
            cx.listener(move |this, _, _, cx| {
                this.overlay = if this.overlay == Some(page) {
                    None
                } else {
                    Some(page)
                };
                this.layout_menu.open = false;
                cx.notify();
            }),
        )
    }

    pub(crate) fn dock_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(self.render_dock_node(&self.dock.root, window, cx))
            .into_any_element()
    }

    pub(crate) fn render_dock_node(
        &self,
        node: &DockNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match node {
            DockNode::Tabs(pane) => self.render_pane(pane, window, cx).into_any_element(),
            DockNode::Split(split) => {
                let id = split.id;
                let axis = split.axis;
                let ratio = split
                    .ratio
                    .clamp(dock::MIN_SPLIT_RATIO, dock::MAX_SPLIT_RATIO);
                let first = self.render_dock_node(&split.first, window, cx);
                let second = self.render_dock_node(&split.second, window, cx);
                let divider = self.split_divider(id, axis, cx);
                let bounds_map = self.split_bounds.clone();
                let observer = canvas(
                    move |bounds, _, _| {
                        bounds_map.borrow_mut().insert(id, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0();
                match axis {
                    dock::Axis::Horizontal => div()
                        .relative()
                        .flex()
                        .flex_row()
                        .size_full()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .child(observer)
                        .child(
                            div()
                                .flex_basis(relative(ratio))
                                .min_w(px(0.))
                                .h_full()
                                .flex_shrink_0()
                                .child(first),
                        )
                        .child(divider)
                        .child(div().flex_1().min_w(px(0.)).h_full().child(second))
                        .into_any_element(),
                    dock::Axis::Vertical => div()
                        .relative()
                        .flex()
                        .flex_col()
                        .size_full()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .child(observer)
                        .child(
                            div()
                                .flex_basis(relative(ratio))
                                .min_h(px(0.))
                                .w_full()
                                .flex_shrink_0()
                                .child(first),
                        )
                        .child(divider)
                        .child(div().flex_1().min_h(px(0.)).w_full().child(second))
                        .into_any_element(),
                }
            }
        }
    }

    pub(crate) fn render_pane(
        &self,
        pane: &TabPane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pane_id = pane.id;
        let active = pane.active_panel().unwrap_or(PanelKind::Terminal);
        let dragging = self
            .dragging_tab
            .is_some_and(|drag| drag.pane_id != pane_id || pane.tabs.len() >= 2);
        card()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(38.))
                    .flex_shrink_0()
                    .px(px(8.))
                    .border_b_1()
                    .border_color(tool_ui::theme::c(BORDER_SUBTLE))
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                        this.handle_pane_header_drop(*drag, pane_id, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .items_center()
                            .gap(px(2.))
                            .children(pane.tabs.iter().enumerate().map(|(index, panel)| {
                                self.pane_tab(pane_id, index, *panel, *panel == active, cx)
                            })),
                    )
                    .child(
                        div()
                            .max_w(px(160.))
                            .truncate()
                            .flex_shrink_0()
                            .pr(px(4.))
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child(self.panel_meta(active)),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .child(self.render_panel(active, window, cx))
                    .when(dragging, |el| el.child(self.pane_drop_zones(pane_id, cx))),
            )
    }

    fn pane_drop_zones(&self, pane_id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_row()
            .gap(px(6.))
            .p(px(8.))
            .bg(tool_ui::theme::a(0x000000B3))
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
            )
    }

    pub(crate) fn render_panel(
        &self,
        panel: PanelKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match panel {
            PanelKind::Terminal => self.terminal_view(cx).into_any_element(),
            PanelKind::Logs => self.logs_view(cx).into_any_element(),
            PanelKind::Devices => self.devices_view(cx).into_any_element(),
            PanelKind::Sender => self.sender_panel(window, cx).into_any_element(),
            PanelKind::Plugin(id) => {
                let ports: Vec<String> = self
                    .view
                    .ports
                    .iter()
                    .map(|port| port.label.clone())
                    .collect();
                self.dynamic.render_panel(id, &ports, cx)
            }
        }
    }

    pub(crate) fn panel_title(&self, panel: PanelKind) -> String {
        match panel {
            PanelKind::Plugin(id) => self.dynamic.title(id).unwrap_or("插件面板").to_owned(),
            other => other.title().to_owned(),
        }
    }

    pub(crate) fn panel_meta(&self, panel: PanelKind) -> String {
        match panel {
            PanelKind::Plugin(id) => self
                .dynamic
                .panel(id)
                .and_then(|entry| entry.owner.as_deref())
                .map(|owner| format!("插件 {owner}"))
                .unwrap_or_else(|| "插件面板".to_owned()),
            other => other.meta().to_owned(),
        }
    }

    pub(crate) fn split_divider(
        &self,
        id: u64,
        axis: dock::Axis,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = matches!(
            self.resize,
            Some(ResizeTarget::Split { id: active_id, .. }) if active_id == id
        );
        let group = format!("split-divider-{id}");
        let base = div()
            .id(("dock-split-divider", id))
            .group(group.clone())
            .relative()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.resize = Some(ResizeTarget::Split { id, axis });
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let base = match axis {
            dock::Axis::Horizontal => base.w(px(8.)).h_full().cursor_col_resize(),
            dock::Axis::Vertical => base.h(px(8.)).w_full().cursor_row_resize(),
        };
        let line = div()
            .rounded_full()
            .bg(if active {
                tool_ui::theme::accent_with_alpha(0.55)
            } else {
                tool_ui::theme::c(BORDER_SUBTLE)
            })
            .when(axis == dock::Axis::Horizontal, |el| el.w(px(1.)).h_full())
            .when(axis == dock::Axis::Vertical, |el| el.h(px(1.)).w_full());
        base.child(line)
            .child(Self::split_divider_grip(axis, active, group))
    }

    fn split_divider_grip(axis: dock::Axis, active: bool, group: String) -> Div {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .opacity(if active { 1.0 } else { 0.0 })
            .group_hover(group, |style| style.opacity(1.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(2.))
                    .rounded_full()
                    .bg(tool_ui::theme::c(ACCENT))
                    .when(axis == dock::Axis::Horizontal, |el| {
                        el.flex_col().w(px(5.)).h(px(30.))
                    })
                    .when(axis == dock::Axis::Vertical, |el| {
                        el.flex_row().h(px(5.)).w(px(30.))
                    })
                    .child(
                        div()
                            .size(px(1.5))
                            .rounded_full()
                            .bg(tool_ui::theme::c(BG_APP)),
                    )
                    .child(
                        div()
                            .size(px(1.5))
                            .rounded_full()
                            .bg(tool_ui::theme::c(BG_APP)),
                    )
                    .child(
                        div()
                            .size(px(1.5))
                            .rounded_full()
                            .bg(tool_ui::theme::c(BG_APP)),
                    ),
            )
    }
}
