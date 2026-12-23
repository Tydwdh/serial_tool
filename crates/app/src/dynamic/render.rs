//! 动态面板的 GPUI 渲染：表单、图表、仪表盘、姿态与表格。

use super::schema::{DynamicField, DynamicFieldKind};
use super::{DynamicKind, DynamicPanels, FormState, value_text};
use crate::WorkbenchApp;
use gpui::{
    AnyElement, Context, Entity, Focusable, InteractiveElement, IntoElement, SharedString, Styled,
    prelude::*, px, relative,
};
use tool_ui::TextInput;
use tool_ui::components::{checkbox, ghost_button, mini_button, primary_button};
use tool_ui::icons;
use tool_ui::theme;

use super::render_terminal::terminal_body;
use super::render_widgets::*;

impl DynamicPanels {
    pub fn render_panel(
        &self,
        id: u64,
        ports: &[String],
        cx: &mut Context<WorkbenchApp>,
    ) -> AnyElement {
        let Some(panel) = self.panels.get(&id) else {
            return div_missing();
        };
        let mut root = gpui::div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .w_full()
            .h_full()
            .overflow_hidden();
        if panel.card {
            root = root.child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(32.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .border_b_1()
                    .border_color(theme::c(theme::BORDER_SUBTLE))
                    .child(
                        gpui::div()
                            .text_size(px(12.5))
                            .font(theme::ui_font(gpui::FontWeight::SEMIBOLD))
                            .text_color(theme::c(theme::TEXT_PRIMARY))
                            .child(panel.title.clone()),
                    ),
            );
        }
        let body = match &panel.kind {
            DynamicKind::Chart(chart) => chart_body(chart),
            DynamicKind::Form(form) => form_body(self, id, form, ports, cx),
            DynamicKind::Attitude(attitude) => attitude_body(attitude),
            DynamicKind::Gauge(gauge) => gauge_body(gauge),
            DynamicKind::Table(table) => table_body(table),
            DynamicKind::Terminal(terminal) => terminal_body(id, terminal, cx),
        };
        root.child(body).into_any_element()
    }
}

fn div_missing() -> AnyElement {
    gpui::div()
        .flex()
        .items_center()
        .justify_center()
        .flex_1()
        .text_size(px(12.))
        .text_color(theme::c(theme::TEXT_MUTED))
        .child("面板未找到")
        .into_any_element()
}

fn form_body(
    panels: &DynamicPanels,
    id: u64,
    form: &FormState,
    ports: &[String],
    cx: &mut Context<WorkbenchApp>,
) -> AnyElement {
    let mut rows = Vec::new();
    for field in form.fields.iter().filter(|field| field.visible) {
        rows.push(form_field_row(panels, id, field, &form.inputs, ports, cx));
    }
    let mut body = gpui::div()
        .id(SharedString::from(format!("dyn-form-{id}")))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .gap(px(8.))
        .p(px(14.))
        .overflow_y_scroll()
        .children(rows);
    if form.auto_apply {
        body = body.child(
            gpui::div()
                .text_size(px(10.))
                .text_color(theme::c(theme::TEXT_FAINT))
                .child("修改后自动应用"),
        );
    } else if form.show_apply {
        body = body.child(primary_button(
            format!("dyn-apply-{id}"),
            icons::PLAY,
            "应用",
            cx.listener(move |this, _, _, cx| {
                this.dynamic.apply_form(id);
                cx.notify();
            }),
        ));
    }
    body.into_any_element()
}

fn form_field_row(
    panels: &DynamicPanels,
    id: u64,
    field: &DynamicField,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
    ports: &[String],
    cx: &mut Context<WorkbenchApp>,
) -> AnyElement {
    let _ = panels;
    let label = gpui::div()
        .w(px(120.))
        .flex_shrink_0()
        .text_size(px(11.))
        .text_color(theme::c(theme::TEXT_SECONDARY))
        .child(field.label.clone());
    match field.kind {
        DynamicFieldKind::Separator => gpui::div()
            .h(px(1.))
            .w_full()
            .bg(theme::c(theme::BORDER_SUBTLE))
            .into_any_element(),
        DynamicFieldKind::Label => gpui::div()
            .w_full()
            .text_size(px(11.5))
            .text_color(theme::c(theme::TEXT_SECONDARY))
            .child(value_text(&field.value))
            .into_any_element(),
        DynamicFieldKind::Progress => progress_row(field),
        DynamicFieldKind::Status => status_row(field),
        DynamicFieldKind::Button => button_row(id, field, cx),
        DynamicFieldKind::File => file_row(id, field, cx),
        DynamicFieldKind::Boolean => {
            let checked = field.value.as_bool().unwrap_or(false);
            let field_id = field.id.clone();
            let row = gpui::div().flex().items_center().gap(px(8.)).child(label);
            if field.enabled {
                row.child(checkbox(
                    format!("dyn-bool-{id}-{field_id}"),
                    value_text(&field.value),
                    checked,
                    cx.listener(move |this, _, _, cx| {
                        this.dynamic.toggle_bool(id, &field_id, cx);
                        cx.notify();
                    }),
                ))
                .into_any_element()
            } else {
                row.opacity(0.5)
                    .child(if checked { "☑" } else { "☐" })
                    .child(value_text(&field.value))
                    .into_any_element()
            }
        }
        DynamicFieldKind::Select | DynamicFieldKind::Serial => {
            select_row(id, field, ports, cx, label)
        }
        DynamicFieldKind::Slider | DynamicFieldKind::Number => {
            number_row(id, field, inputs, cx, label)
        }
        DynamicFieldKind::List => list_row(id, field, cx, label),
        DynamicFieldKind::Text | DynamicFieldKind::TextArea => text_row(id, field, inputs, label),
    }
}

fn list_row(
    id: u64,
    field: &DynamicField,
    cx: &mut Context<WorkbenchApp>,
    label: gpui::Div,
) -> AnyElement {
    let rows = field.rows.unwrap_or(6).clamp(2, 12);
    let items: Vec<AnyElement> = field
        .options
        .iter()
        .enumerate()
        .map(|(index, option)| list_option_row(id, field, index, option, cx))
        .collect();
    let list = gpui::div()
        .id(SharedString::from(format!(
            "dyn-list-scroll-{id}-{}",
            field.id
        )))
        .flex()
        .flex_col()
        .gap(px(1.))
        .w_full()
        .h(px(rows as f32 * 22.0 + 8.0))
        .overflow_y_scroll()
        .p(px(4.))
        .rounded(px(6.))
        .bg(theme::c(theme::BG_INPUT))
        .border_1()
        .border_color(theme::c(theme::BORDER_SUBTLE))
        .when(items.is_empty(), |el| {
            el.child(
                gpui::div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .text_color(theme::c(theme::TEXT_FAINT))
                    .child("（暂无选项）"),
            )
        })
        .children(items);
    gpui::div()
        .flex()
        .items_start()
        .gap(px(8.))
        .when(!field.enabled, |el| el.opacity(0.55))
        .child(label)
        .child(gpui::div().flex_1().min_w(px(0.)).child(list))
        .into_any_element()
}

fn list_option_row(
    id: u64,
    field: &DynamicField,
    index: usize,
    option: &super::schema::FieldOption,
    cx: &mut Context<WorkbenchApp>,
) -> AnyElement {
    let selected = option.value == value_text(&field.value);
    let value = option.value.clone();
    let field_id = field.id.clone();
    gpui::div()
        .id(SharedString::from(format!(
            "dyn-list-{id}-{}-{index}",
            field.id
        )))
        .flex()
        .items_center()
        .flex_shrink_0()
        .h(px(22.))
        .px(px(7.))
        .rounded(px(4.))
        .text_size(px(11.))
        .cursor_pointer()
        .when(selected, |el| {
            el.bg(theme::accent_with_alpha(0.16))
                .text_color(theme::c(theme::TEXT_PRIMARY))
        })
        .when(!selected, |el| {
            el.text_color(theme::c(theme::TEXT_SECONDARY))
                .hover(|style| style.bg(theme::c(theme::BG_HOVER)))
        })
        .when(field.enabled, |el| {
            el.on_click(cx.listener(move |this, _, _, cx| {
                this.dynamic
                    .select_list_option(id, &field_id, value.clone());
                cx.notify();
            }))
        })
        .child(option.label.clone())
        .into_any_element()
}

fn progress_row(field: &DynamicField) -> AnyElement {
    let value = field.value.as_f64().unwrap_or(0.0);
    let fraction = if value > 1.0 { value / 100.0 } else { value };
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            gpui::div()
                .w(px(120.))
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(field.label.clone()),
        )
        .child(
            gpui::div()
                .flex_1()
                .h(px(8.))
                .rounded_full()
                .bg(theme::c(theme::BG_INPUT))
                .overflow_hidden()
                .child(
                    gpui::div()
                        .h_full()
                        .w(relative(fraction.clamp(0.0, 1.0) as f32))
                        .bg(theme::c(theme::ACCENT)),
                ),
        )
        .child(
            gpui::div()
                .w(px(42.))
                .text_right()
                .text_size(px(10.5))
                .text_color(theme::c(theme::TEXT_MUTED))
                .child(format!("{:.0}%", fraction * 100.0)),
        )
        .into_any_element()
}

fn status_row(field: &DynamicField) -> AnyElement {
    let (text, level) = match &field.value {
        serde_json::Value::Object(object) => (
            object
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned(),
            object
                .get("level")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("idle")
                .to_owned(),
        ),
        other => (value_text(other), "idle".to_owned()),
    };
    let color = match level.as_str() {
        "running" => theme::c(theme::ACCENT_SOFT),
        "success" => theme::c(theme::GREEN),
        "warn" => theme::c(theme::AMBER),
        "error" => theme::c(theme::RED),
        _ => theme::c(theme::TEXT_SECONDARY),
    };
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            gpui::div()
                .w(px(110.))
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(field.label.clone()),
        )
        .child(
            gpui::div()
                .text_size(px(11.5))
                .text_color(color)
                .child(text),
        )
        .into_any_element()
}

fn button_row(id: u64, field: &DynamicField, cx: &mut Context<WorkbenchApp>) -> AnyElement {
    let field_id = field.id.clone();
    let variant = field.variant.as_deref();
    let text = if field.text.as_deref().unwrap_or("").is_empty() {
        field.label.clone()
    } else {
        field.text.clone().unwrap_or_default()
    };
    if !field.enabled {
        return gpui::div()
            .flex()
            .items_center()
            .justify_end()
            .opacity(0.45)
            .text_size(px(11.))
            .text_color(theme::c(theme::TEXT_MUTED))
            .child(text)
            .into_any_element();
    }
    let element = match variant {
        Some("primary") => primary_button(
            SharedString::from(format!("dyn-btn-{id}-{}", field.id)),
            icons::PLAY,
            text,
            cx.listener(move |this, _, _, cx| {
                this.dynamic.press_button(id, &field_id);
                cx.notify();
            }),
        )
        .into_any_element(),
        _ => ghost_button(
            SharedString::from(format!("dyn-btn-{id}-{}", field.id)),
            None,
            text,
            cx.listener(move |this, _, _, cx| {
                this.dynamic.press_button(id, &field_id);
                cx.notify();
            }),
        )
        .into_any_element(),
    };
    gpui::div()
        .flex()
        .items_center()
        .justify_end()
        .child(element)
        .into_any_element()
}

fn file_row(id: u64, field: &DynamicField, cx: &mut Context<WorkbenchApp>) -> AnyElement {
    let path = value_text(&field.value);
    let display = if path.is_empty() {
        "未选择".to_owned()
    } else {
        path.clone()
    };
    let field_id = field.id.clone();
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            gpui::div()
                .w(px(120.))
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(field.label.clone()),
        )
        .child(
            gpui::div()
                .flex_1()
                .min_w(px(0.))
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .bg(theme::c(theme::BG_INPUT))
                .border_1()
                .border_color(theme::c(theme::BORDER_SUBTLE))
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .overflow_hidden()
                .child(display),
        )
        .when(field.enabled, |el| {
            el.child(mini_button(
                SharedString::from(format!("dyn-browse-{id}-{}", field.id)),
                "浏览",
                false,
                cx.listener(move |this, _, _, cx| {
                    this.dynamic.browse_file(id, &field_id);
                    cx.notify();
                }),
            ))
        })
        .into_any_element()
}

fn select_row(
    id: u64,
    field: &DynamicField,
    ports: &[String],
    cx: &mut Context<WorkbenchApp>,
    label: gpui::Div,
) -> AnyElement {
    let current = value_text(&field.value);
    let values: Vec<String> = if field.kind == DynamicFieldKind::Serial {
        if ports.is_empty() {
            field.options.iter().map(|o| o.value.clone()).collect()
        } else {
            ports.to_vec()
        }
    } else {
        field.options.iter().map(|o| o.value.clone()).collect()
    };
    let shown = field
        .options
        .iter()
        .find(|o| o.value == current)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| current.clone());
    let field_id = field.id.clone();
    let click_values = values.clone();
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(label)
        .child(
            gpui::div()
                .id(SharedString::from(format!("dyn-cycle-{id}-{}", field.id)))
                .flex()
                .items_center()
                .justify_between()
                .min_w(px(160.))
                .h(px(24.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(theme::c(theme::BG_INPUT))
                .border_1()
                .border_color(theme::c(theme::BORDER_SUBTLE))
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_PRIMARY))
                .cursor_pointer()
                .when(field.enabled, |el| {
                    el.hover(|style| style.bg(theme::c(theme::BG_HOVER)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dynamic.cycle_field(id, &field_id, &click_values);
                            cx.notify();
                        }))
                })
                .child(shown)
                .child(
                    gpui::div()
                        .text_size(px(9.))
                        .text_color(theme::c(theme::TEXT_FAINT))
                        .child("▾"),
                ),
        )
        .into_any_element()
}

fn number_row(
    id: u64,
    field: &DynamicField,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
    cx: &mut Context<WorkbenchApp>,
    label: gpui::Div,
) -> AnyElement {
    let field_id = field.id.clone();
    let step = field.step.unwrap_or(1.0);
    let children = text_input_or_readonly(id, field, inputs);
    let row = gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(label)
        .child(gpui::div().flex_1().min_w(px(0.)).child(children));
    if field.enabled {
        row.child(number_step_button(id, field, cx, &field_id, -step, "−"))
            .child(number_step_button(id, field, cx, &field_id, step, "＋"))
            .into_any_element()
    } else {
        row.opacity(0.55).into_any_element()
    }
}

fn number_step_button(
    id: u64,
    field: &DynamicField,
    cx: &mut Context<WorkbenchApp>,
    field_id: &str,
    delta: f64,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    let field_id = field_id.to_owned();
    mini_button(
        SharedString::from(format!("dyn-step-{id}-{}-{label}", field.id)),
        label,
        false,
        cx.listener(move |this, _, _, cx| {
            this.dynamic.step_field(id, &field_id, delta, cx);
            cx.notify();
        }),
    )
}

const TEXTAREA_LINE_HEIGHT: f32 = 16.5;
const TEXT_LINE_HEIGHT: f32 = 16.0;

fn textarea_rows(field: &DynamicField) -> usize {
    field.rows.unwrap_or(3).clamp(1, 6)
}

fn text_row(
    id: u64,
    field: &DynamicField,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
    label: gpui::Div,
) -> AnyElement {
    let children = text_input_or_readonly(id, field, inputs);
    let is_textarea = field.kind == DynamicFieldKind::TextArea;
    let (rows, line_height) = if is_textarea {
        (textarea_rows(field), TEXTAREA_LINE_HEIGHT)
    } else {
        (field.rows.unwrap_or(1).clamp(1, 6), TEXT_LINE_HEIGHT)
    };
    gpui::div()
        .flex()
        .when(is_textarea, |el| el.items_start())
        .when(!is_textarea, |el| el.items_center())
        .gap(px(8.))
        .child(label)
        .child(
            gpui::div()
                .flex_1()
                .min_w(px(0.))
                .h(px(rows as f32 * line_height + 10.0))
                .child(children),
        )
        .into_any_element()
}

fn text_input_or_readonly(
    id: u64,
    field: &DynamicField,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
) -> AnyElement {
    let is_textarea = field.kind == DynamicFieldKind::TextArea;
    if let Some(entity) = inputs.get(&field.id) {
        let base = gpui::div()
            .w_full()
            .px(px(8.))
            .rounded(px(6.))
            .bg(theme::c(theme::BG_INPUT))
            .border_1()
            .border_color(theme::c(theme::BORDER_SUBTLE))
            .overflow_hidden();
        let style = if is_textarea {
            let rows = textarea_rows(field);
            base.flex()
                .items_start()
                .py(px(5.))
                .h(px(rows as f32 * TEXTAREA_LINE_HEIGHT + 10.0))
        } else {
            base.h(px(26.)).flex().items_center()
        };
        if field.enabled {
            let focus_entity = entity.clone();
            return style
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    let handle = focus_entity.focus_handle(cx);
                    window.focus(&handle, cx);
                    window.prevent_default();
                })
                .child(entity.clone())
                .into_any_element();
        }
        return style
            .opacity(0.55)
            .child(value_text(&field.value))
            .into_any_element();
    }
    let _ = id;
    gpui::div()
        .h(px(24.))
        .flex()
        .items_center()
        .text_size(px(11.))
        .text_color(theme::c(theme::TEXT_SECONDARY))
        .child(value_text(&field.value))
        .into_any_element()
}
