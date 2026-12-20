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
                        .child(self.dock_panel(window, cx)),
                ),
            )
            .child(self.status_bar(cx))
            .when(
                self.sender.show_history
                    && !self.settings.send_history.is_empty()
                    && self.dock.active_contains(PanelKind::Sender),
                |el| el.child(self.sender_history_popup(window, cx)),
            )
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
                move |this, event: &MouseMoveEvent, _window, cx| match target {
                    ResizeTarget::Split { id, axis } => {
                        let bounds = this
                            .split_bounds
                            .borrow()
                            .get(&id)
                            .copied()
                            .unwrap_or_else(Bounds::default);
                        let width = bounds.size.width.as_f32().max(1.0);
                        let height = bounds.size.height.as_f32().max(1.0);
                        let (ratio, span) = match axis {
                            dock::Axis::Horizontal => {
                                ((event.position.x - bounds.origin.x).as_f32() / width, width)
                            }
                            dock::Axis::Vertical => (
                                (event.position.y - bounds.origin.y).as_f32() / height,
                                height,
                            ),
                        };
                        let min_pane = if axis == dock::Axis::Horizontal {
                            160.0
                        } else {
                            132.0
                        };
                        let min_ratio = (min_pane / span.max(1.0)).min(0.40);
                        let ratio = ratio.clamp(min_ratio, 1.0 - min_ratio);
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
