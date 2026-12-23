use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, Context, Entity, Focusable, IntoElement, MouseButton, ParentElement, Pixels,
    Styled, div, prelude::*, px, relative,
};
use tool_application::query::PluginStateView;
use tool_core::{Direction, Event, Payload, topics};
use tool_ui::TextInput;
use tool_ui::theme::{ACCENT, BORDER, BORDER_STRONG, BORDER_SUBTLE, TEXT_FAINT, TEXT_SECONDARY};

use crate::WorkbenchApp;
use crate::app::helpers::tooltip_view;
use crate::plugins::state::ResolvedContribution;

fn progress_state(
    item: &ResolvedContribution,
    state: Option<&serde_json::Value>,
) -> Option<(f32, String)> {
    if state
        .and_then(|value| value.get("visible"))
        .and_then(serde_json::Value::as_bool)
        == Some(false)
    {
        return None;
    }
    let raw = state
        .and_then(|value| {
            value
                .get("value")
                .and_then(serde_json::Value::as_f64)
                .or_else(|| value.as_f64())
        })
        .or_else(|| {
            item.default
                .get("value")
                .and_then(serde_json::Value::as_f64)
                .or_else(|| item.default.as_f64())
        })
        .unwrap_or(0.0);
    let text = state
        .and_then(|value| value.get("text").and_then(serde_json::Value::as_str))
        .or_else(|| item.default.get("text").and_then(serde_json::Value::as_str))
        .unwrap_or("")
        .to_owned();
    if raw == 0.0 && text.is_empty() {
        return None;
    }
    Some(((raw.clamp(0.0, 1.0)) as f32, text))
}

impl WorkbenchApp {
    pub(crate) fn resolved_contributions(&self, slot: &str) -> Vec<ResolvedContribution> {
        let mut items = Vec::new();
        let plugins = self.workbench.query_plugins();
        for summary in plugins.summaries {
            if !matches!(
                summary.state,
                PluginStateView::Enabled | PluginStateView::Running
            ) {
                continue;
            }
            for contribution in &summary.contributes.ui {
                if contribution.slot != slot || !contribution.visible {
                    continue;
                }
                let command_title = contribution.command.as_ref().and_then(|command| {
                    summary
                        .contributes
                        .commands
                        .iter()
                        .find(|candidate| candidate.id == *command)
                        .map(|candidate| candidate.title.clone())
                });
                items.push(ResolvedContribution {
                    plugin_id: summary.id.clone(),
                    plugin_name: summary.name.clone(),
                    id: contribution.id.clone(),
                    slot: contribution.slot.clone(),
                    kind: contribution.kind.clone(),
                    title: contribution
                        .title
                        .clone()
                        .or(command_title)
                        .or_else(|| contribution.command.clone())
                        .unwrap_or_else(|| contribution.id.clone()),
                    command: contribution.command.clone(),
                    order: contribution.order,
                    enabled: contribution.enabled,
                    record_send_input: contribution.record_send_input,
                    default: contribution.default.clone(),
                    permissions: summary.permissions.clone(),
                    tooltip: contribution.tooltip.clone(),
                });
            }
        }
        items.sort_by(|a, b| {
            a.order
                .cmp(&b.order)
                .then_with(|| a.plugin_name.cmp(&b.plugin_name))
                .then_with(|| a.title.cmp(&b.title))
        });
        items
    }

    pub(crate) fn contribution_context(&self, slot: &str, cx: &Context<Self>) -> serde_json::Value {
        if !slot.starts_with("send.") {
            return serde_json::json!({ "slot": slot });
        }
        let input = self.sender.input.read(cx).value().to_owned();
        serde_json::json!({
            "slot": slot,
            "send": {
                "input": input,
                "target_port": self.connected_port(),
                "target_port_open": self.connected_port().is_some(),
                "hex_mode": self.sender.hex_mode,
                "hex_strict": self.sender.hex_strict,
                "line_ending": {
                    "label": self.sender.line_ending.label(),
                    "suffix": self.sender.line_ending.suffix(),
                },
                "periodic_enabled": self.sender.periodic_enabled,
                "periodic_interval_ms": self.settings.periodic_interval_ms,
            },
            "serial": {
                "selected_port": self.selected_port,
                "open_ports": self.workbench.open_port_names(),
            }
        })
    }

    pub(crate) fn publish_plugin_command_execute(
        &self,
        plugin_id: &str,
        command_id: &str,
        payload: &serde_json::Value,
    ) {
        let mut payload = payload.clone();
        if let Some(object) = payload.as_object_mut() {
            object.insert("plugin_id".into(), serde_json::json!(plugin_id));
            object.insert("command".into(), serde_json::json!(command_id));
            object.insert("origin".into(), serde_json::json!("host.command"));
        }
        self.workbench.publish_event(Event::new(
            topics::PLUGIN_COMMAND_EXECUTE,
            "plugin.command",
            Direction::Internal,
            Payload::Json(payload),
        ));
    }

    pub(crate) fn activate_contribution(
        &mut self,
        item: &ResolvedContribution,
        cx: &mut Context<Self>,
    ) {
        if item.slot.starts_with("send.") && item.record_send_input {
            let input = self.sender.input.read(cx).value().to_owned();
            self.record_send_history(input, cx);
        }
        if item.slot.starts_with("send.")
            && item
                .permissions
                .iter()
                .any(|permission| permission == "fs.read.user_selected")
        {
            let input = self.sender.input.read(cx).value().to_owned();
            let trimmed = input.trim();
            if !trimmed.is_empty()
                && !trimmed.contains('\n')
                && let Some(path) = Path::new(trimmed.trim_matches('"'))
                    .is_file()
                    .then(|| PathBuf::from(trimmed.trim_matches('"')))
            {
                self.workbench.authorize_plugin_file(
                    &item.plugin_id,
                    tool_platform::storage::FileHandle::from_native_path(path),
                );
            }
        }
        let context = self.contribution_context(&item.slot, cx);
        let payload = serde_json::json!({
            "plugin_id": item.plugin_id,
            "contribution_id": item.id,
            "slot": item.slot,
            "kind": item.kind,
            "command": item.command,
            "context": context,
        });
        if let Some(command) = item.command.as_deref() {
            self.publish_plugin_command_execute(&item.plugin_id, command, &payload);
        }
    }

    pub(crate) fn contribution_element(
        &self,
        item: ResolvedContribution,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state_key = format!("{}:{}", item.plugin_id, item.id);
        let state = self.contribution_states.get(&state_key);
        match item.kind.to_ascii_lowercase().as_str() {
            "separator" => self.contribution_separator(),
            "label" | "status" => self.contribution_status_element(&item, state),
            "progress" => self.contribution_progress_element(&item, state),
            "toggle" => self.contribution_toggle_element(item, state_key, state, cx),
            "button" | "small_button" | "" => self.contribution_button_element(item, state_key, cx),
            other => div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_FAINT))
                .child(format!("不支持: {other}"))
                .into_any_element(),
        }
    }

    fn contribution_separator(&self) -> AnyElement {
        div()
            .w(px(1.))
            .h(px(16.))
            .mx(px(2.))
            .bg(tool_ui::theme::c(BORDER_SUBTLE))
            .into_any_element()
    }

    fn contribution_status_element(
        &self,
        item: &ResolvedContribution,
        state: Option<&serde_json::Value>,
    ) -> AnyElement {
        let text = state
            .and_then(|value| value.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| item.title.clone());
        let tooltip = item.tooltip.clone();
        div()
            .id(format!("contrib-status:{}:{}", item.plugin_id, item.id))
            .text_size(px(10.5))
            .text_color(tool_ui::theme::c(TEXT_SECONDARY))
            .when_some(tooltip, |el, text| el.tooltip(tooltip_view(text)))
            .child(text)
            .into_any_element()
    }

    fn contribution_progress_element(
        &self,
        item: &ResolvedContribution,
        state: Option<&serde_json::Value>,
    ) -> AnyElement {
        let Some((raw, text)) = progress_state(item, state) else {
            return div().into_any_element();
        };
        let tooltip = item.tooltip.clone();
        div()
            .id(format!("contrib-progress:{}:{}", item.plugin_id, item.id))
            .flex()
            .items_center()
            .gap(px(5.))
            .when_some(tooltip, |el, text| el.tooltip(tooltip_view(text)))
            .child(
                div()
                    .w(px(46.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                    .child(
                        div()
                            .w(relative(raw))
                            .h_full()
                            .rounded_full()
                            .bg(tool_ui::theme::c(ACCENT)),
                    ),
            )
            .child(text)
            .into_any_element()
    }

    fn contribution_toggle_element(
        &self,
        item: ResolvedContribution,
        state_key: String,
        state: Option<&serde_json::Value>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = item.enabled;
        let tooltip = item.tooltip.clone();
        let current = state
            .and_then(|value| value.as_bool())
            .unwrap_or_else(|| item.default.as_bool().unwrap_or(false));
        let active = enabled && current;
        div()
            .id(format!("contrib-toggle:{}", state_key))
            .flex()
            .items_center()
            .px(px(7.))
            .py(px(3.))
            .rounded(px(6.))
            .when(enabled, |el| el.cursor_pointer())
            .border_1()
            .border_color(if active {
                tool_ui::theme::c(ACCENT)
            } else {
                tool_ui::theme::c(BORDER_SUBTLE)
            })
            .bg(if active {
                tool_ui::theme::accent_with_alpha(0.10)
            } else {
                tool_ui::theme::c(tool_ui::theme::BG_INPUT)
            })
            .text_size(px(10.5))
            .text_color(if enabled {
                tool_ui::theme::c(TEXT_SECONDARY)
            } else {
                tool_ui::theme::c(TEXT_FAINT)
            })
            .when(enabled, |el| {
                el.hover(|style| {
                    style
                        .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                        .border_color(tool_ui::theme::c(BORDER_STRONG))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = !current;
                    this.contribution_states
                        .insert(state_key.clone(), serde_json::json!(next));
                    let context = this.contribution_context(&item.slot, cx);
                    let payload = serde_json::json!({
                        "plugin_id": item.plugin_id,
                        "contribution_id": item.id,
                        "slot": item.slot,
                        "kind": "toggle",
                        "command": item.command,
                        "state": next,
                        "context": context,
                    });
                    if let Some(command) = item.command.as_deref() {
                        this.publish_plugin_command_execute(&item.plugin_id, command, &payload);
                    }
                    cx.notify();
                }))
            })
            .when_some(tooltip, |el, text| el.tooltip(tooltip_view(text)))
            .child(item.title.clone())
            .into_any_element()
    }

    fn contribution_button_element(
        &self,
        item: ResolvedContribution,
        state_key: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = item.title.clone();
        let enabled = item.enabled;
        let tooltip = item.tooltip.clone();
        div()
            .id(format!("contrib-button:{}", state_key))
            .flex()
            .items_center()
            .px(px(7.))
            .py(px(3.))
            .rounded(px(6.))
            .when(enabled, |el| el.cursor_pointer())
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .text_size(px(10.5))
            .text_color(if enabled {
                tool_ui::theme::c(TEXT_SECONDARY)
            } else {
                tool_ui::theme::c(TEXT_FAINT)
            })
            .when(enabled, |el| {
                el.hover(|style| {
                    style
                        .bg(tool_ui::theme::c(tool_ui::theme::BG_HOVER))
                        .border_color(tool_ui::theme::c(BORDER_STRONG))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.activate_contribution(&item, cx);
                    cx.notify();
                }))
            })
            .when_some(tooltip, |el, text| el.tooltip(tooltip_view(text)))
            .child(title)
            .into_any_element()
    }

    pub(crate) fn contributions_row(&self, slot: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.resolved_contributions(slot);
        div().flex().items_center().gap(px(4.)).children(
            items
                .into_iter()
                .map(|item| self.contribution_element(item, cx)),
        )
    }

    pub(crate) fn input_box(
        &self,
        entity: Entity<TextInput>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus_entity = entity.clone();
        div()
            .flex()
            .items_center()
            .w(width)
            .h(px(30.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_this, _, window, cx| {
                    let handle = focus_entity.focus_handle(cx);
                    window.focus(&handle, cx);
                    window.prevent_default();
                }),
            )
            .child(entity)
    }
}
