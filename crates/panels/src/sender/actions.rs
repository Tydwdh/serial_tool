//! 发送面板的操作行：主操作（清空/历史/插件/发送）与周期发送/控制线。

use egui::Ui;

use super::{SendAction, SendView, hex_preview, render_history};
use crate::{design, theme};

pub(super) fn render_main_row(
    ui: &mut Ui,
    view: &mut SendView<'_>,
    actions: &mut Vec<SendAction>,
    can_send: bool,
    target: &Option<String>,
    hex_error: Option<&str>,
) {
    if ui.button("清空").clicked() {
        view.input.clear();
        *view.error = None;
        *view.periodic_send_count = 0;
    }
    render_history(ui, view);
    for button in view.toolbar_buttons {
        let response = ui.add_enabled(button.enabled, egui::Button::new(&button.title));
        let response = if let Some(tooltip) = button.tooltip.as_deref() {
            response.on_hover_text(tooltip)
        } else {
            response
        };
        if response.clicked() {
            actions.push(SendAction::ActivateToolbar {
                plugin_id: button.plugin_id.clone(),
                contribution_id: button.contribution_id.clone(),
            });
        }
    }
    render_send_button(ui, view, actions, can_send, target.as_deref(), hex_error);
}

/// 主按钮靠右；窄面板放不下时由 horizontal_wrapped 自动换到下一行。
fn render_send_button(
    ui: &mut Ui,
    view: &mut SendView<'_>,
    actions: &mut Vec<SendAction>,
    can_send: bool,
    target: Option<&str>,
    hex_error: Option<&str>,
) {
    let send_width = 64.0;
    let gap = ui.spacing().item_spacing.x;
    let remaining = (ui.max_rect().right() - ui.cursor().min.x).max(0.0);
    ui.add_space((remaining - send_width - gap).max(0.0));
    // 发送是主操作：蓝色实心按钮把它和同排的「清空 / 历史 / 插件」分开。
    let (send_fill, send_stroke, send_text) = if can_send {
        (theme::blue(), theme::blue(), egui::Color32::WHITE)
    } else {
        (theme::bg_tertiary(), theme::border(), theme::text_dimmed())
    };
    let clicked = ui
        .add_enabled(
            can_send,
            egui::Button::new(egui::RichText::new("发送").strong().color(send_text))
                .fill(send_fill)
                .stroke(egui::Stroke::new(1.0, send_stroke))
                .corner_radius(design::CARD_RADIUS)
                .min_size(egui::vec2(64.0, design::CONTROL_HEIGHT)),
        )
        .on_disabled_hover_text(hex_error.unwrap_or("请先连接串口并输入要发送的内容"))
        .clicked();
    let Some(port) = target else {
        return;
    };
    if !clicked {
        return;
    }
    if *view.hex_mode {
        actions.push(SendAction::SendHex {
            port: port.to_owned(),
            hex: view.input.clone(),
            strict: *view.hex_strict,
        });
    } else {
        actions.push(SendAction::SendText {
            port: port.to_owned(),
            text: format!("{}{}", view.input, view.line_ending.suffix()),
        });
    }
    *view.periodic_send_count = 0;
    *view.history_index = None;
    view.saved_input.clear();
}

pub(super) fn render_secondary_row(
    ui: &mut Ui,
    view: &mut SendView<'_>,
    actions: &mut Vec<SendAction>,
    target: &Option<String>,
    input: &str,
    hex_error: Option<&str>,
) {
    let interval = view.periodic_interval_ms.trim().to_owned();
    let valid = interval
        .parse::<f64>()
        .map(|value| value > 0.0)
        .unwrap_or(false);
    let can_toggle = valid || *view.periodic_enabled;
    if ui
        .add_enabled(
            can_toggle,
            egui::Checkbox::new(view.periodic_enabled, "周期发送"),
        )
        .on_disabled_hover_text("请输入大于 0 的发送间隔")
        .changed()
    {
        *view.periodic_send_count = 0;
    }
    if ui
        .add(egui::TextEdit::singleline(view.periodic_interval_ms).desired_width(72.0))
        .changed()
    {
        *view.periodic_send_count = 0;
    }
    ui.label("ms");
    if !valid && *view.periodic_enabled {
        ui.colored_label(theme::yellow(), "间隔必须 > 0ms");
    }
    ui.separator();

    let enabled = view.target_open && target.is_some();
    ui.add_enabled_ui(enabled, |ui| {
        if ui.checkbox(view.dtr, "DTR").changed()
            && let Some(port) = target.as_deref()
        {
            actions.push(SendAction::SetDtr {
                port: port.to_owned(),
                value: *view.dtr,
            });
        }
        if ui.checkbox(view.rts, "RTS").changed()
            && let Some(port) = target.as_deref()
        {
            actions.push(SendAction::SetRts {
                port: port.to_owned(),
                value: *view.rts,
            });
        }
    });

    if *view.hex_mode && !input.is_empty() {
        ui.monospace(format!("HEX: {}", hex_preview(input)));
    }
    if let Some(error) = hex_error {
        ui.colored_label(theme::red(), error);
    }
}
