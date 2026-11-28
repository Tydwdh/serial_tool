//! 图表 hover 叠加层：十字线、各 series 的最近点标记与 tooltip。

use egui::{Align2, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use super::{Sample, find_closest_sample, map_point, palette};
use crate::theme;

/// 十字线：跟随指针的横竖两条辅助线。
pub(super) fn crosshair(painter: &Painter, rect: Rect, hover_pos: Pos2) {
    painter.line_segment(
        [
            Pos2::new(hover_pos.x, rect.top()),
            Pos2::new(hover_pos.x, rect.bottom()),
        ],
        Stroke::new(1.0, theme::chart_crosshair()),
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), hover_pos.y),
            Pos2::new(rect.right(), hover_pos.y),
        ],
        Stroke::new(1.0, theme::chart_crosshair()),
    );
}

/// 找到各 series 在 hover X 附近的样本：画高亮圆点，并把取值追加到 `lines`。
pub(super) fn mark_series(
    painter: &Painter,
    rect: Rect,
    bounds: (f64, f64, f64, f64),
    samples: &[(&String, &Vec<Sample>)],
    hover_x_val: f64,
    lines: &mut Vec<String>,
) {
    for (index, (name, values)) in samples.iter().enumerate() {
        if let Some(closest) = find_closest_sample(values, hover_x_val) {
            lines.push(format!("{}: {:.3}", name, closest.y));
            // 在数据点上画高亮圆点
            let point = map_point(rect, *closest, bounds);
            painter.circle_filled(point, 4.0, palette(index));
        }
    }
}

/// Tooltip 背景 + 文字：优先右上方，溢出则左移/下移。
pub(super) fn tooltip(painter: &Painter, rect: Rect, hover_pos: Pos2, lines: &[String]) {
    let font = FontId::proportional(11.0);
    let line_height = 14.0;
    let tooltip_width = 100.0;
    let tooltip_height = lines.len() as f32 * line_height + 6.0;

    let mut tooltip_pos = Pos2::new(hover_pos.x + 8.0, hover_pos.y - tooltip_height - 4.0);
    if tooltip_pos.x + tooltip_width > rect.right() {
        tooltip_pos.x = hover_pos.x - tooltip_width - 8.0;
    }
    if tooltip_pos.y < rect.top() {
        tooltip_pos.y = hover_pos.y + 8.0;
    }

    let tooltip_rect = Rect::from_min_size(tooltip_pos, Vec2::new(tooltip_width, tooltip_height));
    painter.rect_filled(tooltip_rect, 4.0, theme::chart_tooltip_bg());
    painter.rect_stroke(
        tooltip_rect,
        4.0,
        Stroke::new(1.0, theme::border_light()),
        egui::StrokeKind::Inside,
    );

    for (i, line) in lines.iter().enumerate() {
        let color = if i == 0 {
            theme::text_dimmed()
        } else {
            palette(i - 1)
        };
        painter.text(
            Pos2::new(
                tooltip_rect.left() + 4.0,
                tooltip_rect.top() + 3.0 + i as f32 * line_height,
            ),
            Align2::LEFT_TOP,
            line,
            font.clone(),
            color,
        );
    }
}
