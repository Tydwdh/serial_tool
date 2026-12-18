//! 动态面板的 GPUI 渲染：表单、图表、仪表盘、姿态与表格。

use super::schema::{DynamicField, DynamicFieldKind};
use super::{
    AttitudeState, ChartState, DynamicKind, DynamicPanels, GaugeState, TableState, value_text,
};
use crate::Showcase;
use gpui::{
    AnyElement, Bounds, Context, Entity, Focusable, InteractiveElement, IntoElement, PathBuilder,
    SharedString, Styled, Window, canvas, fill, point, prelude::*, px, quad, relative, size,
    transparent_black,
};
use tool_ui::TextInput;
use tool_ui::components::{checkbox, ghost_button, mini_button, primary_button};
use tool_ui::icons;
use tool_ui::theme;

const CHART_COLORS: [u32; 6] = [0x7C8CFF, 0x4CC2FF, 0x45C7A0, 0xF2C14E, 0xC77DFF, 0xFF7A85];

impl DynamicPanels {
    pub fn render_panel(
        &self,
        id: u64,
        ports: &[String],
        cx: &mut Context<Showcase>,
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
            DynamicKind::Form(form) => form_body(
                self,
                id,
                &form.fields,
                form.auto_apply,
                &form.inputs,
                ports,
                cx,
            ),
            DynamicKind::Attitude(attitude) => attitude_body(attitude),
            DynamicKind::Gauge(gauge) => gauge_body(gauge),
            DynamicKind::Table(table) => table_body(table),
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
    fields: &[DynamicField],
    auto_apply: bool,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
    ports: &[String],
    cx: &mut Context<Showcase>,
) -> AnyElement {
    let mut rows = Vec::new();
    for field in fields.iter().filter(|field| field.visible) {
        rows.push(form_field_row(panels, id, field, inputs, ports, cx));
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
    if auto_apply {
        body = body.child(
            gpui::div()
                .text_size(px(10.))
                .text_color(theme::c(theme::TEXT_FAINT))
                .child("修改后自动应用"),
        );
    } else {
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
    cx: &mut Context<Showcase>,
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
            gpui::div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(label)
                .when(!field.enabled, |el| el.opacity(0.5))
                .child(checkbox(
                    format!("dyn-bool-{id}-{field_id}"),
                    value_text(&field.value),
                    checked,
                    cx.listener(move |this, _, _, cx| {
                        this.dynamic.toggle_bool(id, &field_id, cx);
                        cx.notify();
                    }),
                ))
                .into_any_element()
        }
        DynamicFieldKind::Select | DynamicFieldKind::Serial => {
            select_row(id, field, ports, cx, label)
        }
        DynamicFieldKind::Slider | DynamicFieldKind::Number => {
            number_row(id, field, inputs, cx, label)
        }
        DynamicFieldKind::Text | DynamicFieldKind::TextArea => text_row(id, field, inputs, label),
    }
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

fn button_row(id: u64, field: &DynamicField, cx: &mut Context<Showcase>) -> AnyElement {
    let field_id = field.id.clone();
    let variant = field.variant.as_deref();
    let text = if field.text.as_deref().unwrap_or("").is_empty() {
        field.label.clone()
    } else {
        field.text.clone().unwrap_or_default()
    };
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
        .when(!field.enabled, |el| el.opacity(0.45))
        .child(element)
        .into_any_element()
}

fn file_row(id: u64, field: &DynamicField, cx: &mut Context<Showcase>) -> AnyElement {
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
        .child(mini_button(
            SharedString::from(format!("dyn-browse-{id}-{}", field.id)),
            "浏览",
            false,
            cx.listener(move |this, _, _, cx| {
                this.dynamic.browse_file(id, &field_id);
                cx.notify();
            }),
        ))
        .into_any_element()
}

fn select_row(
    id: u64,
    field: &DynamicField,
    ports: &[String],
    cx: &mut Context<Showcase>,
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
    cx: &mut Context<Showcase>,
    label: gpui::Div,
) -> AnyElement {
    let field_id = field.id.clone();
    let step = field.step.unwrap_or(1.0);
    let children = text_input_or_readonly(id, field, inputs);
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(label)
        .child(gpui::div().flex_1().min_w(px(0.)).child(children))
        .child(number_step_button(id, field, cx, &field_id, -step, "−"))
        .child(number_step_button(id, field, cx, &field_id, step, "＋"))
        .into_any_element()
}

fn number_step_button(
    id: u64,
    field: &DynamicField,
    cx: &mut Context<Showcase>,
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

fn text_row(
    id: u64,
    field: &DynamicField,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
    label: gpui::Div,
) -> AnyElement {
    let children = text_input_or_readonly(id, field, inputs);
    let rows = field.rows.unwrap_or(1).clamp(1, 6);
    gpui::div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(label)
        .child(
            gpui::div()
                .flex_1()
                .min_w(px(0.))
                .h(px(rows as f32 * 16.0 + 10.0))
                .child(children),
        )
        .into_any_element()
}

fn text_input_or_readonly(
    id: u64,
    field: &DynamicField,
    inputs: &std::collections::HashMap<String, Entity<TextInput>>,
) -> AnyElement {
    if let Some(entity) = inputs.get(&field.id) {
        let style = gpui::div()
            .h(px(26.))
            .w_full()
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(px(6.))
            .bg(theme::c(theme::BG_INPUT))
            .border_1()
            .border_color(theme::c(theme::BORDER_SUBTLE))
            .overflow_hidden();
        if field.enabled {
            let focus_entity = entity.clone();
            return style
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    let handle = focus_entity.focus_handle(cx);
                    window.focus(&handle, cx);
                })
                .child(entity.clone())
                .into_any_element();
        }
        return style.opacity(0.55).child(entity.clone()).into_any_element();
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

fn chart_body(chart: &ChartState) -> AnyElement {
    let snapshot: Vec<(String, Vec<(f64, f64)>)> = chart
        .series
        .iter()
        .map(|(name, samples)| (name.clone(), samples.iter().copied().collect()))
        .collect();
    if snapshot.iter().all(|(_, samples)| samples.len() < 2) {
        return gpui::div()
            .flex()
            .items_center()
            .justify_center()
            .flex_1()
            .text_size(px(12.))
            .text_color(theme::c(theme::TEXT_MUTED))
            .child("无采样数据")
            .into_any_element();
    }
    let legend = gpui::div()
        .flex()
        .flex_wrap()
        .gap(px(10.))
        .px(px(14.))
        .pt(px(10.))
        .children(snapshot.iter().enumerate().map(|(index, (name, samples))| {
            let color = theme::c(CHART_COLORS[index % CHART_COLORS.len()]);
            let last = samples.last().map(|(_, y)| *y).unwrap_or(0.0);
            gpui::div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(10.5))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(gpui::div().w(px(8.)).h(px(8.)).rounded_full().bg(color))
                .child(format!("{name} {last:.2}"))
        }));
    gpui::div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(legend)
        .child(
            canvas(
                move |bounds, _, _| bounds,
                move |bounds, _, window, _| paint_chart(bounds, &snapshot, window),
            )
            .flex_1()
            .min_h(px(120.))
            .w_full(),
        )
        .into_any_element()
}

fn paint_chart(
    bounds: Bounds<gpui::Pixels>,
    snapshot: &[(String, Vec<(f64, f64)>)],
    window: &mut Window,
) {
    let x0 = bounds.origin.x.as_f32();
    let y0 = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let pad = 14.0;
    let plot_w = (w - pad * 2.0).max(1.0);
    let plot_h = (h - pad * 2.0).max(1.0);
    for i in 0..=4 {
        let y = y0 + pad + plot_h * i as f32 / 4.0;
        window.paint_quad(fill(
            Bounds {
                origin: point(px(x0 + pad), px(y)),
                size: size(px(plot_w), px(1.)),
            },
            theme::a(0xFFFFFF0A),
        ));
    }
    let (min_x, max_x, min_y, max_y) = chart_bounds(snapshot);
    for (index, (_, samples)) in snapshot.iter().enumerate() {
        let color = theme::c(CHART_COLORS[index % CHART_COLORS.len()]);
        let mut line = PathBuilder::stroke(px(1.6));
        for (i, (x, y)) in samples.iter().enumerate() {
            let px_x = x0 + pad + ((x - min_x) / (max_x - min_x)) as f32 * plot_w;
            let px_y = y0 + pad + (1.0 - ((y - min_y) / (max_y - min_y)) as f32) * plot_h;
            if i == 0 {
                line.move_to(point(px(px_x), px(px_y)));
            } else {
                line.line_to(point(px(px_x), px(px_y)));
            }
        }
        if let Ok(path) = line.build() {
            window.paint_path(path, color);
        }
    }
}

fn chart_bounds(snapshot: &[(String, Vec<(f64, f64)>)]) -> (f64, f64, f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (_, samples) in snapshot {
        for (x, y) in samples {
            min_x = min_x.min(*x);
            max_x = max_x.max(*x);
            min_y = min_y.min(*y);
            max_y = max_y.max(*y);
        }
    }
    let span_x = (max_x - min_x).abs().max(1e-9);
    let span_y = (max_y - min_y).abs().max(1e-9);
    (min_x, min_x + span_x, min_y, min_y + span_y)
}

fn gauge_body(gauge: &GaugeState) -> AnyElement {
    let fraction = ((gauge.value - gauge.min) / (gauge.max - gauge.min).max(1e-9)).clamp(0.0, 1.0);
    let status = if !gauge.status.is_empty() {
        gauge.status.clone()
    } else {
        gauge_zone_status(gauge)
    };
    let value_text = format!("{:.1} {}", gauge.value, gauge.unit);
    let readout = gpui::div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .items_center()
        .child(
            gpui::div()
                .text_size(px(10.5))
                .text_color(theme::c(theme::TEXT_FAINT))
                .child(if gauge.label.is_empty() {
                    "当前值".to_owned()
                } else {
                    gauge.label.clone()
                }),
        )
        .child(
            gpui::div()
                .font(theme::mono_font(gpui::FontWeight::SEMIBOLD))
                .text_size(px(28.))
                .text_color(theme::c(theme::TEXT_PRIMARY))
                .child(value_text),
        )
        .child(
            gpui::div()
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .child(status),
        );
    let bar = gpui::div()
        .w_full()
        .h(px(18.))
        .rounded(px(9.))
        .bg(theme::c(theme::BG_INPUT))
        .border_1()
        .border_color(theme::c(theme::BORDER_SUBTLE))
        .overflow_hidden()
        .child(
            gpui::div()
                .h_full()
                .w(relative(fraction as f32))
                .bg(theme::c(theme::ACCENT)),
        );
    gpui::div()
        .flex()
        .flex_col()
        .flex_1()
        .justify_center()
        .gap(px(18.))
        .px(px(28.))
        .child(readout)
        .child(bar)
        .into_any_element()
}

fn gauge_zone_status(gauge: &GaugeState) -> String {
    let zone = gauge
        .zones
        .iter()
        .find(|zone| gauge.value >= zone.from && gauge.value <= zone.to);
    match zone.map(|zone| zone.color.as_str()) {
        Some("green") => "正常".to_owned(),
        Some("yellow") => "注意".to_owned(),
        Some("red") => "告警".to_owned(),
        _ => format!("范围 {:.0} – {:.0}", gauge.min, gauge.max),
    }
}

fn attitude_body(attitude: &AttitudeState) -> AnyElement {
    let roll = attitude.roll;
    let pitch = attitude.pitch;
    let yaw = attitude.yaw;
    let readout = gpui::div()
        .flex()
        .gap(px(16.))
        .px(px(16.))
        .py(px(10.))
        .text_size(px(10.5))
        .font(theme::mono_font(gpui::FontWeight::NORMAL))
        .text_color(theme::c(theme::TEXT_SECONDARY))
        .child(format!("ROLL {roll:7.1}°"))
        .child(format!("PITCH {pitch:7.1}°"))
        .child(format!("YAW {yaw:7.1}°"))
        .child(format!("采样 {}", attitude.samples));
    gpui::div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(readout)
        .child(
            canvas(
                move |bounds, _, _| bounds,
                move |bounds, _, window, _| paint_attitude(bounds, roll, pitch, yaw, window),
            )
            .flex_1()
            .min_h(px(120.))
            .w_full(),
        )
        .into_any_element()
}

fn paint_attitude(
    bounds: Bounds<gpui::Pixels>,
    roll: f64,
    pitch: f64,
    yaw: f64,
    window: &mut Window,
) {
    let x0 = bounds.origin.x.as_f32();
    let y0 = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let cx = x0 + w / 2.0;
    let cy = y0 + h / 2.0;
    let horizon_len = w.min(h) * 0.42;
    let slope = (roll.to_radians() as f32).tan().clamp(-3.0, 3.0);
    let pitch_shift = (pitch as f32 / 45.0).clamp(-1.0, 1.0) * h * 0.25;
    let y_center = cy - pitch_shift;
    let grid_color = theme::a(0xFFFFFF18);
    for i in -2..=2 {
        let offset = i as f32 * 18.0;
        let y = y_center + offset;
        draw_rotated_line(window, cx, y, horizon_len * 0.8, slope, grid_color.into());
    }
    draw_rotated_line(
        window,
        cx,
        y_center,
        horizon_len,
        slope,
        theme::c(theme::ACCENT).into(),
    );
    let len = horizon_len * 0.35;
    let dx = len;
    let dy = (yaw as f32).sin() * h * 0.25;
    draw_rotated_line(
        window,
        cx,
        y_center,
        dx,
        dy / dx.max(1.0),
        theme::c(theme::CYAN).into(),
    );
    draw_center_dot(window, cx, cy);
}

fn draw_rotated_line(
    window: &mut Window,
    cx: f32,
    cy: f32,
    len: f32,
    slope: f32,
    color: gpui::Hsla,
) {
    let dx = len;
    let dy = slope * len;
    let mut path = PathBuilder::stroke(px(2.));
    path.move_to(point(px(cx - dx), px(cy - dy)));
    path.line_to(point(px(cx + dx), px(cy + dy)));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn draw_center_dot(window: &mut Window, cx: f32, cy: f32) {
    window.paint_quad(quad(
        Bounds {
            origin: point(px(cx - 3.0), px(cy - 3.0)),
            size: size(px(6.), px(6.)),
        },
        px(3.),
        transparent_black(),
        px(1.5),
        theme::c(theme::ACCENT),
        Default::default(),
    ));
}

fn table_body(table: &TableState) -> AnyElement {
    let header = gpui::div()
        .flex()
        .h(px(26.))
        .flex_shrink_0()
        .px(px(12.))
        .border_b_1()
        .border_color(theme::c(theme::BORDER_SUBTLE))
        .bg(theme::c(theme::BG_RAIL))
        .text_size(px(10.))
        .font(theme::ui_font(gpui::FontWeight::SEMIBOLD))
        .text_color(theme::c(theme::TEXT_FAINT))
        .children(table.columns.iter().map(|column| {
            gpui::div()
                .w(px(column.width))
                .flex_shrink_0()
                .child(column.title.clone())
        }));
    let rows = table
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            gpui::div()
                .flex()
                .h(px(25.))
                .px(px(12.))
                .items_center()
                .border_b_1()
                .border_color(theme::a(0xFFFFFF08))
                .when(index % 2 == 1, |el| el.bg(theme::a(0xFFFFFF04)))
                .text_size(px(11.))
                .text_color(theme::c(theme::TEXT_SECONDARY))
                .children(table.columns.iter().map(|column| {
                    let cell = row
                        .cells
                        .get(&column.id)
                        .map(value_text)
                        .unwrap_or_default();
                    gpui::div()
                        .w(px(column.width))
                        .flex_shrink_0()
                        .overflow_hidden()
                        .child(cell)
                }))
        })
        .collect::<Vec<_>>();
    gpui::div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(
            gpui::div()
                .id(SharedString::from("dyn-table-rows"))
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .children(rows),
        )
        .into_any_element()
}
