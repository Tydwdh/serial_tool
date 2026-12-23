//! 设备面板的端口别名/分组编辑：内联浮层表单、分组视图整理与持久化提交。

use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, ParentElement, Styled, Window, div, prelude::*, px,
};
use tool_ui::TextInput;
use tool_ui::components::{mini_button, primary_button};
use tool_ui::icons;
use tool_ui::theme::{BORDER_SUBTLE, TEXT_FAINT, TEXT_MUTED, TEXT_SECONDARY};

use crate::WorkbenchApp;

pub(crate) struct PortMetaEditor {
    port_id: String,
    port_label: String,
    alias_input: Entity<TextInput>,
    group_input: Entity<TextInput>,
}

impl PortMetaEditor {
    pub(crate) fn owns_focus(&self, focus: &FocusHandle, cx: &App) -> bool {
        &self.alias_input.focus_handle(cx) == focus || &self.group_input.focus_handle(cx) == focus
    }
}

impl WorkbenchApp {
    pub(crate) fn port_meta_editing(&self, port_id: &str) -> bool {
        self.serial
            .port_meta_editor
            .as_ref()
            .is_some_and(|editor| editor.port_id == port_id)
    }

    pub(crate) fn toggle_port_meta_editor(
        &mut self,
        port_id: String,
        port_label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.port_meta_editing(&port_id) {
            self.serial.port_meta_editor = None;
            self.focus_root(window, cx);
            cx.notify();
            return;
        }
        let alias = self
            .settings
            .port_aliases
            .get(&port_id)
            .cloned()
            .unwrap_or_default();
        let group = self
            .settings
            .port_groups
            .get(&port_id)
            .cloned()
            .unwrap_or_default();
        let alias_input = cx.new(|cx| {
            TextInput::new("别名，如 主控板", alias, cx)
                .font_size(px(11.5))
                .aria_label("端口别名")
        });
        let group_input = cx.new(|cx| {
            TextInput::new("分组，如 主板", group, cx)
                .font_size(px(11.5))
                .aria_label("端口分组")
        });
        let alias_focus = alias_input.focus_handle(cx);
        self.serial.port_meta_editor = Some(PortMetaEditor {
            port_id,
            port_label,
            alias_input,
            group_input,
        });
        window.focus(&alias_focus, cx);
        cx.notify();
    }

    pub(crate) fn save_port_meta_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.serial.port_meta_editor.take() else {
            return;
        };
        let port_id = editor.port_id;
        let alias = crate::config::clean_port_alias(editor.alias_input.read(cx).value());
        let group = crate::config::clean_port_group(editor.group_input.read(cx).value());
        let mut changed = false;
        if alias.is_empty() {
            changed |= self.settings.port_aliases.remove(&port_id).is_some();
        } else if self.settings.port_aliases.get(&port_id) != Some(&alias) {
            self.settings.port_aliases.insert(port_id.clone(), alias);
            changed = true;
        }
        if group.is_empty() {
            changed |= self.settings.port_groups.remove(&port_id).is_some();
        } else if self.settings.port_groups.get(&port_id) != Some(&group) {
            self.settings.port_groups.insert(port_id.clone(), group);
            changed = true;
        }
        if changed {
            self.persist();
        }
        self.status_message = if self
            .settings
            .port_aliases
            .get(&port_id)
            .is_none_or(String::is_empty)
            && self
                .settings
                .port_groups
                .get(&port_id)
                .is_none_or(String::is_empty)
        {
            format!("已清除 {port_id} 的别名与分组")
        } else {
            format!("已保存 {port_id} 的别名与分组")
        };
        self.focus_root(window, cx);
        cx.notify();
    }

    pub(crate) fn port_meta_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.serial.port_meta_editor.as_ref() else {
            return div().into_any_element();
        };
        let port_id = editor.port_id.clone();
        let port_label = editor.port_label.clone();
        let alias_input = editor.alias_input.clone();
        let group_input = editor.group_input.clone();
        let field_label = |text: &'static str| {
            div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(text)
        };
        div()
            .id(format!("port-meta-editor-{port_id}"))
            .flex()
            .flex_col()
            .gap(px(7.))
            .ml(px(17.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(10.5))
                            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                            .child(format!("端口资料 · {port_label}")),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(tool_ui::theme::c(TEXT_FAINT))
                            .child("留空保存即清除"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(field_label("别名"))
                    .child(self.input_box(alias_input, px(150.), cx))
                    .child(field_label("分组"))
                    .child(self.input_box(group_input, px(120.), cx))
                    .child(primary_button(
                        "port-meta-save",
                        icons::CHECK,
                        "保存",
                        cx.listener(|this, _, window, cx| {
                            this.save_port_meta_editing(window, cx);
                        }),
                    ))
                    .child(mini_button(
                        "port-meta-cancel",
                        "取消",
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.serial.port_meta_editor = None;
                            this.focus_root(window, cx);
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }
}

pub(crate) fn group_port_indices<'a>(
    entries: impl IntoIterator<Item = (usize, &'a str)>,
    groups: &std::collections::BTreeMap<String, String>,
) -> (bool, Vec<(String, Vec<usize>)>) {
    const UNGROUPED: &str = "未分组";
    let mut named: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    let mut ungrouped = Vec::new();
    for (index, port_id) in entries {
        let group = groups
            .get(port_id)
            .map(|group| crate::config::clean_port_group(group))
            .unwrap_or_default();
        if group.is_empty() {
            ungrouped.push(index);
        } else {
            named.entry(group).or_default().push(index);
        }
    }
    if named.is_empty() {
        return (false, Vec::new());
    }
    let mut buckets: Vec<(String, Vec<usize>)> = named.into_iter().collect();
    if !ungrouped.is_empty() {
        buckets.push((UNGROUPED.to_owned(), ungrouped));
    }
    (true, buckets)
}

pub(crate) fn port_group_heading(group: &str, count: usize) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(3.))
        .pt(px(2.))
        .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
        .text_size(px(10.5))
        .text_color(tool_ui::theme::c(if group == "未分组" {
            TEXT_FAINT
        } else {
            TEXT_MUTED
        }))
        .child(group.to_owned())
        .child(
            div()
                .font(tool_ui::theme::ui_font(FontWeight::NORMAL))
                .text_size(px(10.))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(format!("{count} 个端口")),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn groups_ports_stably_and_keeps_ungrouped_last() {
        let groups = BTreeMap::from([
            ("COM2".to_owned(), " 主板 ".to_owned()),
            ("COM3".to_owned(), "主板".to_owned()),
            ("COM4".to_owned(), "   ".to_owned()),
        ]);
        let (grouped, buckets) = group_port_indices(
            [("COM1", 0), ("COM2", 1), ("COM3", 2), ("COM4", 3)].map(|(id, index)| (index, id)),
            &groups,
        );
        assert!(grouped);
        assert_eq!(
            buckets,
            vec![
                ("主板".to_owned(), vec![1, 2]),
                ("未分组".to_owned(), vec![0, 3]),
            ]
        );
    }

    #[test]
    fn empty_groups_keep_flat_port_list() {
        let (grouped, buckets) = group_port_indices(
            [("COM1", 0), ("COM2", 1)].map(|(id, index)| (index, id)),
            &BTreeMap::new(),
        );
        assert!(!grouped);
        assert!(buckets.is_empty());
    }

    #[test]
    fn all_grouped_ports_do_not_emit_ungrouped_bucket() {
        let groups = BTreeMap::from([("COM1".to_owned(), "设备".to_owned())]);
        let (grouped, buckets) = group_port_indices([(0, "COM1")], &groups);
        assert!(grouped);
        assert_eq!(buckets, vec![("设备".to_owned(), vec![0])]);
    }
}
