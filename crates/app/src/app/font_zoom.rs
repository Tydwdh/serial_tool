//! 全局 Ctrl + 滚轮字体缩放。
//!
//! 通过 paint 阶段的鼠标捕获监听，在滚动容器收到事件之前拦截 Ctrl/Cmd + 纵向滚轮；
//! 鼠标滚轮按刻度步进，触控板像素滚动做累积，避免一次手势跳过多级字号。

use gpui::{Context, DispatchPhase, IntoElement, ScrollDelta, ScrollEvent, canvas, prelude::*};

use crate::WorkbenchApp;
use crate::config::{MAX_FONT_SIZE, MIN_FONT_SIZE};

impl WorkbenchApp {
    pub(crate) fn font_zoom_capture(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let weak = weak.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture
                        || !(event.modifiers.control || event.modifiers.platform)
                    {
                        return;
                    }
                    let y = match event.delta {
                        ScrollDelta::Lines(delta) => delta.y,
                        ScrollDelta::Pixels(delta) => delta.y.as_f32(),
                    };
                    if !y.is_finite() || y == 0.0 {
                        return;
                    }
                    cx.stop_propagation();
                    let _ = weak.update(cx, |this, cx| this.zoom_font_from_wheel(event.delta, cx));
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn zoom_font_from_wheel(&mut self, delta: ScrollDelta, cx: &mut Context<Self>) {
        let (steps, accumulator) = font_zoom_wheel_steps(delta, self.font_zoom_accumulator);
        self.font_zoom_accumulator = accumulator;
        if steps == 0 {
            return;
        }
        let current = self.settings.monospace_font_size;
        let next = (current.round() + steps as f32).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        if (next - current).abs() < 0.01 {
            return;
        }
        self.set_font_size(next);
        self.status_message = format!("等宽字体大小：{:.0}px", self.settings.monospace_font_size);
        let _ = self.sync_ssh_panel_font(cx);
        cx.notify();
    }
}

fn font_zoom_wheel_steps(delta: ScrollDelta, accumulator: f32) -> (i32, f32) {
    let accumulator = if accumulator.is_finite() {
        accumulator
    } else {
        0.0
    };
    match delta {
        ScrollDelta::Lines(delta) if delta.y.is_finite() && delta.y != 0.0 => {
            (delta.y.signum() as i32, 0.0)
        }
        ScrollDelta::Lines(_) => (0, accumulator),
        ScrollDelta::Pixels(delta) => {
            let y = delta.y.as_f32();
            if !y.is_finite() || y == 0.0 {
                return (0, accumulator);
            }
            let total = accumulator + y / 40.0;
            let whole = total.trunc().clamp(-4.0, 4.0);
            (whole as i32, total.fract())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::font_zoom_wheel_steps;
    use gpui::{ScrollDelta, point, px};

    #[test]
    fn wheel_lines_step_one_font_pixel_per_notch() {
        assert_eq!(
            font_zoom_wheel_steps(ScrollDelta::Lines(point(0.0, 3.0)), 0.0),
            (1, 0.0)
        );
        assert_eq!(
            font_zoom_wheel_steps(ScrollDelta::Lines(point(0.0, -3.0)), 0.5),
            (-1, 0.0)
        );
    }

    #[test]
    fn precise_pixels_accumulate_until_a_full_step() {
        assert_eq!(
            font_zoom_wheel_steps(ScrollDelta::Pixels(point(px(0.), px(20.))), 0.0),
            (0, 0.5)
        );
        assert_eq!(
            font_zoom_wheel_steps(ScrollDelta::Pixels(point(px(0.), px(20.))), 0.5),
            (1, 0.0)
        );
    }

    #[test]
    fn precise_scroll_preserves_fraction_and_caps_bursts() {
        let (steps, remainder) =
            font_zoom_wheel_steps(ScrollDelta::Pixels(point(px(0.), px(-75.))), 0.5);
        assert_eq!(steps, -1);
        assert!((remainder + 0.375).abs() < 0.001);
        let (steps, remainder) =
            font_zoom_wheel_steps(ScrollDelta::Pixels(point(px(0.), px(400.))), 0.0);
        assert_eq!(steps, 4);
        assert_eq!(remainder, 0.0);
    }
}
