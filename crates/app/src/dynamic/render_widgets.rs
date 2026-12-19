//! 动态面板的图表、仪表盘、姿态与表格绘制（GPUI canvas）。

use super::{AttitudeState, ChartState, GaugeState, TableState, value_text};
use gpui::{
    AnyElement, Bounds, InteractiveElement, IntoElement, PathBuilder, SharedString, Styled, Window,
    canvas, fill, point, prelude::*, px, quad, relative, size, transparent_black,
};
use tool_ui::theme;

const CHART_COLORS: [u32; 6] = [0xFB923C, 0x60CDFF, 0x6CCB5F, 0xF2C661, 0xB58CFF, 0xF07A8C];

pub(super) fn chart_body(chart: &ChartState) -> AnyElement {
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

pub(super) fn paint_chart(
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

pub(super) fn chart_bounds(snapshot: &[(String, Vec<(f64, f64)>)]) -> (f64, f64, f64, f64) {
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

pub(super) fn gauge_body(gauge: &GaugeState) -> AnyElement {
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

pub(super) fn gauge_zone_status(gauge: &GaugeState) -> String {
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

pub(super) fn attitude_body(attitude: &AttitudeState) -> AnyElement {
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

pub(super) fn paint_attitude(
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

pub(super) fn draw_rotated_line(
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

pub(super) fn draw_center_dot(window: &mut Window, cx: f32, cy: f32) {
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

pub(super) fn table_body(table: &TableState) -> AnyElement {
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
