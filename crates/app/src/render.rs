use super::*;

impl Drop for Showcase {
    fn drop(&mut self) {
        if self.window_state.dirty {
            self.persist();
        }
        self.workbench.shutdown_serial();
    }
}

impl Render for Showcase {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_height = window.viewport_size().height.as_f32();
        let geometry = layout::dock_geometry(viewport_height, self.main_ratio, self.sender_visible);
        let main_height = if self.sender_visible {
            geometry.main_height
        } else {
            (geometry.available - layout::COLLAPSED_SENDER_HEIGHT).max(0.0)
        };
        let overlay = self.overlay.map(|page| self.render_overlay(page, cx));
        div()
            .id("workbench-root")
            .role(Role::Application)
            .aria_label("硬件调试工作台")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(tool_ui::theme::c(BG_APP))
            .text_color(tool_ui::theme::c(TEXT_PRIMARY))
            .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_tab.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(self.top_bar(cx))
            .child(
                div().flex().flex_1().min_h(px(0.)).overflow_hidden().child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .px(px(14.))
                        .py(px(layout::DOCK_V_PADDING))
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .w_full()
                                .h(px(main_height))
                                .flex_1()
                                .min_h(px(0.))
                                .child(self.dock_panel(cx)),
                        )
                        .when(self.sender_visible, |el| {
                            el.child(self.divider(cx)).child(
                                div()
                                    .h(px(geometry.sender_height))
                                    .flex_shrink_0()
                                    .child(self.sender_panel(window, geometry.sender_height, cx)),
                            )
                        })
                        .when(!self.sender_visible, |el| {
                            el.child(self.collapsed_sender_bar(cx))
                        }),
                ),
            )
            .child(self.status_bar(cx))
            .when_some(self.resize, |el, target| {
                el.child(Self::resize_overlay(target, cx))
            })
            .when(self.notification_ui.overflow_open, |el| {
                el.child(self.notification_list_panel(cx))
            })
            .when(!self.notification_ui.center.toasts().is_empty(), |el| {
                el.child(self.toast_overlay(cx))
            })
            .when_some(overlay, |el, overlay| el.child(overlay))
    }
}

impl Showcase {
    fn resize_overlay(target: ResizeTarget, cx: &mut Context<Self>) -> impl IntoElement {
        let column = matches!(
            target,
            ResizeTarget::Split {
                axis: dock::Axis::Horizontal,
                ..
            }
        );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .when(column, |it| it.cursor_col_resize())
            .when(!column, |it| it.cursor_row_resize())
            .on_mouse_move(cx.listener(
                move |this, event: &MouseMoveEvent, window, cx| match target {
                    ResizeTarget::Sender => {
                        let viewport_height = window.viewport_size().height.as_f32();
                        this.main_ratio =
                            layout::ratio_from_pointer(event.position.y.as_f32(), viewport_height);
                        cx.notify();
                    }
                    ResizeTarget::Split { id, axis } => {
                        let bounds = this
                            .split_bounds
                            .borrow()
                            .get(&id)
                            .copied()
                            .unwrap_or_else(Bounds::default);
                        let width = bounds.size.width.as_f32().max(1.0);
                        let height = bounds.size.height.as_f32().max(1.0);
                        let ratio = match axis {
                            dock::Axis::Horizontal => {
                                (event.position.x - bounds.origin.x).as_f32() / width
                            }
                            dock::Axis::Vertical => {
                                (event.position.y - bounds.origin.y).as_f32() / height
                            }
                        };
                        if this.dock.set_split_ratio(id, ratio) {
                            cx.notify();
                        }
                    }
                },
            ))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.resize = None;
                    this.persist();
                    cx.notify();
                }),
            )
    }
}
