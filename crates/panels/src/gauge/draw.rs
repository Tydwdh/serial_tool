//! 仪表盘的绘制步骤：底轨道、色区、值弧、指针、中心文本与端点刻度。

use egui::{Align2, FontId, Painter, Pos2, Stroke};

use super::{ArcSpec, GaugePanel, draw_arc, value_to_fraction};
use crate::theme;

/// 270° 弧，底部留 90° 缺口。egui 屏幕坐标 y 向下，角度递增 = 顺时针；
/// min 在左下（135°），顺时针经左/上/右到 max 右下（45°=405°），缺口落在底部 45°..135°。
const START_DEG: f32 = 135.0;
const SWEEP_DEG: f32 = 270.0;
/// 弧的折线段数。
const ARC_STEPS: usize = 60;

pub(super) fn gauge_body(painter: &Painter, center: Pos2, radius: f32, panel: &GaugePanel) {
    let mut spec = ArcSpec {
        center,
        radius,
        start_deg: START_DEG,
        sweep_deg: SWEEP_DEG,
        from_t: 0.0,
        to_t: 1.0,
    };

    // 先画整圈灰色底轨道，确保色区未覆盖的区段（如 zones 未延伸到 max）也有底色
    draw_arc(
        painter,
        &spec,
        ARC_STEPS,
        Stroke::new(6.0, theme::gauge_arc()),
    );

    // 画色区弧（叠在底轨道上，覆盖各自区间）
    for zone in &panel.zones {
        spec.from_t = value_to_fraction(zone.from, panel.min, panel.max) as f32;
        spec.to_t = value_to_fraction(zone.to, panel.min, panel.max) as f32;
        draw_arc(painter, &spec, ARC_STEPS, Stroke::new(6.0, zone.color));
    }

    // 画当前值对应的彩色弧段（叠在色区轨道上，更粗更亮）
    let value_t = value_to_fraction(panel.value, panel.min, panel.max).clamp(0.0, 1.0) as f32;
    spec.from_t = 0.0;
    spec.to_t = value_t;
    draw_arc(
        painter,
        &spec,
        ARC_STEPS,
        Stroke::new(10.0, panel.value_color()),
    );

    paint_needle(painter, center, radius, value_t);
}

/// 指针角度与弧一致：start + sweep*value_t，顺时针。
fn paint_needle(painter: &Painter, center: Pos2, radius: f32, value_t: f32) {
    let value_angle = (START_DEG + SWEEP_DEG * value_t).to_radians();
    let needle_len = radius - 14.0;
    let needle_end = Pos2::new(
        center.x + needle_len * value_angle.cos(),
        center.y + needle_len * value_angle.sin(),
    );
    painter.line_segment(
        [center, needle_end],
        Stroke::new(2.0, theme::text_primary()),
    );
    painter.circle_filled(center, 4.0, theme::text_primary());
}

pub(super) fn center_text(painter: &Painter, center: Pos2, panel: &GaugePanel) {
    let value_text = if panel.unit.is_empty() {
        format!("{:.1}", panel.value)
    } else {
        format!("{:.1} {}", panel.value, panel.unit)
    };
    painter.text(
        Pos2::new(center.x, center.y + 22.0),
        Align2::CENTER_TOP,
        value_text,
        FontId::proportional(18.0),
        theme::text_primary(),
    );

    // 状态提示（数值下方，颜色跟随色区）
    painter.text(
        Pos2::new(center.x, center.y + 44.0),
        Align2::CENTER_TOP,
        panel.status_text(),
        FontId::proportional(12.0),
        panel.status_color(),
    );

    if !panel.label.is_empty() {
        painter.text(
            Pos2::new(center.x, center.y + 62.0),
            Align2::CENTER_TOP,
            &panel.label,
            FontId::proportional(11.0),
            theme::text_secondary(),
        );
    }
}

/// min 在起始角（左下），max 在终止角（右下）。
pub(super) fn range_labels(painter: &Painter, center: Pos2, radius: f32, min: f64, max: f64) {
    let min_angle = START_DEG.to_radians();
    let max_angle = (START_DEG + SWEEP_DEG).to_radians();
    let min_pos = Pos2::new(
        center.x + (radius + 14.0) * min_angle.cos(),
        center.y + (radius + 14.0) * min_angle.sin(),
    );
    let max_pos = Pos2::new(
        center.x + (radius + 14.0) * max_angle.cos(),
        center.y + (radius + 14.0) * max_angle.sin(),
    );
    let tick_font = FontId::proportional(10.0);
    painter.text(
        min_pos,
        Align2::CENTER_CENTER,
        format!("{min:.0}"),
        tick_font.clone(),
        theme::text_dimmed(),
    );
    painter.text(
        max_pos,
        Align2::CENTER_CENTER,
        format!("{max:.0}"),
        tick_font,
        theme::text_dimmed(),
    );
}
