use super::*;

impl Drop for Showcase {
    fn drop(&mut self) {
        self.workbench.shutdown_serial();
    }
}

impl Render for Showcase {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_height = window.viewport_size().height.as_f32();
        let required_sender_height = if self.sender_visible {
            self.sender_required_height(cx)
        } else {
            0.0
        };
        let geometry = self.content_geometry(viewport_height, required_sender_height);
        let main_height = if self.sender_visible {
            geometry.main_height
        } else {
            (geometry.available - layout::COLLAPSED_SENDER_HEIGHT).max(0.0)
        };
        let overlay = self.overlay.map(|page| self.render_overlay(page, cx));
        div()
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
                                    .child(self.sender_panel(window, cx)),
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
            .when_some(overlay, |el, overlay| el.child(overlay))
    }
}

impl Showcase {
    fn content_geometry(
        &self,
        viewport_height: f32,
        required_sender_height: f32,
    ) -> layout::DockGeometry {
        if self.sender_pinned {
            layout::apply_sender_min_height(
                layout::dock_geometry(viewport_height, self.main_ratio, self.sender_visible),
                required_sender_height,
            )
        } else {
            layout::auto_sender_geometry(
                viewport_height,
                self.sender_visible,
                required_sender_height,
            )
        }
    }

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
                        let geometry =
                            layout::dock_geometry(viewport_height, this.main_ratio, true);
                        let required_sender = this.sender_required_height(cx);
                        let max_ratio =
                            layout::max_main_ratio_for_sender(geometry.available, required_sender);
                        let requested =
                            layout::ratio_from_pointer(event.position.y.as_f32(), viewport_height)
                                .min(max_ratio);
                        if requested < max_ratio - 0.0005 {
                            this.sender_pinned = true;
                            this.main_ratio = requested;
                        } else {
                            this.sender_pinned = false;
                        }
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
