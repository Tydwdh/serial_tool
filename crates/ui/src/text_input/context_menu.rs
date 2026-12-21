//! Right-click editing menu for `TextInput`.

use super::*;
use crate::theme::{BG_ELEVATED, BG_HOVER, BORDER, TEXT_FAINT, TEXT_PRIMARY, c};
use gpui::{AnyElement, MouseDownEvent, Role, anchored, deferred, point, px};

#[derive(Clone, Copy)]
enum ContextAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl TextInput {
    pub(super) fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.context_menu = Some(event.position);
        cx.notify();
    }

    pub(super) fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    fn run_context_action(
        &mut self,
        action: ContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        match action {
            ContextAction::Undo => self.undo(&Undo, window, cx),
            ContextAction::Redo => self.redo(&Redo, window, cx),
            ContextAction::Cut => self.cut(&Cut, window, cx),
            ContextAction::Copy => self.copy(&Copy, window, cx),
            ContextAction::Paste => self.paste(&Paste, window, cx),
            ContextAction::SelectAll => self.select_all(&SelectAll, window, cx),
        }
        cx.notify();
    }

    pub(super) fn text_context_menu(
        &self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let has_selection = !self.selected_range.is_empty();
        let can_clipboard = has_selection && !self.masked;
        let menu = div()
            .occlude()
            .w(px(196.))
            .p(px(6.))
            .rounded(px(10.))
            .bg(c(BG_ELEVATED))
            .border_1()
            .border_color(c(BORDER))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_context_menu(cx)))
            .child(self.context_menu_item(
                "text-menu-undo",
                "撤销",
                "Ctrl+Z",
                self.history.can_undo(),
                ContextAction::Undo,
                cx,
            ))
            .child(self.context_menu_item(
                "text-menu-redo",
                "重做",
                "Ctrl+Y",
                self.history.can_redo(),
                ContextAction::Redo,
                cx,
            ))
            .child(div().h(px(1.)).my(px(4.)).mx(px(4.)).bg(c(BORDER)))
            .child(self.context_menu_item(
                "text-menu-cut",
                "剪切",
                "Ctrl+X",
                can_clipboard,
                ContextAction::Cut,
                cx,
            ))
            .child(self.context_menu_item(
                "text-menu-copy",
                "复制",
                "Ctrl+C",
                can_clipboard,
                ContextAction::Copy,
                cx,
            ))
            .child(self.context_menu_item(
                "text-menu-paste",
                "粘贴",
                "Ctrl+V",
                true,
                ContextAction::Paste,
                cx,
            ))
            .child(div().h(px(1.)).my(px(4.)).mx(px(4.)).bg(c(BORDER)))
            .child(self.context_menu_item(
                "text-menu-select-all",
                "全选",
                "Ctrl+A",
                !self.content.is_empty(),
                ContextAction::SelectAll,
                cx,
            ));
        deferred(
            anchored()
                .position(point(position.x, position.y + px(4.)))
                .snap_to_window_with_margin(px(8.))
                .child(menu),
        )
        .into_any_element()
    }

    fn context_menu_item(
        &self,
        id: &'static str,
        label: &'static str,
        shortcut: &'static str,
        enabled: bool,
        action: ContextAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut item = div()
            .id(id)
            .role(Role::Button)
            .aria_label(format!("{label} {shortcut}"))
            .flex()
            .items_center()
            .justify_between()
            .h(px(28.))
            .px(px(8.))
            .rounded(px(6.))
            .text_size(px(12.))
            .child(div().text_color(c(TEXT_PRIMARY)).child(label))
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(c(TEXT_FAINT))
                    .child(shortcut),
            );
        if enabled {
            item = item
                .cursor_pointer()
                .hover(|style| style.bg(c(BG_HOVER)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.run_context_action(action, window, cx);
                }));
        } else {
            item = item.opacity(0.35);
        }
        item.into_any_element()
    }
}
